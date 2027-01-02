//! Finding files through an index that is there already, or by hand where there is none. Nothing is indexed here.
mod everything;
pub use everything::search as everything;

use crate::util::answer;
use smooth_core::search::{patterns, typos};
use smooth_core::tools::Names;
use std::collections::{HashSet, VecDeque};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;
use windows::core::*;
use windows::Storage::Search::*;
use windows::Storage::*;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};

/// Somebody watches a folder for as long as this is kept.
pub struct Watch(Arc<OwnedHandle>);
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.0.as_raw_handle()));
        }
    }
}
/// Reports whenever something in a folder is written, renamed or deleted; sleeps in between.
pub fn watch(dir: &std::path::Path, mut post: impl FnMut() + Send + 'static) -> Option<Watch> {
    let end = Arc::new(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None).ok()?.0) });
    let (dir, kept) = (HSTRING::from(dir.as_os_str()), Watch(end.clone()));
    crate::util::thread("files-watch", move || unsafe {
        let Ok(h) = FindFirstChangeNotificationW(&dir, false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE) else { return };
        while WaitForMultipleObjects(&[HANDLE(end.as_raw_handle()), h], false, INFINITE).0 == WAIT_OBJECT_0.0 + 1 {
            // Asked for again first, so that nothing is missed in between.
            let more = FindNextChangeNotification(h).is_ok();
            post();
            if !more {
                break;
            }
        }
        let _ = FindCloseChangeNotification(h);
    });
    Some(kept)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// Files and folders under the user's profile whose name contains every word of `query`. With `patterns` a word may be one,
/// such as `*.pdf`.
pub fn search(query: &str, patterns: bool, max: usize) -> Result<Vec<Hit>> {
    let Some((home, names)) = home().zip(names(query, patterns)) else { return Ok(vec![]) };
    find(&home, &names, max)
}
/// The same everywhere else, for those who let Windows index more than their own folders. A disk it does not index has
/// nothing to say, and says so at once.
pub fn elsewhere(query: &str, patterns: bool, max: usize) -> Vec<Hit> {
    let Some((home, names)) = home().zip(names(query, patterns)) else { return vec![] };
    let filter = format!("{names} AND NOT System.ItemPathDisplay:~<\"{home}\\\"");
    let mut out = vec![];
    for disk in crate::stats::local() {
        if out.len() < max {
            out.extend(find(&format!("{disk}:\\"), &filter, max - out.len()).unwrap_or_default());
        }
    }
    out
}

/// Files and folders under the user's profile that may be meant if something was mistyped or left out.
pub fn similar(query: &str, max: usize) -> Vec<Hit> {
    let words: Vec<String> = words(query).collect();
    let one = |w: &String| {
        let mut like: Vec<String> = patterns(w).iter().map(|p| format!("System.FileName:~\"{p}\"")).collect();
        // An abbreviation begins like the name, otherwise there are too many
        if words.len() == 1 && w.chars().count() > 2 {
            like.push(format!("System.FileName:~\"{}\"", w.chars().map(|c| format!("{c}*")).collect::<String>()));
        }
        like.push(format!("System.FileName:~=\"{w}\""));
        format!("({})", like.join(" OR "))
    };
    // More of them are a question for the web
    let (Some(home), 1..=3) = (home(), words.len()) else { return vec![] };
    let filter = words.iter().map(one).collect::<Vec<_>>().join(" AND ");
    let (mut v, query) = (find(&home, &filter, 5 * max).unwrap_or_default(), words.join(" "));
    v.retain(|h| typos(&query, &h.name).is_some());
    v.sort_by_key(|h| typos(&query, &h.name));
    v.truncate(max);
    v
}

/// What programs keep for themselves, and shortcuts to apps, which are found as apps.
const OF_NO_USE: [&str; 5] = [r"\appdata\", r"\start menu\", r"\node_modules\", r"\.git\", r"\__pycache__\"];
fn of_use(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    !path.is_empty() && !OF_NO_USE.iter().any(|p| path.contains(p))
}

fn home() -> Option<String> {
    std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty())
}
/// What was typed, without the signs that mean something in a question.
fn words(query: &str) -> impl Iterator<Item = String> + '_ {
    query.split_whitespace().map(|w| w.replace(['"', '*', '?', '(', ')', ':', '\0'], "")).filter(|w| !w.is_empty())
}
/// The question to the index: every word somewhere in the name.
fn names(query: &str, patterns: bool) -> Option<String> {
    let one = |w: &str| {
        let whole = patterns && w.contains(['*', '?']);
        let w = w.replace(if whole { &['"', '(', ')', ':', '\0'][..] } else { &['"', '(', ')', ':', '*', '?', '\0'] }, "");
        (!w.is_empty()).then(|| format!("System.FileName:~{}\"{w}\"", if whole { "" } else { "=" }))
    };
    let all: Vec<_> = query.split_whitespace().filter_map(one).collect();
    (!all.is_empty()).then(|| all.join(" AND "))
}
fn find(dir: &str, filter: &str, max: usize) -> Result<Vec<Hit>> {
    let o = QueryOptions::new()?;
    o.SetFolderDepth(FolderDepth::Deep)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    o.SetUserSearchFilter(&HSTRING::from(filter))?;
    let sort = o.SortOrder()?;
    sort.Clear()?;
    sort.Append(&SortEntry { PropertyName: h!("System.DateModified").clone(), AscendingOrder: false })?;
    let dir = answer(|f| StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.when(f))?;
    // More than needed, as the folders of programs can fill the first ones.
    let items = answer(|f| dir.CreateItemQueryWithOptions(&o)?.GetItemsAsync(0, 4 * max as u32)?.when(f))?;
    Ok(items
        .into_iter()
        .filter_map(|i| Some(Hit { name: i.Name().ok()?.to_string(), path: i.Path().ok()?.to_string(), folder: i.IsOfType(StorageItemTypes::Folder).unwrap_or(false) }))
        .filter(|h| of_use(&h.path))
        .take(max)
        .collect())
}

/// Look for files by hand where the index may know nothing, the more likely places first. `on` says whether they are still
/// wanted, `found` hears of some at a time
pub fn walk(query: &str, on: &(dyn Fn() -> bool + Sync), found: &mut dyn FnMut(Vec<Hit>)) {
    let at = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let (home, windows, names) = (at("USERPROFILE"), at("SystemRoot"), Names::new(query));
    let system = windows.as_deref().and_then(|w| w.ancestors().last()).map(PathBuf::from);
    // A large update leaves the Windows before it behind for some days
    let windows: Vec<_> = windows.into_iter().chain(system.as_ref().map(|s| s.join("Windows.old"))).collect();
    let programs: Vec<_> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(|n| at(n)).collect();
    let data = home.as_ref().map(|h| h.join("AppData"));
    let disks = crate::stats::local().into_iter().map(|l| PathBuf::from(format!("{l}:\\")));
    let first = disks.filter(|d| Some(d) != system.as_ref()).chain(home.clone().filter(|h| !indexed(h)));
    // What programs keep for themselves comes last
    let groups = [first.collect(), system.into_iter().collect(), programs.iter().cloned().chain(data.clone()).collect(), windows.clone()];
    let apart: HashSet<PathBuf> = programs.into_iter().chain(home).chain(data).chain(windows).collect();
    for folders in groups {
        go_through(folders, &apart, &names, on, found);
    }
}
fn indexed(dir: &Path) -> bool {
    let folder = answer(|f| StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.when(f));
    let state = folder.and_then(|d| answer(|f| d.GetIndexedStateAsync()?.when(f)));
    matches!(state, Ok(IndexedState::FullyIndexed | IndexedState::PartiallyIndexed))
}

/// Folders still to be looked through, and how many are being looked through at the moment
type Queue = Mutex<(VecDeque<PathBuf>, usize)>;

/// Look through folders and all that is in them, but not into those that are `apart`
fn go_through(folders: Vec<PathBuf>, apart: &HashSet<PathBuf>, names: &Names, on: &(dyn Fn() -> bool + Sync), found: &mut dyn FnMut(Vec<Hit>)) {
    let (queue, more): (Queue, _) = (Mutex::new((folders.into(), 0)), Condvar::new());
    let (to, from) = mpsc::channel();
    // Something has to be left for everybody else, and more than eight are no faster
    let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 8));
    std::thread::scope(|s| {
        for to in vec![to; threads] {
            let (queue, more) = (&queue, &more);
            s.spawn(move || {
                while let Some(dir) = next(queue, more, on) {
                    let inner = look(&dir, apart, names, &to);
                    let mut q = queue.lock().unwrap();
                    q.0.extend(inner);
                    q.1 -= 1;
                    more.notify_all();
                }
            });
        }
        while let Ok(h) = from.recv() {
            found([h].into_iter().chain(from.try_iter()).collect());
            std::thread::sleep(Duration::from_millis(60));
        }
    });
}
/// Waits while another thread may still come upon more of them
fn next(queue: &Queue, more: &Condvar, on: &dyn Fn() -> bool) -> Option<PathBuf> {
    let mut q = queue.lock().unwrap();
    while on() {
        // What is further up is more likely, but hundreds of thousands of folders are too much to keep in mind
        if let Some(dir) = if q.0.len() < 2000 { q.0.pop_front() } else { q.0.pop_back() } {
            q.1 += 1;
            return Some(dir);
        }
        if q.1 == 0 {
            break;
        }
        q = more.wait_timeout(q, Duration::from_millis(50)).unwrap().0;
    }
    None
}
/// The folders in this one. Links to others are left alone, or it would never end
fn look(dir: &Path, apart: &HashSet<PathBuf>, names: &Names, to: &mpsc::Sender<Hit>) -> Vec<PathBuf> {
    let mut inner = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (name, path, folder) = (e.file_name(), e.path(), e.file_type().is_ok_and(|t| t.is_dir()));
        let name = name.to_string_lossy();
        // The bin of a disk
        if name.starts_with('$') {
            continue;
        }
        if names.fits(&name) {
            let _ = to.send(Hit { name: name.into_owned(), path: path.to_string_lossy().into_owned(), folder });
        }
        if folder && !apart.contains(&path) {
            inner.push(path);
        }
    }
    inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    #[test]
    fn every_folder_is_looked_through_once() {
        let root = std::env::temp_dir().join(format!("smooth-walk-{}", std::process::id()));
        for dir in ["a/b/c", "a/$bin", "apart/d"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            for name in ["Report 1.pdf", "report.txt", "other"] {
                std::fs::write(root.join(dir).join(name), "").unwrap();
            }
        }
        for n in 0..40 {
            std::fs::create_dir_all(root.join(format!("many/{n}/reports"))).unwrap();
        }
        let look = |words: &str, on: &(dyn Fn() -> bool + Sync)| {
            let mut all = vec![];
            go_through(vec![root.clone()], &[root.join("apart")].into(), &Names::new(words), on, &mut |v| all.extend(v));
            all.sort_by(|a, b| a.path.cmp(&b.path));
            all
        };
        let names = |v: Vec<Hit>| v.into_iter().map(|h| (Path::new(&h.path).strip_prefix(&root).unwrap().to_string_lossy().into_owned(), h.folder)).collect::<Vec<_>>();
        assert_eq!(names(look("report *.pdf", &|| true)), [(r"a\b\c\Report 1.pdf".to_string(), false)]);
        assert_eq!(names(look("apart", &|| true)), [("apart".to_string(), true)]);
        assert_eq!(look("report", &|| true).len(), 42);
        // Nobody wants to know any more
        let asked = AtomicUsize::new(0);
        assert!(look("report", &|| asked.fetch_add(1, Relaxed) < 3).len() < 10);
        std::fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn the_index_is_asked_for_words_or_patterns() {
        assert_eq!(names("annual (report", false).unwrap(), "System.FileName:~=\"annual\" AND System.FileName:~=\"report\"");
        assert_eq!(names("report *.pd?", true).unwrap(), "System.FileName:~=\"report\" AND System.FileName:~\"*.pd?\"");
        assert_eq!(names("report *.pd?", false).unwrap(), "System.FileName:~=\"report\" AND System.FileName:~=\".pd\"");
        assert_eq!([names("", true), names("\"", true), names("*", false)], [None, None, None]);
    }
    #[test]
    fn watches_a_folder_until_nobody_wants_to_know() {
        use std::sync::mpsc::{channel, RecvTimeoutError};
        let dir = std::env::temp_dir().join(format!("smooth-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = channel();
        let watch = super::watch(&dir, move || tx.send(()).unwrap_or_default());
        // It takes a moment until somebody looks.
        let heard = (0..100).any(|i| {
            std::fs::write(dir.join("a.json"), i.to_string()).unwrap();
            rx.recv_timeout(std::time::Duration::from_millis(100)).is_ok()
        });
        assert!(heard);
        drop(watch);
        // The thread has gone, and what it had to tell with it.
        let end = std::iter::repeat_with(|| rx.recv_timeout(std::time::Duration::from_secs(20))).find_map(|r| r.err());
        assert_eq!(end, Some(RecvTimeoutError::Disconnected));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn leaves_out_what_programs_keep_for_themselves() {
        for p in [r"D:\app\node_modules\.bin\tsc.cmd", r"C:\Users\me\AppData\Local\Temp\x.txt", r"C:\repo\.git\HEAD", r"C:\py\__pycache__\a.pyc", ""] {
            assert!(!super::of_use(p), "{p}");
        }
        assert!([r"C:\Users\me\Desktop\.gitignore", r"C:\Users\me\Documents\node_modules.txt"].iter().all(|p| super::of_use(p)));
    }
}
