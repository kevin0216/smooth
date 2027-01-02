//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use crate::ask::{self, Audience, Outcome, Who};
use crate::state::{Google, Reply, Source};
use smooth_core::agents::{Agent, Maker};
use smooth_core::color::Color;
use smooth_core::config::{Ai, Config, Tool};
use smooth_core::date::{self, Date};
use smooth_core::dictionary;
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::github::Kinds;
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::lyrics::{self, Song};
use smooth_core::place::{self, Here, Spot};
use smooth_core::removal::Remove;
use smooth_core::run::{Command, Entry};
use smooth_core::stash::{is_shot, picture_sum, read_text, Picture, StashKind};
use smooth_core::usage::{self, Plan};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, safely, thread, to_local, wait, worker, Job};
use smooth_platform::Post;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Which of several answers to the same question counts. A slow one may arrive after a newer one, or after what it is
/// about was removed from the settings. Each answer carries the number of its question.
pub struct Turn(AtomicU64);
impl Turn {
    /// Another question: answers to the ones before no longer count.
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, SeqCst) + 1
    }
    /// the one that counts now
    pub fn now(&self) -> u64 {
        self.0.load(SeqCst)
    }
    pub fn counts(&self, turn: u64) -> bool {
        self.now() == turn
    }
}
pub static WEATHER: Turn = Turn(AtomicU64::new(0));
pub static TOWNS: Turn = Turn(AtomicU64::new(0));
pub static CALENDARS: Turn = Turn(AtomicU64::new(0));
pub static GITHUB: Turn = Turn(AtomicU64::new(0));
pub static DAYS: Turn = Turn(AtomicU64::new(0));
pub static DOCUMENTS: Turn = Turn(AtomicU64::new(0));

/// Everything that arrives from other threads. A number in front is the turn it belongs to.
pub enum Msg {
    /// a key, and when it was pressed
    Key(os::keys::Key, Instant),
    /// the full name of the user
    User(String),
    /// What is pinned in the Start menu of Windows, if it tells.
    StartPins(Option<Vec<smooth_core::tasks::Shortcut>>),
    Track(Option<os::media::Track>),
    Players(Vec<os::media::Player>),
    /// Recordings of the song with that key; `None` if nobody answered.
    Songs(String, Option<Vec<Song>>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    Input(smooth_core::ime::Input),
    /// A Bluetooth device has connected or left.
    Device,
    Screens(Vec<os::power::Screen>),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    Charge(smooth_core::charge::Charge),
    Thunderbolt(smooth_core::thunderbolt::Thunderbolt),
    Cellular(smooth_core::cellular::Cellular),
    Hotspot(smooth_core::hotspot::Hotspot),
    InUse(os::privacy::InUse),
    /// Windows is in Xbox mode, or no longer.
    Xbox(bool),
    Desks(os::desks::Desks),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Numbers(os::badges::Numbers),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Copied(Copied),
    /// something from the stash is on the clipboard, or not, and where it is to be pasted
    Placed(StashKind, Option<crate::clips::Pasting>, Placed),
    /// Pictures dropped on the bar that were no files, and the text that came with them.
    Brought(Vec<Copied>, Option<String>),
    Downloaded(os::downloads::Download),
    /// Can Windows read words in pictures?
    Reads(bool),
    /// The words in a picture, or what went wrong.
    Words(Result<String, String>),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// The button is up, but whoever is below takes some time.
    LetGo,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    /// Nobody was there to hear of the click on a notification of that app.
    Unheard(String),
    /// An app with that name could not open what was dropped on it.
    NotOpened(String),
    /// To be pinned to the bar behind that app, or first of all.
    Dropped(Vec<smooth_core::tasks::Shortcut>, Option<String>),
    /// A file that could not be written.
    NotSaved(PathBuf),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// Something was written in our own folder, by us or by somebody else.
    DataChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<smooth_core::tasks::Shortcut>),
    /// whether Windows starts Smooth, and what went wrong
    Autostart(bool, Option<String>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    /// what can be started by its name
    Programs(HashMap<String, String>),
    /// what is in a folder that was typed
    Folder(String, Vec<Entry>),
    /// Windows has run a line, or it could not
    Ran(String, Result<(), os::run::Trouble>),
    /// The last files of the app whose menu was opened.
    Documents(u64, Vec<String>),
    Files(String, Vec<os::files::Hit>),
    /// some more files for these words, and whether this was all
    Walked(String, Vec<os::files::Hit>, bool),
    /// what the dictionary says about a word
    Meanings(String, Reply),
    /// the weather at a place, if it could be had
    Weather(u64, (f64, f64), Option<Weather>),
    Towns(u64, Vec<Town>),
    Here(Here),
    /// what the town is called that this is in
    Place(Spot, Option<String>),
    /// what one of the calendars has; nothing at all if Windows does not show its own
    Events(u64, Source, Option<Vec<Event>>),
    /// how things are with the account of Google
    Google(Google),
    GoogleKey(smooth_core::google::Key),
    /// something to tell the user: what it is about, and more
    Say(String, String),
    Github(u64, crate::github::Found),
    /// the days GitHub was asked about, with how much was done on each, and what it was for those there is an answer for
    Days(u64, Vec<(Date, u32)>, Vec<(Date, Kinds)>),
    /// The notification with this id is done for that account of GitHub, or why not
    Settled(String, String, Result<(), String>),
    /// what GitHub answers when it is asked for notifications, if somebody has signed in
    News(Option<os::web::Answer>),
    /// what Git has done in the repositories here
    Repos(Vec<os::repos::Event>),
    /// what Phone Link says about the phone
    Phone(os::phone::Found),
    Limits(Vec<Plan>, Found),
    /// everything has been looked at that was asked for
    Refreshed,
    /// One of the programs has answered, or a file with limits was written.
    MoreLimits,
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The agents of a program, if they could be read, and the files that tell about them where they are not always the same.
    Agents(Maker, Option<Vec<Agent>>, Vec<PathBuf>),
    /// The desktop picture of every screen, the accent colour of the main one, and blurred pictures for the glass.
    Wallpaper(Vec<(isize, Pixels)>, Option<Color>, Vec<(isize, Pixels)>),
    /// The wallpaper may have changed.
    DesktopChanged,
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// The drives that can be pulled out.
    Drives(Vec<os::drives::Drive>),
    /// Whether that one may be pulled out now.
    Ejected(os::drives::Drive, bool),
    /// What is in the recycle bin now.
    Recycled(String),
    ChosenTool(Tool, String),
    /// The settings are in the file the user chose, or what went wrong.
    Kept(Result<(), String>),
    /// Settings from such a file; `None` if there are none in it.
    Loaded(Option<Box<Config>>),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads. What is far away has one
/// of its own, so that it never keeps the others waiting.
pub struct Loader(Sender<Wanted>);
/// what it is about, and a window of the app if there is one
type Wanted = (String, Option<isize>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        fn load(link: &Link, (key, window): Wanted) {
            let p = safely(|| crate::icons::load(&key, window)).flatten();
            link.send(Msg::Icon(key, p));
        }
        let ((tx, rx), (far, slow)) = (channel::<Wanted>(), channel::<Wanted>());
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, far, link) = (rx.clone(), far.clone(), link.clone());
            thread("pictures", move || loop {
                let next = rx.lock().unwrap().recv();
                match next {
                    Ok(w) if crate::icons::far(&w.0) => drop(far.send(w)),
                    Ok(w) => load(&link, w),
                    Err(_) => return,
                }
            });
        }
        let link = link.clone();
        thread("far pictures", move || slow.into_iter().for_each(|w| load(&link, w)));
        Loader(tx)
    }
    pub fn load(&self, key: String, window: Option<isize>) {
        let _ = self.0.send((key, window));
    }
}

/// What has to do with our own files is done one after the other by a thread of its own. The disk may be busy or asleep, and
/// nobody should have to wait for it.
pub struct Disk(Sender<Job>);
impl Disk {
    pub fn new() -> Disk {
        Disk(worker("disk"))
    }
    pub fn give(&self, job: impl FnOnce() + Send + 'static) {
        let _ = self.0.send(Box::new(job));
    }
    /// Wait until all of it is done, but not for longer than that.
    pub fn finish(&self, time: Duration) {
        let (tx, rx) = channel();
        self.give(move || {
            let _ = tx.send(());
        });
        wait(&rx, time);
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// What became of something that was to be put on the clipboard.
pub enum Placed {
    Done,
    /// the file is no longer there
    Gone,
    /// another program did not let go of the clipboard
    Refused,
}
enum Ask {
    /// something was copied somewhere
    Look,
    /// the text, for a field of ours
    Read(Sender<String>),
    /// some text, and whether nobody else is to keep a note of it
    Write(String, bool, Sender<bool>),
    /// something from the stash, and where it is to be pasted
    Place(StashKind, Option<crate::clips::Pasting>),
}
/// The clipboard. All of it happens on a thread of its own: programs may take their time to hand over what was copied,
/// and a big picture takes a while to read and to save.
pub struct Board {
    tx: Sender<Ask>,
    link: Link,
    /// Automatic checks leave the user's clipboard alone.
    hands_off: bool,
}
impl Board {
    /// how long the interface waits for text
    const SOON: Duration = Duration::from_millis(250);

    pub fn new(link: &Link, hands_off: bool) -> Board {
        let (tx, rx) = channel::<Ask>();
        let own = link.clone();
        thread("clipboard", move || {
            let (reader, mut sequence) = (os::clipboard::reader(), 0);
            for ask in rx {
                match ask {
                    Ask::Look => {
                        // Some programs clear it first and open it again to fill it, and would find us in the way.
                        std::thread::sleep(Duration::from_millis(20));
                        // Whatever other programs put there
                        if let Some(c) = safely(|| look(&own, reader, &mut sequence)).flatten() {
                            own.send(Msg::Copied(c));
                        }
                    }
                    Ask::Read(tx) => {
                        let _ = os::clipboard::read_text(own.host).map(|t| tx.send(t));
                    }
                    Ask::Write(t, true, tx) => {
                        let _ = tx.send(os::clipboard::write_secret(own.host, &t));
                    }
                    Ask::Write(t, false, tx) => {
                        let _ = tx.send(os::clipboard::write(own.host, &os::clipboard::Clip::Text(t)));
                    }
                    Ask::Place(kind, to) => {
                        let done = safely(|| place(own.host, &kind)).unwrap_or(Placed::Refused);
                        own.send(Msg::Placed(kind, to, done));
                    }
                }
            }
        });
        Board { tx, link: link.clone(), hands_off }
    }
    pub fn look(&self) {
        let _ = self.tx.send(Ask::Look);
    }
    /// the text on it, if there is any and it comes soon
    pub fn text(&self) -> Option<String> {
        let (tx, rx) = channel();
        if self.hands_off || self.tx.send(Ask::Read(tx)).is_err() {
            return None;
        }
        wait(&rx, Self::SOON)
    }
    /// copy some text
    pub fn copy(&self, t: &str) -> bool {
        self.write(t, false)
    }
    /// copy a code, which has no business in a list of what was copied
    pub fn copy_secret(&self, t: &str) -> bool {
        self.write(t, true)
    }
    fn write(&self, t: &str, secret: bool) -> bool {
        let (tx, rx) = channel();
        self.hands_off || self.tx.send(Ask::Write(t.into(), secret, tx)).is_ok() && wait(&rx, Self::SOON) == Some(true)
    }
    /// copy something from the stash (the answer is `Msg::Placed`)
    pub fn place(&self, kind: StashKind, to: Option<crate::clips::Pasting>) {
        if self.hands_off {
            self.link.send(Msg::Placed(kind, to, Placed::Done));
        } else {
            let _ = self.tx.send(Ask::Place(kind, to));
        }
    }
}
/// Read what was copied, unless it is what was read last.
fn look(link: &Link, reader: isize, sequence: &mut u32) -> Option<Copied> {
    // What we copied ourselves is already where it belongs.
    if os::clipboard::owner() == link.host {
        return None;
    }
    // Asked first: the program may be gone once its picture has been read.
    let mut from = os::clipboard::owner_program().unwrap_or_default();
    // The Snipping Tool gives up saving its file when somebody opens the clipboard before it is done.
    if is_shot(&from, os::keys::since_snip()) {
        os::clipboard::settle();
        // Something else may have been copied meanwhile.
        from = os::clipboard::owner_program().unwrap_or(from);
    }
    let shot = || is_shot(&from, os::keys::since_snip());
    let plain = |kind| Some(Copied { kind, picture: None, small: None });
    match os::clipboard::read_changed(reader, sequence)? {
        os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
        os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
        os::clipboard::Clip::Image(p) => keep_picture(&p, None, shot()),
        os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), shot()),
    }
}
/// Put it on the clipboard, if it is still there.
fn place(host: isize, kind: &StashKind) -> Placed {
    let clip = match kind {
        StashKind::Code { code, .. } => return if os::clipboard::write_secret(host, code) { Placed::Done } else { Placed::Refused },
        StashKind::Text(t) => os::clipboard::Clip::Text(t.clone()),
        StashKind::Files(f) => {
            // Whoever gets a file from another computer finds out by itself whether it is there
            let there = |f: &&String| !os::run::near(f) || Path::new(f).exists();
            let f: Vec<String> = f.iter().inspect(|f| os::vault::lend(f)).filter(there).cloned().collect();
            if f.is_empty() {
                return Placed::Gone;
            }
            os::clipboard::Clip::Files(f)
        }
        StashKind::Image(p) => match os::vault::read(p) {
            Ok(b) => os::clipboard::Clip::Png(b),
            Err(_) => return Placed::Gone,
        },
    };
    if os::clipboard::write(host, &clip) {
        Placed::Done
    } else {
        Placed::Refused
    }
}
/// Keep pictures that came as the bytes of a file. Whatever cannot be read is left out.
pub fn bring(link: &Link, pictures: Vec<Vec<u8>>, text: Option<String>) {
    let link = link.clone();
    thread("bring", move || {
        let one = |b: &Vec<u8>| {
            let png = b.starts_with(b"\x89PNG").then_some(&b[..]);
            // Never a screenshot, whatever was pressed a moment ago.
            keep_picture(&os::image::decode(b, 0).ok()?, png, false)
        };
        link.send(Msg::Brought(pictures.iter().filter_map(one).collect(), text));
    });
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, shot: bool) -> Option<Copied> {
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = picture_sum(p.w, p.h, &p.bgra);
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = Some(old).filter(|o| o.exists()).or_else(there).unwrap_or_else(|| {
        let what = if shot { tr("Screenshot") } else { tr("Picture") };
        own.join(format!("{what} {}.png", date::stamp(os::util::local_now())))
    });
    let bytes = match os::vault::read(&path) {
        Ok(b) => b.len(),
        // Not there yet, or sealed with a key that is gone.
        Err(_) => {
            let b = png.map_or_else(|| os::image::png(p), |b| Ok(b.to_vec())).ok()?;
            let n = b.len();
            smooth_core::store::write_atomic(&path, &os::vault::seal(b)).ok()?;
            n
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: bytes as u64, shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

pub fn reads(link: &Link) {
    let link = link.clone();
    thread("reads", move || link.send(Msg::Reads(os::ocr::ready())));
}
pub fn words(link: &Link, path: String) {
    let link = link.clone();
    thread("words", move || link.send(Msg::Words(os::ocr::read(&path).map(|l| read_text(&l)).map_err(|e| e.message()))));
}

/// Measures the computer when asked. `None`: nobody looks any more.
pub fn stats(link: &Link) -> Sender<Option<os::stats::Ask>> {
    let (tx, rx) = channel::<Option<os::stats::Ask>>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut ask) = rx.recv() {
            while let Ok(next) = rx.try_recv() {
                ask = next;
            }
            let Some(ask) = ask else {
                s.rest();
                continue;
            };
            let now = s.sample(&ask);
            let list = match &ask.top {
                Some((by, windows)) => Some(s.top(6, *by, windows)),
                None => {
                    s.clear_top();
                    None
                }
            };
            link.send(Msg::Stats(now, list));
        }
    });
    tx
}

/// starting with Windows: what the user wants, or None to only look (the Task Scheduler may take a while to answer)
pub fn startup(link: &Link, hands_off: bool) -> Sender<Option<bool>> {
    let (tx, rx) = channel::<Option<bool>>();
    let link = link.clone();
    thread("startup", move || {
        if !hands_off {
            crate::install::mend_autostart();
            crate::install::start_earlier();
        }
        link.send(Msg::Autostart(crate::install::autostart(), None));
        for wish in rx {
            let failed = wish.and_then(|on| crate::install::set_autostart(on).err());
            link.send(Msg::Autostart(crate::install::autostart(), failed.map(|e| e.message())));
        }
    });
    tx
}

static APPS: AtomicU64 = AtomicU64::new(0);
pub fn apps(link: &Link) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        let games = os::apps::steam();
        fn key(a: &os::apps::App) -> (&str, &str) {
            (&a.id, &a.name)
        }
        let shortcuts = smooth_core::tasks::steam_shortcuts(v.iter().map(key), games.iter().map(key));
        for (g, shortcut) in games.into_iter().zip(shortcuts) {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(i) = shortcut {
                let a = &mut v[i];
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
pub fn drives(link: &Link) {
    let link = link.clone();
    thread("drives", move || link.send(Msg::Drives(os::drives::list())));
}
pub fn eject(link: &Link, d: os::drives::Drive) {
    let link = link.clone();
    thread("eject", move || {
        let done = os::drives::eject(&d);
        link.send(Msg::Ejected(d, done));
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
/// Do this on a thread of its own, unless the one before is still at it: a folder in the network may take long to answer.
fn once(busy: &'static AtomicBool, name: &str, job: impl FnOnce() + Send + 'static) {
    if !busy.swap(true, SeqCst) {
        thread(name, move || {
            safely(job);
            busy.store(false, SeqCst);
        });
    }
}
/// Ask Windows what is pinned in its Start menu.
pub fn start_pins(link: &Link) {
    let link = link.clone();
    thread("start-pins", move || link.send(Msg::StartPins(os::apps::start_pins())));
}
pub fn recent(link: &Link) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let link = link.clone();
    once(&BUSY, "recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn programs(link: &Link) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let link = link.clone();
    once(&BUSY, "programs", move || link.send(Msg::Programs(os::run::programs())));
}
pub fn folder(link: &Link, folder: String) {
    let link = link.clone();
    thread("folder", move || {
        let all = os::run::entries(&folder);
        link.send(Msg::Folder(folder, all))
    });
}
/// have Windows run a line
pub fn ask(link: &Link, line: String, c: Command, admin: bool) {
    let link = link.clone();
    thread("run", move || link.send(Msg::Ran(line, os::run::ask(&c, admin))));
}
pub fn documents(link: &Link, id: String) {
    let (link, turn) = (link.clone(), DOCUMENTS.next());
    thread("documents", move || link.send(Msg::Documents(turn, os::jumps::recent(&id))));
}
/// Without this one, and with the next in its place.
pub fn forget_recent(link: &Link, path: String) {
    let link = link.clone();
    thread("recent", move || {
        os::apps::forget_recent(&path);
        link.send(Msg::Recent(os::apps::recent(6)))
    });
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
/// `found` tells whether something else has this name already. `everything`: ask the program of that name first, if it runs.
pub fn files(link: &Link, query: String, found: bool, everything: bool) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        if let Some(hits) = everything.then(|| os::files::everything(&query, MAX)).flatten() {
            if current() {
                link.send(Msg::Files(query, hits));
            }
            return;
        }
        let mut hits = os::files::search(&query, false, MAX).unwrap_or_default();
        if current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < MAX && current() {
            let more = os::files::elsewhere(&query, false, MAX - hits.len());
            if !more.is_empty() && current() {
                hits.extend(more);
                link.send(Msg::Files(query.clone(), hits.clone()));
            }
        }
        if hits.is_empty() && !found && current() {
            // Perhaps something was mistyped
            let like = os::files::similar(&query, MAX);
            if !like.is_empty() && current() {
                link.send(Msg::Files(query, like));
            }
        }
    });
}

/// Files on all drives: at first what Windows knows of, then by looking everywhere
pub fn walk(link: &Link, words: String) {
    // Ten or twenty seconds are usual, but there are disks with very many files
    const TIME: Duration = Duration::from_secs(60);
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("walk", move || {
        let (started, n) = (Instant::now(), AtomicUsize::new(0));
        let current = || QUERY.load(SeqCst) == turn;
        let on = || current() && n.load(SeqCst) < FILES && started.elapsed() < TIME;
        let mut found = |v: Vec<os::files::Hit>| {
            n.fetch_add(v.len(), SeqCst);
            link.send(Msg::Walked(words.clone(), v, false));
        };
        found(os::files::search(&words, true, FILES / 4).unwrap_or_default());
        if on() {
            found(os::files::elsewhere(&words, true, FILES / 4));
        }
        if on() {
            os::files::walk(&words, &on, &mut found);
        }
        if current() {
            link.send(Msg::Walked(words, vec![], true));
        }
    });
}
/// as many are enough, more of the name helps better
pub const FILES: usize = 200;
/// Nobody waits for files any more
pub fn stop_looking() {
    QUERY.fetch_add(1, SeqCst);
}

pub fn look_up(link: &Link, word: String) {
    let link = link.clone();
    thread("dictionary", move || {
        let ask = |url: &str| match os::web::get(url) {
            Err(e) if os::web::missing(&e) => Ok(None),
            r => r.map(Some),
        };
        let reply = dictionary::explain(&word, &smooth_core::i18n::read(), ask).map_or(Reply::Failed, Reply::Is);
        link.send(Msg::Meanings(word, reply));
    });
}

/// `at`: latitude and longitude
pub fn weather(link: &Link, at: (f64, f64), air: bool) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max,sunrise,sunset&timezone=auto&forecast_days=7",
        at.0, at.1
    );
    let air = air.then(|| format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.3}&longitude={:.3}&current=european_aqi,us_aqi", at.0, at.1));
    let (link, turn) = (link.clone(), WEATHER.next());
    thread("weather", move || {
        let mut w = os::web::get(&url).ok().and_then(|j| feeds::weather(&j));
        if let (Some(w), Some(air)) = (&mut w, air) {
            w.air = os::web::get(&air).ok().and_then(|j| feeds::air(&j));
        }
        link.send(Msg::Weather(turn, at, w))
    });
}
pub fn songs(link: &Link, key: String, url: String) {
    let link = link.clone();
    thread("lyrics", move || {
        let found = match os::web::get(&url) {
            Ok(j) => Some(lyrics::songs(&j)),
            Err(e) if os::web::missing(&e) => Some(vec![]),
            Err(_) => None,
        };
        link.send(Msg::Songs(key, found))
    });
}
pub fn locate(link: &Link, ask: bool) {
    let link = link.clone();
    thread("location", move || link.send(Msg::Here(safely(|| os::location::look(ask)).unwrap_or(Here::Unknown))));
}
/// up to `count` towns with this name, or one like it, in the language of the user, those with just this name first
fn called(name: &str, count: u32) -> Vec<Town> {
    // It knows `zh`, but not `zh-tw`.
    let lang = smooth_core::i18n::language_code().split('-').next().unwrap_or("en");
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count={count}&language={lang}&name={}", smooth_core::search::encode(name));
    os::web::get(&url).map(|j| feeds::towns(&j, name)).unwrap_or_default()
}
pub fn towns(link: &Link, name: &str) {
    let (link, turn, names) = (link.clone(), TOWNS.next(), feeds::town_names(name));
    thread("towns", move || {
        let ask = |name: &String| Some(called(name, 50)).filter(|t| !t.is_empty());
        link.send(Msg::Towns(turn, names.iter().find_map(ask).unwrap_or_default()));
    });
}
pub fn town_at(link: &Link, at: Spot) {
    let link = link.clone();
    thread("town", move || {
        let name = os::web::get(&at.question()).ok().and_then(|j| place::town(&j));
        // There may be many of that name, and this one is not in every list
        let name = name.map(|n| at.inside(&called(&n, 50)).map_or(n, |t| t.name.clone()));
        link.send(Msg::Place(at, name));
    });
}
/// The days of which calendars are read.
pub fn days() -> (Date, Date) {
    let today = Date::of(os::util::local_now());
    (today.add(-60), today.add(370))
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, windows: bool, google: bool, urls: Vec<String>) {
    // Many years of appointments can be longer than other documents.
    const LARGEST: usize = 32 << 20;
    let (link, turn) = (link.clone(), CALENDARS.next());
    thread("calendars", move || {
        let (from, to) = days();
        if windows {
            link.send(Msg::Events(turn, Source::Windows, os::calendar::events(from, to).ok()));
        }
        if google {
            crate::google::look(&link, (from, to));
        }
        let dir = data_dir().join("calendars");
        if !urls.is_empty() {
            let _ = std::fs::create_dir_all(&dir);
        }
        let mut all = vec![];
        let mut keep = std::collections::HashSet::new();
        for u in &urls {
            let local = std::path::Path::new(u).is_file();
            let name = format!("{:016x}.ics", hash(u));
            let copy = dir.join(&name);
            let text = if local {
                ics::read_file(std::path::Path::new(u), LARGEST).unwrap_or_default()
            } else {
                keep.insert(name);
                match os::web::get_up_to(u, LARGEST) {
                    Ok(t) if ics::whole(&t) => {
                        let _ = smooth_core::store::write_atomic(&copy, t.as_bytes());
                        t
                    }
                    _ => std::fs::read_to_string(&copy).unwrap_or_default(),
                }
            };
            all.extend(ics::events(&text, from, to, &to_local));
        }
        // Remove cached copies of calendars that were removed from settings.
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".ics") && !keep.contains(&name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        if !urls.is_empty() {
            link.send(Msg::Events(turn, Source::Addresses, Some(all)));
        }
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Where the status line command leaves what Claude Code told it about an account; the usual one has no name.
pub fn claude_file(account: &str) -> PathBuf {
    data_dir().join(if account.is_empty() { "claude.json".into() } else { format!("claude-{account}.json") })
}
fn age(p: &Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// A change to local sign-in state can mean a different account.
    pub codex_since: Option<i64>,
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// The same for Orca.
    pub orca: Option<usize>,
    /// The Claude app writes its limits down here.
    pub claude: bool,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
    /// GitHub Copilot has been used on this PC, and OpenCode.
    pub copilot: bool,
    pub opencode: bool,
    /// What came of asking Claude Code and Codex.
    pub asked: [Outcome; 2],
}

pub fn agents(link: &Link, by: Maker) {
    let link = link.clone();
    thread("agents", move || {
        let (all, files) = match by {
            Maker::T3 => (os::agents::root().and_then(|r| os::agents::read(&r)).map(|r| smooth_core::agents::agents(&r, by)), vec![]),
            Maker::OpenCode => (os::opencode::database().and_then(|f| os::opencode::read(&f)).map(|r| smooth_core::agents::agents(&r, by)), vec![]),
            Maker::Copilot => os::copilot::root().map(|r| os::copilot::read(&r)).map_or((None, vec![]), |(all, files)| (Some(all), files)),
        };
        link.send(Msg::Agents(by, all, files));
    });
}
/// Tells the limits, and asks the programs themselves if what they left is old and somebody would see the answer.
pub fn limits(link: &Link, cfg: &Ai, by: Audience) {
    let (link, cfg, since) = (link.clone(), cfg.clone(), Instant::now());
    let asked = by == Audience::Asked;
    thread("limits", move || {
        let new = tell_limits(&link, &cfg, by);
        if asked {
            // Whoever waits gets the answers of the programs too
            if let Some((all, found)) = new.then(|| read_limits(&cfg, false)).flatten() {
                link.send(Msg::Limits(all, found));
            }
            // Files take no time at all, and a word on a button wants to be read
            std::thread::sleep(Duration::from_millis(500).saturating_sub(since.elapsed()));
            link.send(Msg::Refreshed);
        } else if new {
            link.send(Msg::MoreLimits);
        }
    });
}
/// `true` if one of the programs has answered since.
fn tell_limits(link: &Link, cfg: &Ai, by: Audience) -> bool {
    let Some((all, found)) = read_limits(cfg, by == Audience::Asked) else { return false };
    let seen = |id: &str| all.iter().find(|p| p.id == id).map(|p| p.seen);
    let asks = [(Who::Claude, cfg.claude && cfg.ask_claude, seen("claude")), (Who::Codex, cfg.codex && cfg.ask_codex, seen("codex"))];
    // Nobody waits for the answers.
    link.send(Msg::Limits(all, found));
    let mut new = false;
    for (who, wanted, seen) in asks {
        if wanted {
            new |= ask::ask(who, seen, by);
        } else {
            ask::forget(who);
        }
    }
    new
}
/// Reads the limits the tools left on this computer, and whatever else the settings name. `None` if somebody signed in meanwhile.
/// `now`: see `fetched`
fn read_limits(cfg: &Ai, now: bool) -> Option<(Vec<Plan>, Found)> {
    let app = claude_app_file();
    let claude = app.is_some();
    let mut all = vec![];
    if cfg.claude {
        // An account nobody has used for a month is probably gone.
        let recent = os::util::now() - 30 * 86400;
        let told = smooth_core::store::claude_files(&data_dir()).into_iter().filter_map(|(account, f)| usage::claude_of(&account, &os::util::read(&f)?, age(&f)?));
        all.extend(told.filter(|p| p.id == "claude" || p.seen > recent));
        all.extend(app.and_then(claude_app));
        all.extend(ask::known(Who::Claude).0.filter(|_| cfg.ask_claude));
    }
    let home = cfg.codex.then(codex_home).flatten();
    let since = || age(&home.as_ref()?.join("auth.json"));
    let codex_since = since();
    if let Some(home) = &home {
        all.extend(codex(home.join("sessions"), codex_since));
        let (asked, _) = ask::known(Who::Codex);
        if asked.as_ref().is_some_and(|p| codex_since.is_some_and(|t| p.seen < t)) {
            ask::forget(Who::Codex);
        } else {
            all.extend(asked.filter(|_| cfg.ask_codex));
        }
    }
    let files = os::agents::limits(cfg.t3);
    let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|t| usage::t3(t)).collect();
    // It reads all accounts together, so one that stayed behind was removed there.
    let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
    t3.retain(|p| p.seen > newest - 86400);
    let orca = orca_file().map(|f| if cfg.orca { orca(f) } else { vec![] });
    let mut found = Found {
        codex_since,
        t3: files.map(|_| t3.len()),
        orca: orca.as_ref().map(Vec::len),
        claude,
        own: vec![],
        copilot: os::copilot::root().is_some(),
        opencode: os::opencode::database().is_some(),
        asked: [Who::Claude, Who::Codex].map(|w| ask::known(w).1),
    };
    all.extend(t3);
    all.extend(orca.into_iter().flatten());
    for s in &cfg.sources {
        let own = match s.starts_with("https://") {
            true => usage::own(&fetched(s, now), s, os::util::now()),
            false => os::util::read(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
        };
        found.own.push(own.len());
        all.extend(own);
    }
    // A slow custom source may have kept this worker alive across an account switch.
    (since() == codex_since).then(|| (usage::in_order(usage::merge(all)), found))
}
/// Tells when a file with limits of one's own changes, for as long as the answer is kept. Others may be written all the time next to it.
pub fn watch_source(link: &Link, path: &str) -> Option<os::files::Watch> {
    let (link, path) = (link.clone(), PathBuf::from(path));
    let dir = path.parent()?.to_path_buf();
    let written = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    let mut last = written(&path);
    os::files::watch(&dir, move || {
        let now = written(&path);
        if now != std::mem::replace(&mut last, now) {
            link.send(Msg::MoreLimits);
        }
    })
}
/// A page that was asked for before.
struct Page {
    url: String,
    text: String,
    /// When it came. `None` while somebody is still waiting for it.
    at: Option<Instant>,
}
/// A page, asked for at most every five minutes, or `now`, but not with every click.
fn fetched(url: &str, now: bool) -> String {
    static KEPT: Mutex<Vec<Page>> = Mutex::new(vec![]);
    kept(&KEPT, url, if now { 5 } else { 290 }, || os::web::get(url).ok())
}
/// Nobody waits for a page that somebody else is fetching: a server may take very long, and the other limits have nothing to do with it.
/// `time`: for how many seconds it is good.
fn kept(pages: &Mutex<Vec<Page>>, url: &str, time: u64, get: impl FnOnce() -> Option<String>) -> String {
    {
        let mut pages = pages.lock().unwrap();
        match pages.iter_mut().find(|p| p.url == url) {
            Some(p) if p.at.is_none_or(|t| t.elapsed().as_secs() < time) => return p.text.clone(),
            Some(p) => p.at = None,
            None => pages.push(Page { url: url.into(), text: String::new(), at: None }),
        }
    }
    let got = get();
    let mut pages = pages.lock().unwrap();
    match got {
        Some(text) => {
            if let Some(p) = pages.iter_mut().find(|p| p.url == url) {
                (p.text, p.at) = (text.clone(), Some(Instant::now()));
            }
            text
        }
        None => {
            pages.retain(|p| p.url != url);
            String::new()
        }
    }
}
type Dated = (std::time::SystemTime, PathBuf);
fn orca_file() -> Option<Dated> {
    let f = PathBuf::from(std::env::var_os("APPDATA")?).join(r"orca\orca-usage-readings.json");
    Some((f.metadata().ok()?.modified().ok()?, f))
}
/// It keeps many readings, so they are only gone through again when there are new ones.
fn orca(f: Dated) -> Vec<Plan> {
    static KEPT: Mutex<Option<(Dated, Vec<Plan>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap();
    match &*kept {
        Some((of, plans)) if *of == f => plans.clone(),
        _ => {
            let plans = os::util::read(&f.1).map(|t| usage::orca(&t)).unwrap_or_default();
            kept.insert((f, plans)).1.clone()
        }
    }
}
/// In the folder of the Claude app: there is one for each edition of it, including MSIX packages.
fn claude_app_file() -> Option<Dated> {
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    claude_app_file_in(dir("LOCALAPPDATA").as_deref(), dir("APPDATA").as_deref())
}
fn claude_app_file_in(local: Option<&Path>, roaming: Option<&Path>) -> Option<Dated> {
    const NAME: &str = "plan-usage-history.json";
    let editions = local.into_iter().flat_map(|d| std::fs::read_dir(d.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path()));
    let msix = local.into_iter().flat_map(|d| {
        std::fs::read_dir(d.join("Packages"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("claude_"))
            .map(|e| e.path().join(r"LocalCache\Roaming\Claude"))
    });
    let files = editions.chain(msix).chain(roaming.map(|d| d.join("Claude"))).map(|d| d.join(NAME));
    files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)
}
fn claude_app(f: Dated) -> Option<Plan> {
    // It is written a few times an hour and looked at more often.
    static KEPT: Mutex<Option<(Dated, String)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap();
    if kept.as_ref().is_none_or(|k| k.0 != f) {
        let text = os::util::read(&f.1)?;
        *kept = Some((f, text));
    }
    usage::claude_app(&kept.as_ref()?.1, os::util::now())
}
fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))
}
fn codex(root: PathBuf, since: Option<i64>) -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    let files = usage::codex_files(&root);
    // Nothing has to be read again while none of them has grown.
    type Seen = (Option<i64>, Vec<(PathBuf, u64)>);
    static KEPT: Mutex<Option<(Seen, Option<Plan>)>> = Mutex::new(None);
    let seen = (since, files.iter().map(|(_, f)| (f.clone(), f.metadata().map_or(0, |m| m.len()))).collect());
    let mut kept = KEPT.lock().unwrap();
    if let Some((_, plan)) = kept.as_ref().filter(|k| k.0 == seen) {
        return plan.clone();
    }
    let plan = usage::newest_codex(&files, since, |f| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.take(512 << 10).read_to_end(&mut b).ok()?;
        Some(b)
    });
    *kept = Some((seen, plan.clone()));
    plan
}

static LOOK: AtomicU64 = AtomicU64::new(0);
/// The longer side of the small picture of a desktop.
const SMALL: f32 = 480.0;
/// `screens`: all with a bar, the main one first, as id, x, y, width, height. `blur`: whether the glass needs pictures too.
pub fn wallpaper(link: &Link, screens: Vec<(isize, i32, i32, i32, i32)>, blur: bool) {
    let link = link.clone();
    let turn = LOOK.fetch_add(1, SeqCst) + 1;
    thread("wallpaper", move || {
        os::wallpaper::wait();
        let (mut small, mut accent, mut blurred) = (vec![], None, vec![]);
        for (id, x, y, w, h) in screens {
            let now = os::wallpaper::current(x + w / 2, y + h / 2);
            let k = SMALL / w.max(h).max(1) as f32;
            let p = os::wallpaper::pixels(&now, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            if small.is_empty() {
                accent = smooth_core::color::accent(&p.rgba());
            }
            small.push((id, p));
            if blur {
                let mut p = os::wallpaper::pixels(&now, (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                blurred.push((id, p));
            }
        }
        // Drop the result if a newer check has started.
        if LOOK.load(SeqCst) == turn {
            link.send(Msg::Wallpaper(small, accent, blurred));
        }
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::picture() {
            link.send(os::image::load(&p, 16).map_or_else(|e| Msg::Kept(Err(e.message())), |_| Msg::ChosenIcon(id, p)));
        }
    });
}

/// Let the user choose a program that stands in for one of Windows.
pub fn choose_tool(link: &Link, t: Tool) {
    let link = link.clone();
    thread("tool", move || {
        if let Some(p) = crate::pick::program() {
            link.send(Msg::ChosenTool(t, p));
        }
    });
}

/// Write the settings into a file the user chooses.
pub fn keep_settings(link: &Link, cfg: Config) {
    let link = link.clone();
    thread("settings", move || {
        if let Some(p) = crate::pick::settings(true) {
            link.send(Msg::Kept(cfg.save(Path::new(&p)).map_err(|e| e.to_string())));
        }
    });
}
/// Read them from such a file.
pub fn load_settings(link: &Link) {
    let link = link.clone();
    thread("settings", move || {
        if let Some(p) = crate::pick::settings(false) {
            link.send(Msg::Loaded(std::fs::read_to_string(p).ok().and_then(|t| Config::given(&t)).map(Box::new)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disk_gets_everything_in_order_and_is_waited_for_only_so_long() {
        let (disk, seen) = (Disk::new(), Arc::new(Mutex::new(vec![])));
        for n in 0..5 {
            let seen = seen.clone();
            disk.give(move || {
                std::thread::sleep(Duration::from_millis(5));
                seen.lock().unwrap().push(n);
            });
        }
        disk.give(|| panic!("on purpose"));
        let last = seen.clone();
        disk.give(move || last.lock().unwrap().push(5));
        disk.finish(Duration::from_secs(5));
        assert_eq!(*seen.lock().unwrap(), [0, 1, 2, 3, 4, 5]);
        disk.give(|| std::thread::sleep(Duration::from_secs(2)));
        let since = Instant::now();
        disk.finish(Duration::from_millis(50));
        assert!(since.elapsed() < Duration::from_secs(1));
    }
    #[test]
    fn codex_finds_a_resumed_session_in_an_old_folder() {
        use std::fs::{create_dir, create_dir_all, File};
        use std::io::Write;
        use std::time::{SystemTime, UNIX_EPOCH};

        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("smooth-codex-{}-{now}", std::process::id()));
        create_dir(&root).unwrap();
        let session = |day: &str, at: u64| {
            let dir = root.join(day);
            create_dir_all(&dir).unwrap();
            let mut file = File::options().create(true).append(true).open(dir.join("rollout-test.jsonl")).unwrap();
            writeln!(file, r#"{{"timestamp":{at},"payload":{{"rate_limits":{{"primary":{{"used_percent":25}}}}}}}}"#).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(at)).unwrap();
        };
        // The twelve newest files already fill the reader's budget.
        for day in 1..=12 {
            session(&format!("2026/03/{day:02}"), 100 + day);
        }
        session("2025/01/01", 50);
        let before = codex(root.clone(), None);
        session("2025/01/01", 200);
        session("backup/01/01", 300);
        let files = usage::codex_files(&root);
        let after = codex(root.clone(), None);
        let switched = codex(root.clone(), Some(200));
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(before.unwrap().seen, 112);
        assert_eq!(files.len(), 12);
        assert_eq!(files[0].0, 200);
        assert_eq!(after.unwrap().seen, 200);
        assert!(switched.is_none());
    }

    #[test]
    fn claude_app_file_finds_msix_and_picks_newest() {
        let base = std::env::temp_dir().join(format!("smooth-claude-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let local = base.join("Local");
        let roaming = base.join("Roaming");
        let old = roaming.join("Claude");
        let msix = local.join("Packages").join("Claude_pzs8sxrjxfjjc").join("LocalCache").join("Roaming").join("Claude");
        let other = local.join("Packages").join("Other_abc").join("LocalCache").join("Roaming").join("Claude");
        for d in [&old, &msix, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(old.join("plan-usage-history.json"), "{}").unwrap();
        // Ensure a distinct newer timestamp for the MSIX file.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let expected = msix.join("plan-usage-history.json");
        std::fs::write(&expected, "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(other.join("plan-usage-history.json"), "{}").unwrap();

        let found = claude_app_file_in(Some(&local), Some(&roaming)).map(|(_, p)| p);
        assert_eq!(found, Some(expected));

        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn looks_at_orca_again_when_it_wrote_something() {
        let f = std::env::temp_dir().join(format!("smooth-orca-{}.json", std::process::id()));
        let used = |used: i64, secs: u64| {
            std::fs::write(&f, format!(r#"{{"series":{{"local|codex|default|weekly":{{"points":[[100,{used},500]]}}}}}}"#)).unwrap();
            orca((std::time::UNIX_EPOCH + Duration::from_secs(secs), f.clone()))[0].windows[0].used
        };
        assert_eq!((used(15, 1), used(20, 1), used(20, 2)), (15.0, 15.0, 20.0));
        let _ = std::fs::remove_file(f);
    }
    #[test]
    fn a_slow_server_holds_up_nobody_else() {
        let pages = Mutex::new(vec![]);
        kept(&pages, "slow", 290, || {
            // While this one is still on its way.
            assert_eq!(kept(&pages, "quick", 290, || Some("b".into())), "b");
            assert_eq!(kept(&pages, "slow", 0, || unreachable!("asked for twice")), "");
            Some("a".into())
        });
        for (url, text) in [("slow", "a"), ("quick", "b")] {
            assert_eq!(kept(&pages, url, 290, || unreachable!("asked for again too soon")), text);
        }
        assert_eq!(kept(&pages, "quick", 0, || Some("new".into())), "new", "somebody wants it now");
        // Once it is old it is fetched again, and until then the last answer counts.
        pages.lock().unwrap()[0].at = Instant::now().checked_sub(std::time::Duration::from_secs(300));
        let text = kept(&pages, "slow", 290, || {
            assert_eq!(kept(&pages, "slow", 290, || unreachable!("asked for twice")), "a");
            Some("c".into())
        });
        assert_eq!(text, "c");
    }
}
