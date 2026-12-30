//! Repositories of GitHub on this computer: where they are, and what Git has just done in them. Nothing is changed there.
use crate::util::{pace, safely, thread};
use crate::Post;
use smooth_core::repos::{branch, in_tables, remotes, stays_here, upstream, Remote, Seen, Step};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Done {
    /// so many are in no remote yet
    Commits(u64),
    Push,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// owner/name
    pub repo: String,
    /// empty between two branches
    pub branch: String,
    pub done: Done,
}

/// how often to look, in ms
const LOOK: u64 = 3000;
/// so many of them, those something has happened in last, are looked at every time, the others in turns
const LIVELY: usize = 8;
const TURNS: usize = 10;
/// new ones are looked for everywhere this often, and beside the others as soon as something changes there
const SEARCH: Duration = Duration::from_secs(10 * 60);
/// how many seconds something may be old to be news in a repository nobody has looked at before
const RECENT: i64 = 60;

/// a thread that looks as long as somebody wants to know
pub fn watch(post: Post<Vec<Event>>) -> Sender<bool> {
    let (tx, rx) = channel();
    thread("repos", move || {
        let mut repos = None::<Repos>;
        loop {
            let on = match &repos {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(_) => rx.recv_timeout(pace(LOOK)),
            };
            match on {
                Ok(false) => repos = None,
                Ok(true) | Err(RecvTimeoutError::Timeout) => {
                    let all = repos.get_or_insert_with(|| Repos::new(places()));
                    let news = safely(|| all.look()).unwrap_or_default();
                    if !news.is_empty() {
                        post(news);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    tx
}

/// where to look for repositories, and how deep: in the folders of the user and on the disks of this computer
fn places() -> Vec<(PathBuf, usize)> {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_absolute());
    home.map(|h| (h, 5)).into_iter().chain(crate::stats::local().into_iter().map(|l| (PathBuf::from(format!("{l}:\\")), 3))).collect()
}
/// folders full of folders nobody keeps repositories in
const OTHERS: [&str; 11] = ["appdata", "node_modules", "target", "venv", "windows", "windows.old", "program files", "program files (x86)", "programdata", "users", "vendor"];
/// more than anybody has where repositories are kept
const FOLDERS: usize = 20_000;

/// the folders Git keeps its own things in, and those the repositories are in
fn find(places: &[(PathBuf, usize)]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut all, mut parents, mut left) = (vec![], vec![], FOLDERS);
    for (root, deep) in places {
        let mut level = vec![root.clone()];
        for depth in 0..=*deep {
            for dir in std::mem::take(&mut level) {
                left = left.saturating_sub(1);
                if left == 0 {
                    return (all, parents);
                }
                let git = own(&dir.join(".git"));
                if let Some(g) = git.clone().filter(|g| !all.contains(g)) {
                    all.push(g);
                    parents.extend(dir.parent().map(PathBuf::from).filter(|p| !parents.contains(p)));
                }
                // There are none within others, unless somebody keeps everything in one
                if depth < *deep && (git.is_none() || dir == *root) {
                    level.extend(inner(&dir));
                }
            }
        }
    }
    (all, parents)
}
fn inner(dir: &Path) -> impl Iterator<Item = PathBuf> {
    // What is hidden, or would have to be fetched from elsewhere first
    const NOT: u32 = FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0 | FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let fine = e.file_type().is_ok_and(|t| t.is_dir()) && !name.starts_with(['.', '$']) && !OTHERS.contains(&name.as_str());
        (fine && e.metadata().is_ok_and(|m| m.file_attributes() & NOT == 0)).then(|| e.path())
    })
}
/// Where Git keeps its own things for a repository. In a second tree, or within another repository, `.git` is a file that tells
fn own(git: &Path) -> Option<PathBuf> {
    // A link could lead to another computer too
    let m = std::fs::symlink_metadata(git).ok().filter(|m| !m.is_symlink())?;
    let mut at = git.to_path_buf();
    if m.is_file() {
        let text = std::fs::read_to_string(git).ok().filter(|_| m.len() < 4096)?;
        at = joined(git.parent()?, text.strip_prefix("gitdir:")?)?;
        if let Ok(main) = std::fs::read_to_string(at.join("commondir")) {
            at = joined(&at, &main)?;
        }
    }
    at.join("HEAD").is_file().then_some(at)
}
/// A path written down in a file. It may not lead to another computer
fn joined(from: &Path, to: &str) -> Option<PathBuf> {
    let mut at = PathBuf::new();
    for c in from.join(to.trim()).components() {
        match c {
            Component::ParentDir => drop(at.pop()),
            Component::CurDir => {}
            c => at.push(c),
        }
    }
    matches!(at.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_))).then_some(at)
}

/// changes with every line that is added
type Stamp = (u64, SystemTime);
fn stamp(file: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.len(), m.modified().ok()?))
}

struct Repos {
    places: Vec<(PathBuf, usize)>,
    all: Vec<Repo>,
    /// the folders they are in, and when these have changed
    parents: Vec<(PathBuf, Option<SystemTime>)>,
    searched: Instant,
    turn: usize,
}
impl Repos {
    fn new(places: Vec<(PathBuf, usize)>) -> Repos {
        let mut r = Repos { places, all: vec![], parents: vec![], searched: Instant::now(), turn: 0 };
        r.search();
        r
    }
    fn search(&mut self) {
        let (found, parents) = find(&self.places);
        self.all.retain(|r| found.contains(&r.git));
        for git in found {
            if self.all.iter().all(|r| r.git != git) {
                self.all.push(Repo { git, ..Default::default() });
            }
        }
        self.parents = parents.into_iter().map(|p| (p.clone(), changed(&p))).collect();
        self.searched = Instant::now();
    }
    /// a new one is mostly beside another
    fn beside(&mut self) {
        for (dir, was) in &mut self.parents {
            let now = changed(dir);
            if std::mem::replace(was, now) != now {
                for git in inner(dir).filter_map(|d| own(&d.join(".git"))) {
                    if self.all.iter().all(|r| r.git != git) {
                        self.all.push(Repo { git, ..Default::default() });
                    }
                }
            }
        }
    }
    fn look(&mut self) -> Vec<Event> {
        if self.searched.elapsed() > SEARCH {
            self.search();
        }
        self.beside();
        let since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) - RECENT;
        self.all.sort_by_key(|r| std::cmp::Reverse(r.last));
        let turn = self.turn;
        self.turn = (turn + 1) % TURNS;
        // Every one is looked at once before that
        let now = |(n, r): &(usize, &mut Repo)| *n < LIVELY || r.last.is_none() || n % TURNS == turn;
        self.all.iter_mut().enumerate().filter(now).flat_map(|(_, r)| r.look(since)).collect()
    }
}
fn changed(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir).ok()?.modified().ok()
}

#[derive(Default)]
struct Repo {
    /// where Git keeps its own things
    git: PathBuf,
    config: (Option<Stamp>, String),
    remotes: Vec<Remote>,
    in_tables: bool,
    logs: HashMap<Log, (Option<Stamp>, Seen)>,
    /// the tables of each tree with those it shares, and when it was looked at first
    tables: HashMap<PathBuf, ([Option<Stamp>; 2], i64)>,
    /// when something has happened here, once somebody has looked
    last: Option<SystemTime>,
}
/// Of which tree, and of what in it. A repository can have several trees, each with a branch of its own
#[derive(Clone, PartialEq, Eq, Hash)]
struct Log {
    tree: PathBuf,
    of: String,
}
impl Repo {
    fn look(&mut self, since: i64) -> Vec<Event> {
        self.last = self.last.or(Some(UNIX_EPOCH));
        let config = self.git.join("config");
        let now = stamp(&config);
        if self.config.0 != now {
            self.config = (now, std::fs::read_to_string(config).unwrap_or_default());
            (self.remotes, self.in_tables) = (remotes(&self.config.1), in_tables(&self.config.1));
        }
        if self.remotes.is_empty() {
            return vec![];
        }
        let others = std::fs::read_dir(self.git.join("worktrees")).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path());
        let trees: Vec<_> = [self.git.clone()].into_iter().chain(others).collect();
        self.logs.retain(|l, _| trees.contains(&l.tree));
        self.tables.retain(|t, _| trees.contains(t));
        trees.into_iter().filter_map(|t| self.look_at(t, since)).collect()
    }
    fn look_at(&mut self, tree: PathBuf, mut since: i64) -> Option<Event> {
        // Whether somebody has used it since the first look. Only then Git is asked about it
        let mut used = self.logs.contains_key(&Log { tree: tree.clone(), of: "HEAD".into() });
        if self.in_tables {
            let now = [&tree, &self.git].map(|t| stamp(&t.join(TABLES)));
            self.last = self.last.max(now[0].map(|s| s.1));
            // Nobody has read what was in them then, so only the time tells what came later
            let (was, first) = self.tables.entry(tree.clone()).or_insert((now, since + RECENT));
            (used, since) = (std::mem::replace(was, now) != now, since.max(*first));
            if !used || !self.harmless(&tree) {
                return None;
            }
        }
        let commits = self.news(&tree, "HEAD".into(), since).into_iter().filter(|s| *s == Step::Commit).count() as u64;
        let at = self.branch(&tree).unwrap_or_default();
        let there = upstream(&self.config.1, &at).filter(|b| *b != at);
        for r in self.remotes.clone() {
            for b in [Some(&at), there.as_ref()].into_iter().flatten().filter(|b| !b.is_empty()) {
                if self.news(&self.git.clone(), format!("refs/remotes/{}/{b}", r.name), since).contains(&Step::Push) {
                    return Some(Event { repo: r.repo, branch: b.clone(), done: Done::Push });
                }
            }
        }
        // They can be somewhere else already, or gone again
        let n = if commits > 0 && used && self.harmless(&tree) { ahead(&tree).unwrap_or(commits) } else { commits };
        (n > 0).then(|| Event { repo: self.remotes[0].repo.clone(), branch: at, done: Done::Commits(n) })
    }
    /// Whether Git stays within this computer when it is asked about this tree. What came out of an archive may hold anything
    fn harmless(&self, tree: &Path) -> bool {
        let shared = || joined(tree, &std::fs::read_to_string(tree.join("commondir")).ok()?);
        let more = match std::fs::read_to_string(tree.join("config.worktree")) {
            Ok(t) => stays_here(&t),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        more && stays_here(&self.config.1) && !self.git.join(r"objects\info\alternates").exists() && (tree == self.git || shared().as_ref() == Some(&self.git))
    }
    fn news(&mut self, tree: &Path, of: String, since: i64) -> Vec<Step> {
        let log = Log { tree: tree.into(), of };
        let now = stamp(&log.file(self.in_tables));
        let (before, seen) = self.logs.entry(log.clone()).or_default();
        if *before == now && *seen != Seen::Never {
            return vec![];
        }
        *before = now;
        self.last = self.last.max(now.map(|s| s.1));
        seen.news(&log.text(self.in_tables).unwrap_or_default(), since)
    }
    fn branch(&self, tree: &Path) -> Option<String> {
        if self.in_tables {
            return git(tree, &["symbolic-ref", "--quiet", "HEAD"]).as_deref().and_then(|r| branch(&format!("ref: {r}")).map(String::from));
        }
        branch(&std::fs::read_to_string(tree.join("HEAD")).ok()?).map(String::from)
    }
}

/// the list of tables, if branches and logs are in some
const TABLES: &str = r"reftable\tables.list";
impl Log {
    /// the file that changes with it
    fn file(&self, in_tables: bool) -> PathBuf {
        if in_tables {
            self.tree.join(TABLES)
        } else {
            self.tree.join("logs").join(&self.of)
        }
    }
    /// its last lines
    fn text(&self, in_tables: bool) -> Option<String> {
        if in_tables {
            let lines = git(&self.tree, &["log", "--walk-reflogs", "--no-show-signature", "--no-mailmap", "--date=unix", "--format=%H %gd%x09%gs", "--max-count=50", &self.of])?;
            // The newest comes first, and the time stands behind the name: `HEAD@{1767085200}`
            let line = |l: &str| {
                let ((id, at), what) = l.split_once('\t').and_then(|(a, what)| Some((a.split_once(' ')?, what)))?;
                Some(format!("0 {id} <> {} +0000\t{what}\n", at.rsplit_once("@{")?.1.strip_suffix('}')?))
            };
            return Some(lines.lines().rev().filter_map(line).collect());
        }
        const END: u64 = 64 * 1024;
        let mut f = std::fs::File::open(self.file(false)).ok()?;
        let long = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(long.saturating_sub(END))).ok()?;
        let mut b = vec![];
        f.take(2 * END).read_to_end(&mut b).ok()?;
        Some(String::from_utf8_lossy(&b).into_owned())
    }
}

/// how many commits are in no remote yet
fn ahead(tree: &Path) -> Option<u64> {
    git(tree, &["rev-list", "--count", "HEAD", "--not", "--remotes"])?.trim().parse().ok()
}
/// What Git says. It is asked about a repository somebody has just used it in, and may not go online for that
fn git(tree: &Path, ask: &[&str]) -> Option<String> {
    let at = |var: &str, rest: &str| std::env::var_os(var).map(|d| PathBuf::from(d).join(rest).into_os_string());
    // GitHub Desktop brings its own along
    let desktop = || {
        let all = std::fs::read_dir(at("LOCALAPPDATA", "GitHubDesktop")?).ok()?.flatten().map(|e| e.path().join(r"resources\app\git\cmd\git.exe"));
        all.filter(|p| p.is_file()).max_by_key(|p| changed(p)).map(PathBuf::into_os_string)
    };
    let places: [&dyn Fn() -> Option<OsString>; 4] = [&|| Some("git".into()), &|| at("ProgramFiles", r"Git\cmd\git.exe"), &|| at("LOCALAPPDATA", r"Programs\Git\cmd\git.exe"), &desktop];
    let run = |program: OsString| {
        let mut c = Command::new(program);
        c.arg("--git-dir").arg(tree).arg("--bare").args(ask).envs([("GIT_NO_LAZY_FETCH", "1"), ("GIT_ALLOW_PROTOCOL", "none"), ("GIT_OPTIONAL_LOCKS", "0"), ("GIT_TERMINAL_PROMPT", "0")]);
        c.stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).output().ok()
    };
    let out = places.iter().filter_map(|p| p()).find_map(run)?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let p = std::env::temp_dir().join(format!("smooth-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&p).unwrap();
            Folder(p)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// somebody who works with Git, without the settings of whoever runs the test
    fn type_in(dir: &Path, line: &str) {
        let none = dir.join("no-such-file");
        let mut c = Command::new("git");
        c.current_dir(dir).args(line.split(' ')).envs([("GIT_CONFIG_GLOBAL", none.as_os_str()), ("GIT_CONFIG_NOSYSTEM", "1".as_ref())]);
        for who in ["AUTHOR", "COMMITTER"] {
            c.env(format!("GIT_{who}_NAME"), "Ada").env(format!("GIT_{who}_EMAIL"), "ada@example.com");
        }
        let out = c.creation_flags(CREATE_NO_WINDOW.0).output().unwrap();
        assert!(out.status.success(), "{line}: {}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn what_git_writes_down_is_news_once() {
        let root = Folder::new("repos-logs");
        let git = root.0.join(r"engine\.git");
        let write = |file: &str, text: &str| {
            let p = git.join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::OpenOptions::new().append(true).create(true).open(p).unwrap().write_all(text.as_bytes()).unwrap();
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let line = |ago: u64, what: &str| format!("0 1 Ada <ada@example.com> {} +0100\t{what}\n", now - ago);
        write("HEAD", "ref: refs/heads/main\n");
        write("logs/HEAD", &(line(9000, "commit (initial): one") + &line(5, "commit: two")));
        let mut all = Repos::new(vec![(root.0.clone(), 2)]);
        assert_eq!((all.all.len(), all.look()), (1, vec![]), "it has nothing to do with GitHub");
        write("config", "[remote \"origin\"]\n\turl = https://github.com/ada/engine.git\n[branch \"main\"]\n\tmerge = refs/heads/trunk\n");
        let event = |branch: &str, done| vec![Event { repo: "ada/engine".into(), branch: branch.into(), done }];
        // Git cannot count anything in here
        assert_eq!((all.look(), all.look()), (event("main", Done::Commits(1)), vec![]));
        write("logs/HEAD", &(line(300, "commit: three") + &line(0, "commit: four")));
        assert_eq!((all.look(), all.look()), (event("main", Done::Commits(2)), vec![]));
        write("logs/refs/remotes/origin/trunk", &line(0, "update by push"));
        assert_eq!((all.look(), all.look()), (event("trunk", Done::Push), vec![]));
        write("logs/refs/remotes/origin/trunk", &line(0, "fetch: fast-forward"));
        write("logs/HEAD", &line(0, "pull: Fast-forward"));
        assert_eq!(all.look(), vec![]);
        // Another one appears next to it, and this one is gone
        std::fs::rename(root.0.join("engine"), root.0.join("motor")).unwrap();
        write("HEAD", "ref: refs/heads/main\n");
        all.look();
        assert_eq!((all.all.len(), all.look()), (2, vec![]));
    }

    #[test]
    fn git_is_not_asked_where_it_could_be_led_elsewhere() {
        let root = Folder::new("repos-elsewhere");
        let write = |file: &str, text: &[u8]| {
            let p = root.0.join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        let harmless = |config: &str, tree: &str| Repo { git: root.0.clone(), config: (None, config.into()), ..Default::default() }.harmless(&root.0.join(tree));
        let (plain, side) = ("[core]\n\tbare = false\n", r"worktrees\side");
        write(r"worktrees\side\commondir", b"../..\n");
        assert!(harmless(plain, "") && harmless(plain, side));
        assert!(!harmless("[include]\n\tpath = more\n", "") && !harmless("[mailmap]\n\tfile = //server/share/x\n", side));
        for common in ["//server/share", r"\\server\share", "../../.."] {
            write(r"worktrees\side\commondir", common.as_bytes());
            assert!(harmless(plain, "") && !harmless(plain, side), "{common}");
        }
        write(r"worktrees\side\commondir", b"../..\n");
        for more in [&b"[include]\n\tpath = more\n"[..], &[0xff]] {
            write(r"worktrees\side\config.worktree", more);
            assert!(harmless(plain, "") && !harmless(plain, side));
        }
        write(r"objects\info\alternates", b"../../other\n");
        assert!(!harmless(plain, ""));
    }

    #[test]
    #[ignore = "works with Git for a while"]
    fn commits_and_pushes_are_noticed() {
        std::thread::scope(|s| {
            for form in ["files", "reftable"] {
                s.spawn(move || somebody_works(form));
            }
        });
    }
    fn somebody_works(form: &str) {
        let root = Folder::new(&format!("repos-{form}"));
        let (work, far, tree) = (root.0.join(r"Documents\engine"), root.0.join("far.git"), root.0.join("tree"));
        std::fs::create_dir_all(&work).unwrap();
        type_in(&root.0, "init --quiet --bare far.git");
        type_in(&work, &format!("init --quiet -b main --ref-format={form}"));
        type_in(&work, "remote add origin https://github.com/ada/engine.git");
        // What is meant for GitHub ends up in a folder here
        type_in(&work, &format!("remote set-url --push origin {}", far.display()));
        let mut all = Repos::new(vec![(root.0.clone(), 3)]);
        let event = |branch: &str, done| Event { repo: "ada/engine".into(), branch: branch.into(), done };
        let mut then = |lines: &[&str], at: &Path, news: &[Event]| {
            for l in lines {
                type_in(at, l);
            }
            assert_eq!(all.look(), news, "{form}: {lines:?}");
            assert_eq!(all.look(), [], "{form}: once is enough");
        };
        let commit = "commit --quiet --allow-empty -m";
        then(&[], &work, &[]);
        then(&[&format!("{commit} one")], &work, &[event("main", Done::Commits(1))]);
        then(&[&format!("{commit} two"), &format!("{commit} three")], &work, &[event("main", Done::Commits(3))]);
        then(&["commit --quiet --allow-empty --amend -m better"], &work, &[]);
        then(&["push --quiet -u origin main"], &work, &[event("main", Done::Push)]);
        then(&["switch --quiet -c fix/a", &format!("{commit} four"), "push --quiet origin fix/a"], &work, &[event("fix/a", Done::Push)]);
        then(&["switch --quiet main"], &work, &[]);
        then(&[&format!("worktree add --quiet -b side {}", tree.display())], &work, &[]);
        then(&[&format!("{commit} five")], &tree, &[event("side", Done::Commits(1))]);
        then(&["push --quiet origin side:other", "push --quiet origin side"], &tree, &[event("side", Done::Push)]);
        // Somebody else who comes later reads the files, but asks Git only after the next change
        let mut later = Repos::new(vec![(root.0.clone(), 3)]);
        // The logs know no less than seconds
        std::thread::sleep(Duration::from_millis(1100));
        assert_eq!(later.look().is_empty(), form == "reftable", "{form}");
        std::thread::sleep(Duration::from_millis(1100));
        type_in(&work, &format!("{commit} six"));
        assert_eq!((later.look(), later.look()), (vec![event("main", Done::Commits(1))], vec![]), "{form}");
    }

    #[test]
    fn repositories_are_found_where_people_keep_them() {
        let root = Folder::new("repos-found");
        let put = |dir: &str| {
            let git = root.0.join(dir);
            std::fs::create_dir_all(&git).unwrap();
            std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
            git
        };
        let (a, b) = (put(r"Documents\GitHub\a\.git"), put(r"b\.git"));
        put(r"b\inner\.git");
        put(r"node_modules\c\.git");
        put(r"1\2\3\4\.git");
        std::fs::create_dir_all(root.0.join(r"empty\.git")).unwrap();
        // A second tree belongs to the first one, and nobody is led to another computer
        std::fs::create_dir_all(a.join(r"worktrees\t")).unwrap();
        std::fs::write(a.join(r"worktrees\t\commondir"), "../..\n").unwrap();
        for (name, to) in [("t", a.join(r"worktrees\t").to_string_lossy().replace('\\', "/")), ("u", r"\\server\share\x.git".into()), ("v", "//server/share/x.git".into())] {
            std::fs::create_dir_all(root.0.join(name)).unwrap();
            std::fs::write(root.0.join(name).join(".git"), format!("gitdir: {to}\n")).unwrap();
        }
        let (mut found, parents) = find(&[(root.0.clone(), 3)]);
        found.sort();
        assert_eq!(found, [a, b]);
        assert!(parents.contains(&root.0.join(r"Documents\GitHub")) || parents.contains(&root.0), "{parents:?}");
    }
}
