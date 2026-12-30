//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use crate::state::{Google, Reply, Source};
use smooth_core::agents::Agent;
use smooth_core::color::Color;
use smooth_core::date::{self, Date};
use smooth_core::dictionary;
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::place::{self, Here, Spot};
use smooth_core::removal::Remove;
use smooth_core::run::{Command, Entry};
use smooth_core::stash::{is_shot, Picture, StashKind};
use smooth_core::usage::{self, Plan};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, safely, thread, to_local, wait, worker, Job};
use smooth_platform::Post;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Everything that arrives from other threads.
pub enum Msg {
    /// a key, and when it was pressed
    Key(os::keys::Key, Instant),
    /// the full name of the user
    User(String),
    Track(Option<os::media::Track>),
    Players(Vec<os::media::Player>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    Input(smooth_core::ime::Input),
    Screens(Vec<os::power::Screen>),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    Charge(smooth_core::charge::Charge),
    Thunderbolt(smooth_core::thunderbolt::Thunderbolt),
    Cellular(smooth_core::cellular::Cellular),
    Hotspot(smooth_core::hotspot::Hotspot),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Numbers(os::badges::Numbers),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Copied(Copied),
    /// something from the stash is on the clipboard, or not, and where it is to be pasted
    Placed(StashKind, Option<crate::clips::Pasting>, Placed),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// The button is up, but whoever is below takes some time.
    Dropped,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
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
    Files(String, Vec<os::files::Hit>),
    /// some more files for these words, and whether this was all
    Walked(String, Vec<os::files::Hit>, bool),
    /// what the dictionary says about a word
    Meanings(String, Reply),
    /// the weather at a place, if it could be had
    Weather((f64, f64), Option<Weather>),
    Here(Here),
    /// what the town is called that this is in
    Place(Spot, Option<String>),
    Towns(Vec<Town>),
    /// what one of the calendars has; nothing at all if Windows does not show its own
    Events(Source, Option<Vec<Event>>),
    /// how things are with the account of Google
    Google(Google),
    GoogleKey(smooth_core::google::Key),
    /// something to tell the user: what it is about, and more
    Say(String, String),
    Github(Vec<(Date, u8, u32)>),
    Limits(Vec<Plan>, Found),
    /// everything has been looked at that was asked for
    Refreshed,
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// these could not be written
    Unsaved(crate::app::Unsaved),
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
    Write(String, Sender<bool>),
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
            let mut sequence = 0;
            for ask in rx {
                match ask {
                    Ask::Look => {
                        // Whatever other programs put there
                        if let Some(c) = safely(|| look(&own, &mut sequence)).flatten() {
                            own.send(Msg::Copied(c));
                        }
                    }
                    Ask::Read(tx) => {
                        let _ = os::clipboard::read_text(own.host).map(|t| tx.send(t));
                    }
                    Ask::Write(t, tx) => {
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
        let (tx, rx) = channel();
        self.hands_off || self.tx.send(Ask::Write(t.into(), tx)).is_ok() && wait(&rx, Self::SOON) == Some(true)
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
fn look(link: &Link, sequence: &mut u32) -> Option<Copied> {
    // What we copied ourselves is already where it belongs.
    if os::clipboard::owner() == link.host {
        return None;
    }
    // Asked first: the program may be gone once its picture has been read.
    let from = os::clipboard::owner_program().unwrap_or_default();
    let plain = |kind| Some(Copied { kind, picture: None, small: None });
    match os::clipboard::read_changed(0, sequence)? {
        os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
        os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
        os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
        os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), &from),
    }
}
/// Put it on the clipboard, if it is still there.
fn place(host: isize, kind: &StashKind) -> Placed {
    let clip = match kind {
        StashKind::Text(t) | StashKind::Code { code: t, .. } => os::clipboard::Clip::Text(t.clone()),
        StashKind::Files(f) => {
            // Whoever gets a file from another computer finds out by itself whether it is there
            let there = |f: &&String| !os::run::near(f) || std::path::Path::new(f).exists();
            let f: Vec<String> = f.iter().filter(there).cloned().collect();
            if f.is_empty() {
                return Placed::Gone;
            }
            os::clipboard::Clip::Files(f)
        }
        StashKind::Image(p) => match std::fs::read(p) {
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
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => smooth_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

#[derive(Clone, Copy)]
pub struct StatsAsk {
    pub disks: bool,
    pub disk_activity: bool,
    pub top: Option<bool>,
}

/// Measures the computer when asked: `Some(true)` also lists what takes the most memory, `Some(false)` processor.
pub fn stats(link: &Link) -> Sender<StatsAsk> {
    let (tx, rx) = channel::<StatsAsk>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut ask) = rx.recv() {
            while let Ok(next) = rx.try_recv() {
                ask = next;
            }
            let now = s.sample(ask.disks, ask.disk_activity);
            let list = match ask.top {
                Some(m) => Some(s.top(6, m)),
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
pub fn startup(link: &Link, trial: bool) -> Sender<Option<bool>> {
    let (tx, rx) = channel::<Option<bool>>();
    let link = link.clone();
    thread("startup", move || {
        if !trial {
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
        for g in os::apps::steam() {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(a) = v.iter_mut().find(|a| smooth_core::tasks::same_steam_game(&a.id, &a.name, &g.id, &g.name)) {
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
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
/// `found` tells whether something else has this name already
pub fn files(link: &Link, query: String, found: bool) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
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
pub fn weather(link: &Link, at: (f64, f64)) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        at.0, at.1
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(at, os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
pub fn locate(link: &Link, ask: bool) {
    let link = link.clone();
    thread("location", move || link.send(Msg::Here(safely(|| os::location::look(ask)).unwrap_or(Here::Unknown))));
}
/// up to `count` towns with this name, or one like it, in the language of the user
fn called(name: &str, count: u32) -> Vec<Town> {
    // It knows `zh`, but not `zh-tw`.
    let lang = smooth_core::i18n::language_code().split('-').next().unwrap_or("en");
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count={count}&language={lang}&name={}", smooth_core::search::encode(name));
    os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default()
}
pub fn towns(link: &Link, name: &str) {
    let (link, name) = (link.clone(), name.to_string());
    thread("towns", move || link.send(Msg::Towns(called(&name, 6))));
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
    let link = link.clone();
    thread("calendars", move || {
        let (from, to) = days();
        if windows {
            link.send(Msg::Events(Source::Windows, os::calendar::events(from, to).ok()));
        }
        if google {
            crate::google::look(&link, (from, to));
        }
        if urls.is_empty() {
            return;
        }
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = smooth_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, from, to, &to_local));
        }
        link.send(Msg::Events(Source::Addresses, Some(all)));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// A change to local sign-in state can mean a different account.
    pub codex_since: Option<i64>,
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// The Claude app writes its limits down here.
    pub claude: bool,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v)
}
pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| smooth_core::agents::agents(&r))));
    });
}
/// Reads the limits the tools left on this computer, and whatever else the settings name. `asked`: somebody waits for them
pub fn limits(link: &Link, cfg: &smooth_core::config::Ai, asked: bool) {
    let (link, cfg, since) = (link.clone(), cfg.clone(), Instant::now());
    thread("limits", move || {
        let f = claude_file();
        let app = claude_app_file();
        let claude = app.is_some();
        let mut all = vec![];
        if cfg.claude {
            all.extend(std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?)));
            all.extend(app.and_then(claude_app));
        }
        let home = cfg.codex.then(codex_home).flatten();
        let codex_since = home.as_ref().and_then(|p| age(&p.join("auth.json")));
        if let Some(home) = &home {
            all.extend(codex(home.join("sessions"), codex_since));
        }
        let files = t3_files();
        let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect();
        // It reads all accounts together, so one that stayed behind was removed there.
        let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
        t3.retain(|p| p.seen > newest - 86400);
        let mut found = Found { codex_since, t3: files.map(|_| t3.len()), claude, own: vec![] };
        if cfg.t3 {
            all.extend(t3);
        }
        for s in &cfg.sources {
            let own = match s.starts_with("https://") {
                true => usage::own(&fetched(s, asked), s, os::util::now()),
                false => std::fs::read_to_string(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            };
            found.own.push(own.len());
            all.extend(own);
        }
        all = usage::merge(all);
        // Claude and Codex first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.sort_by_key(|p| match p.id.as_str() {
            "claude" => 0,
            "codex" => 1,
            _ => 2 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        // A slow custom source may have kept this worker alive across an account switch.
        if home.as_ref().and_then(|p| age(&p.join("auth.json"))) == codex_since {
            link.send(Msg::Limits(all, found));
        }
        if asked {
            // Files take no time at all, and a word on a button wants to be read
            std::thread::sleep(Duration::from_millis(500).saturating_sub(since.elapsed()));
            link.send(Msg::Refreshed);
        }
    });
}
/// A page, asked for at most every five minutes, or `now`, but not with every click.
fn fetched(url: &str, now: bool) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < if now { 5 } else { 290 }) {
        return k.2.clone();
    }
    let text = os::web::get(url).unwrap_or_default();
    kept.retain(|k| k.0 != url);
    kept.push((url.into(), Instant::now(), text.clone()));
    text
}
type Dated = (std::time::SystemTime, PathBuf);
/// In the folder of the Claude app: there is one for each edition of it.
fn claude_app_file() -> Option<Dated> {
    const NAME: &str = "plan-usage-history.json";
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let editions = std::fs::read_dir(dir("LOCALAPPDATA")?.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path());
    let files = editions.chain(dir("APPDATA").map(|d| d.join("Claude"))).map(|d| d.join(NAME));
    files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)
}
fn claude_app(f: Dated) -> Option<Plan> {
    // It is written a few times an hour and looked at more often.
    static KEPT: Mutex<Option<(Dated, String)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap();
    if kept.as_ref().is_none_or(|k| k.0 != f) {
        let text = std::fs::read_to_string(&f.1).ok()?;
        *kept = Some((f, text));
    }
    usage::claude_app(&kept.as_ref()?.1, os::util::now())
}
fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))
}
fn codex(root: PathBuf, since: Option<i64>) -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(5);
    usage::newest_codex(&files, since, |f| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        Some(b)
    })
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<(isize, i32, i32, i32, i32)>) {
    let link = link.clone();
    thread("wallpaper", move || {
        os::wallpaper::wait();
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let accent = smooth_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|(id, x, y, w, h)| {
                let mut p = os::wallpaper::pixels(&os::wallpaper::current(x + w / 2, y + h / 2), (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, blurred));
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file(tr("Picture"), windows::core::w!("*.png;*.ico;*.jpg;*.jpeg;*.webp;*.bmp")) {
            link.send(Msg::ChosenIcon(id, p));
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
}
