//! commands and paths, understood the way the Run box of Windows does
use crate::files::Hit;
use crate::util::{expand, reg_keys, reg_set_text, reg_text, reg_u32, run_typed, take};
use smooth_core::run::{Command, Entry, History, PROGRAMS};
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::*;

/// what can be started by its name alone, in small letters, and where it is. Many folders are read for this
pub fn programs() -> HashMap<String, String> {
    const REGISTERED: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    let mut v = HashMap::new();
    let mut add = |name: &str, path: &dyn Fn() -> Option<String>| {
        let name = name.to_lowercase();
        if PROGRAMS.iter().any(|e| name.ends_with(e)) && !v.contains_key(&name) {
            v.extend(path().map(|p| (name, p)));
        }
    };
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            add(&f.file_name().to_string_lossy(), &|| Some(f.path().to_string_lossy().into_owned()));
        }
    }
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for name in reg_keys(root, REGISTERED) {
            add(&name, &|| reg_text(root, &format!(r"{REGISTERED}\{name}"), "").map(|p| expand(p.trim_matches('"'))).filter(|p| Path::new(p).is_file()));
        }
    }
    v
}
/// does it write into a console, which is gone as soon as it is done?
pub fn console(program: &str) -> bool {
    let kind = unsafe { SHGetFileInfoW(&HSTRING::from(program), FILE_FLAGS_AND_ATTRIBUTES(0), None, 0, SHGFI_EXETYPE) };
    // The upper half is the version of Windows that a program with windows is made for
    [".bat", ".cmd"].iter().any(|e| program.to_lowercase().ends_with(e)) || kind != 0 && kind >> 16 == 0
}

/// is it on a disk of this computer? Anywhere else it may take long to look
pub fn near(path: &str) -> bool {
    path.split_once(':').is_some_and(|(disk, _)| crate::stats::fixed().iter().any(|d| disk.eq_ignore_ascii_case(d.encode_utf8(&mut [0; 4]))))
}
/// is it on another computer?
pub fn remote(path: &str) -> bool {
    const REMOTE: u32 = 4;
    path.starts_with(r"\\") || path.get(..3).is_some_and(|disk| unsafe { GetDriveTypeW(&HSTRING::from(disk)) } == REMOTE)
}
/// what is at a path from `smooth_core::run::path`. If it is not near, nobody has looked, and it may be a file as well
pub fn at(path: &str) -> Option<Hit> {
    let (mut path, mut folder) = (expand(path), true);
    if let Some(name) = path.strip_prefix("shell:") {
        let known = unsafe { CoCreateInstance::<_, IKnownFolderManager>(&KnownFolderManager, None, CLSCTX_INPROC_SERVER).and_then(|m| m.GetFolderByName(&HSTRING::from(name))) }.ok()?;
        // Some are only made up
        path = unsafe { known.GetPath(0) }.map_or(path, take);
    } else if near(&path) {
        // Links to apps from the Store lead nowhere
        folder = Path::new(&path).metadata().or_else(|_| Path::new(&path).symlink_metadata()).ok()?.is_dir();
    } else if !path.starts_with(r"\\") {
        // Below 2 there is no such disk
        unsafe { GetDriveTypeW(&HSTRING::from(path.get(..3)?)) }.checked_sub(2)?;
    }
    let p = Path::new(&path);
    Some(Hit { name: p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned(), path, folder })
}
/// what is called so in the personal folder, where the Run box begins: `Documents`, `.`, `..`, but also `\`
pub fn at_home(name: &str) -> Option<Hit> {
    let there = std::path::absolute(Path::new(&std::env::var("USERPROFILE").ok()?).join(name)).ok()?;
    Some(there.to_string_lossy()).filter(|p| near(p)).and_then(|p| at(&p))
}
/// What there is in a folder, other folders first. This may take long, and is not for things only Windows itself needs
pub fn entries(folder: &str) -> Vec<Entry> {
    const MOST: usize = 10_000;
    let all = std::fs::read_dir(expand(folder)).into_iter().flatten().flatten().filter_map(|f| {
        let is = f.metadata().ok()?.file_attributes();
        let [hidden, system, folder] = [FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_ATTRIBUTE_DIRECTORY].map(|a| is & a.0 != 0);
        (!hidden || !system).then(|| Entry { name: f.file_name().to_string_lossy().into_owned(), folder, hidden })
    });
    let mut v: Vec<_> = all.take(MOST).collect();
    v.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase()));
    v
}

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";
/// may Windows look at what the user starts? Otherwise it does not remember this either
fn remembers() -> bool {
    reg_u32(HKEY_CURRENT_USER, &format!(r"{EXPLORER}\Advanced"), "Start_TrackProgs") != Some(0)
}
/// what was run before, in our box or in that of Windows
pub fn history() -> History {
    if !remembers() {
        return History::default();
    }
    let under = |name: &str| reg_text(HKEY_CURRENT_USER, &format!(r"{EXPLORER}\RunMRU"), name);
    History::read(&under("MRUList").unwrap_or_default(), |c| under(c.encode_utf8(&mut [0; 4])))
}
pub fn remember(line: &str) {
    if !remembers() {
        return;
    }
    let mut all = history();
    let letter = all.add(line);
    let write = |name: &str, value: &str| reg_set_text(HKEY_CURRENT_USER, &format!(r"{EXPLORER}\RunMRU"), name, value);
    let _ = write(letter.encode_utf8(&mut [0; 4]), &format!(r"{line}\1")).and_then(|_| write("MRUList", &all.order()));
}

/// why a line could not be run
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    /// there is no such thing
    Unknown,
    /// the user did not want it after all
    Cancelled,
    Other,
}
/// Let Windows find out about a line that means nothing here
pub fn ask(c: &Command, admin: bool) -> std::result::Result<(), Trouble> {
    run_typed(&c.program, &c.args, admin, true).map_err(|e| match WIN32_ERROR::from_error(&e) {
        Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_INVALID_NAME | ERROR_BAD_PATHNAME) => Trouble::Unknown,
        Some(ERROR_CANCELLED) => Trouble::Cancelled,
        _ => Trouble::Other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_looked_for_from_the_personal_folder() {
        let home = std::env::var("USERPROFILE").unwrap();
        let there = |name: &str| at_home(name).map(|h| (h.path, h.folder));
        assert_eq!(there("."), Some((home.clone(), true)));
        assert_eq!(there(".."), Path::new(&home).parent().map(|p| (p.to_string_lossy().into_owned(), true)));
        assert_eq!(there(r"\Windows"), Some((r"C:\Windows".into(), true)));
        assert!(["nowhere to be found", "ms-settings:display", "*", "a|b", "nul", r"\\server\share"].iter().all(|n| at_home(n).is_none()));
    }
    #[test]
    fn a_folder_shows_what_people_look_for() {
        let v = entries(r"%SystemDrive%\");
        let windows = v.iter().position(|e| e.name.eq_ignore_ascii_case("Windows")).unwrap();
        assert!(v[..=windows].iter().all(|e| e.folder), "folders come first");
        assert!(v.iter().any(|e| e.name == "ProgramData" && e.hidden));
        assert!(!v.iter().any(|e| e.name.eq_ignore_ascii_case("System Volume Information")));
        assert!(entries(r"C:\nowhere\").is_empty());
    }
    #[test]
    fn windows_tells_what_it_cannot_find() {
        let ask = |line: &str| ask(&smooth_core::run::command(line).unwrap(), false);
        for line in ["nowhere-to-be-found", "nowhere to be found", r"C:\nowhere\at.all", "a*b"] {
            assert_eq!(ask(line), Err(Trouble::Unknown), "{line}");
        }
        // It does nothing if it is not told what to do
        assert_eq!(ask("rundll32"), Ok(()));
    }
}
