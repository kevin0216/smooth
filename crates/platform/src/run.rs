//! commands and paths, understood the way the Run box of Windows does
use crate::files::Hit;
use crate::util::{expand, reg_keys, reg_text, take};
use smooth_core::run::PROGRAMS;
use std::collections::HashMap;
use std::path::Path;
use windows::core::*;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, FILE_FLAGS_AND_ATTRIBUTES};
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
