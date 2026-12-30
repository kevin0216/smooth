//! Everything the interface can show, and everything it can ask for.
use crate::ui::{aloud, Badge};
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::bubble::About;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, Config, Island};
use smooth_core::date::{minutes, Date};
use smooth_core::dictionary::Meaning;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::hotspot::{Access, Band, Hotspot};
use smooth_core::ics::Event;
use smooth_core::place::Here;
use smooth_core::release::{Release, Version};
use smooth_core::run::{Entry, Origin};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::turns::{line_up, Turn};
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// the box that runs what is typed
    Run,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    /// input methods, while Win+Space goes through them
    Methods,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
    Battery,
    Thunderbolt,
    Input,
    Mobile,
    Cellular,
    Hotspot,
}

/// list that takes the place of the shortcuts in quick settings
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
    Outputs,
    Mixer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    System,
    Power,
    /// The languages to choose from.
    Language,
    /// the same for the order of Chinese characters
    Order,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    About,
}
impl Page {
    pub const ALL: [Page; 11] = [Page::General, Page::Look, Page::Bar, Page::Home, Page::Search, Page::Alerts, Page::Keys, Page::Ai, Page::Feeds, Page::Privacy, Page::About];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    WifiUser,
    WifiPassword,
    HotspotName,
    HotspotPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
    /// the line of the Run box
    Run,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    IconSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// Which programs of Claude tell its limits. Claude Code has to be connected; the app is read as well then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Claude {
    Off,
    App,
    Code,
}

/// How things are with the account of Google.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Google {
    /// there is no key for it
    #[default]
    None,
    /// there is one, but nobody has signed in
    Key,
    /// the browser is open for that
    Asking,
    /// signed in, and as whom
    In(String),
    /// signed in, but the calendar is not switched on for this key
    Off,
    /// Google does not take the sign-in any more
    Ended,
}
/// What can be done about that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// the file with the key
    Choose,
    In,
    Stop,
    Out,
    /// the key goes as well
    Forget,
    /// the calendar, on the page of Google
    SwitchOn,
}

/// Where events come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Windows,
    Google,
    /// the addresses in the settings
    Addresses,
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    ShowDesktop,
    CloseWindow(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    /// follow what an island tells, or send it away
    Notice(Island),
    NoticeDismiss(Island),
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    /// search for this instead
    Search(String),
    Result(usize),
    Session(Session),
    Wifi(bool),
    RefreshWifi,
    RefreshLimits,
    Bluetooth(bool),
    Mobile(bool),
    Airplane(bool),
    Hotspot(bool),
    /// where the hotspot sends
    Band(Band),
    Connect(String, bool),
    Disconnect,
    /// type with this input method
    Input(smooth_core::ime::Id),
    /// write signs of the language (true) or letters
    Native(bool),
    Output(String),
    Drawer(Drawer),
    /// open something in the list of all apps, or close it again
    Unfold(Unfolded),
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    RunDialog,
    Terminal(bool),
    Url(String),
    /// start a program, with these arguments, as administrator or not
    Run(String, String, bool),
    /// what the Run box offers in this place
    Line(usize),
    Reveal(String),
    Copy(String),
    Town(Town),
    /// look where this computer is (Windows may ask about it)
    Locate,
    Set(Change),
    Autostart(bool),
    Claude(Claude),
    Google(Sign),
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
    /// what a word means, which may be more than fits into a row
    pub meaning: Option<Meaning>,
}
impl Hit {
    /// what it is
    pub fn about(&self) -> &str {
        if self.kind.is_empty() {
            &self.sub
        } else {
            self.kind
        }
    }
    /// for those who listen
    pub fn label(&self) -> String {
        aloud(&self.title, self.about())
    }
}

/// A word that was looked up in the dictionary
#[derive(Default)]
pub struct Lookup {
    pub word: String,
    pub reply: Reply,
}
#[derive(Clone, Debug, Default)]
pub enum Reply {
    #[default]
    Waiting,
    /// nothing when there is no such word
    Is(Vec<Meaning>),
    Failed,
}
/// something the line of the Run box may be going to say
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub icon: IconRef,
    pub origin: Origin,
}
/// The Run box
#[derive(Default)]
pub struct RunBox {
    /// what was run before, the last one first
    pub before: Vec<String>,
    /// What was typed. With something chosen from the list, the line itself says that
    pub typed: String,
    pub rows: Vec<Line>,
    /// the row that was chosen
    pub chosen: Option<usize>,
    /// the row that Enter takes as long as none is chosen, unless it takes what was typed
    pub likely: Option<usize>,
    /// what went wrong
    pub trouble: Option<String>,
    /// Windows is busy running this
    pub asked: Option<String>,
    /// the folder that was typed, and what is in it
    pub folder: (String, Vec<Entry>),
}
impl RunBox {
    pub fn on(&self) -> Option<usize> {
        self.chosen.or(self.likely)
    }
}
/// Files that were looked for on all drives
#[derive(Default)]
pub struct Walk {
    pub words: String,
    pub files: Vec<os::files::Hit>,
    pub done: bool,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Panel(What),
    Link(String),
}

/// what a notice is about
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Charger,
    Commit,
    Push,
    Pull,
    News,
}
/// something an island tells for a few seconds, next to what it always shows
#[derive(Clone, Debug)]
pub struct Notice {
    pub island: Island,
    pub about: Subject,
    pub title: String,
    pub text: String,
    pub to: To,
    /// counts up, so that none is taken for another
    pub id: u32,
    pub turn: Turn,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// what is open in the list of all apps
#[derive(Clone, Debug, PartialEq)]
pub enum Unfolded {
    Folder(String),
    /// the headings by themselves, to choose one
    Headings,
    /// the list from the one that was chosen
    Heading(String),
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    /// said instead of a bubble of Windows
    Bubble(About),
    Toast,
    Shot,
    Code,
    Timer,
    Media,
    /// When it starts, and its title.
    Next(i64, String),
    Idle,
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,
    /// where their picture is, if they have one
    pub user_picture: Option<String>,

    pub apps: Vec<os::apps::App>,
    /// what can be started by its name, such as `notepad.exe`, and where it is
    pub programs: HashMap<String, String>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    /// What programs put on their taskbar buttons, by window.
    pub badges: HashMap<isize, Badge>,
    /// The numbers of Store apps, by app.
    pub numbers: os::badges::Numbers,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub drawer: Option<Drawer>,
    /// the app the pointer rests on in the list of those without a place on the bar
    pub more: Option<String>,
    /// all apps under their headings, as Start lists them
    pub groups: Vec<smooth_core::groups::Group>,
    pub unfolded: Option<Unfolded>,
    pub net: os::net::Net,
    pub input: smooth_core::ime::Input,
    /// method marked in the list of Win+Space
    pub method: Option<smooth_core::ime::Id>,
    pub battery: Option<os::power::Battery>,
    /// what batteries and chargers tell, once somebody has looked
    pub charge: smooth_core::charge::Charge,
    pub drip: smooth_core::charge::Drip,
    /// page that led to the one about the battery
    pub back: Quick,
    pub thunderbolt: smooth_core::thunderbolt::Thunderbolt,
    /// what the modem has said, once somebody has looked
    pub cellular: smooth_core::cellular::Cellular,
    /// the same for the mobile hotspot
    pub hotspot: Hotspot,
    pub screens: Vec<os::power::Screen>,
    /// brightness of the panel, 0–1, once Windows has told it
    pub light: Option<f32>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// what islands tell; the first one for each of them is to be seen
    pub notices: Vec<Notice>,
    noticed: u32,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub bubble: Option<(About, Instant)>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub here: Here,
    /// when Windows has told that last, in local time
    pub here_at: Option<i64>,
    /// town it is in, once somebody has told its name
    pub here_name: Option<String>,
    pub towns: Vec<Town>,
    /// what all of them have, in order
    pub events: Vec<Event>,
    /// what each of them has, see `Source`
    pub from: [Vec<Event>; 3],
    /// whether Windows lets anybody read its calendar, once that is known
    pub calendar_open: Option<bool>,
    pub google: Google,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    /// somebody has asked for the newest limits and waits for them
    pub refreshing: bool,
    pub github: Vec<(Date, u8, u32)>,
    /// who has signed in to GitHub on this computer
    pub github_account: Option<String>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    /// beside the power button of Windows' own Start
    pub folders: Vec<smooth_core::folders::Folder>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    pub lookup: Lookup,
    pub walk: Walk,
    pub run: RunBox,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    /// window there whose button for closing it is pointed at
    pub hot: Option<isize>,
    pub monitor: isize,
    /// middle of what the open panel belongs to
    pub panel_at: f32,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            user_picture: None,
            apps: vec![],
            programs: Default::default(),
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            badges: Default::default(),
            numbers: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            drawer: None,
            more: None,
            groups: vec![],
            unfolded: None,
            net: Default::default(),
            input: Default::default(),
            method: None,
            battery: None,
            charge: Default::default(),
            drip: Default::default(),
            back: Quick::Main,
            thunderbolt: Default::default(),
            cellular: Default::default(),
            hotspot: Default::default(),
            screens: vec![],
            light: None,
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            notices: vec![],
            noticed: 0,
            code: None,
            shot: None,
            bubble: None,
            tray: vec![],
            weather: None,
            here: Here::Asked,
            here_at: None,
            here_name: None,
            towns: vec![],
            events: vec![],
            from: Default::default(),
            calendar_open: None,
            google: Google::None,
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            refreshing: false,
            github: vec![],
            github_account: None,
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            folders: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            lookup: Default::default(),
            walk: Default::default(),
            run: Default::default(),
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            hot: None,
            monitor: 0,
            panel_at: 0.0,
            main: 0,
            claude_ready: false,
            autostart: false,
        }
    }
    /// sort the apps again, after something has changed that decides about it
    pub fn arrange(&mut self) {
        self.groups = os::names::arrange(&mut self.apps, self.cfg.search.order, self.cfg.search.app_folders);
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    /// take over how the hotspot is (false: nothing new)
    pub fn hotspot_is(&mut self, mut h: Hotspot) -> bool {
        if h.busy {
            // It is on its way to where it was sent
            h.on = self.hotspot.on;
        }
        // What somebody is typing stays
        let typing = self.hotspot_typed() != self.hotspot.access;
        let (new, other) = (self.hotspot != h, self.hotspot.access != h.access);
        self.hotspot = h;
        if other && !typing {
            self.fill_hotspot();
        }
        new
    }
    /// into the fields with what is saved
    pub fn fill_hotspot(&mut self) {
        let a = &self.hotspot.access;
        self.drafts.insert(Field::HotspotName, TextBox::new(&a.name));
        self.drafts.insert(Field::HotspotPassword, TextBox::new(&a.password));
    }
    /// name and password of the hotspot as they are in the fields
    pub fn hotspot_typed(&self) -> Access {
        let (name, password) = (self.draft(Field::HotspotName).into(), self.draft(Field::HotspotPassword).into());
        Access { name, password, band: self.hotspot.access.band }
    }
    /// does everybody sign in to this network with a name of their own?
    pub fn wants_login(&self, ssid: &str) -> bool {
        self.net.networks.iter().any(|w| w.ssid == ssid && w.wants == os::net::Wants::Login)
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        if !self.own_only(monitor) {
            return self.tasks.clone();
        }
        smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if let Some((what, _)) = self.bubble.filter(|b| b.1 > now) {
            Pill::Bubble(what)
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some((start, title)) = self.next_event() {
            Pill::Next(start, title.into())
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// The badge of an app is that of its first window that has one, or else its number.
    pub fn badge(&self, t: &Task) -> Option<Badge> {
        if !self.cfg.bar.badges {
            return None;
        }
        let number = |id: &str| self.numbers.get(&id.to_lowercase());
        let of_window = || self.wins.iter().filter(|w| t.windows.contains(&w.hwnd)).find_map(|w| number(&w.aumid));
        let picture = t.windows.iter().find_map(|w| self.badges.get(w)).cloned();
        picture.or_else(|| number(&t.id).or_else(of_window).cloned().map(Badge::Number))
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// latitude and longitude of the place whose weather is shown
    pub fn weather_at(&self) -> Option<(f64, f64)> {
        let w = &self.cfg.weather;
        match (w.here, self.here, &w.town) {
            (true, Here::At(s), _) => Some(s.about()),
            (false, _, Some(t)) => Some((t.lat, t.lon)),
            _ => None,
        }
    }
    /// What one of them has now. Something that is in two calendars is shown once
    pub fn events_from(&mut self, s: Source, v: Vec<Event>) {
        self.from[s as usize] = v;
        let mut all = self.from.concat();
        all.sort_by(|a, b| (a.start, a.end, &a.title).cmp(&(b.start, b.end, &b.title)));
        all.dedup_by(|b, a| {
            let same = (a.start, a.end, a.all_day, &a.title) == (b.start, b.end, b.all_day, &b.title);
            if same && a.place.is_empty() {
                a.place = std::mem::take(&mut b.place);
            }
            same
        });
        self.events = all;
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, named(&e.title)));
        // Without a time they are kept at midnight.
        let own = self.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, named(&e.title).to_string(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    /// what an island is telling
    pub fn notice(&self, i: Island) -> Option<&Notice> {
        self.notices.iter().find(|n| n.island == i)
    }
    /// Let an island tell something for so long. What it had to say about the same thing is out of date then
    pub fn tell(&mut self, island: Island, about: Subject, title: &str, text: &str, to: To, time: Duration) {
        self.notices.retain(|n| (n.island, n.text.as_str()) != (island, text));
        self.noticed += 1;
        let turn = Turn::new(time, Instant::now());
        self.notices.push(Notice { island, about, title: title.into(), text: text.into(), to, id: self.noticed, turn });
        self.line_up(island);
    }
    /// take away what an island is telling
    pub fn hush(&mut self, i: Island) -> Option<Notice> {
        let n = self.notices.iter().position(|n| n.island == i)?;
        let was = self.notices.remove(n);
        self.line_up(i);
        Some(was)
    }
    fn line_up(&mut self, i: Island) {
        line_up(self.notices.iter_mut().filter(|n| n.island == i).map(|n| &mut n.turn), Instant::now());
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

/// Of some events in calendars of others one only knows when they are
fn named(title: &str) -> &str {
    if title.is_empty() {
        smooth_core::i18n::tr("Busy")
    } else {
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::place::Spot;

    #[test]
    fn islands_tell_one_thing_after_the_other() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let (a, b) = (Island::Status, Island::Github);
        for (i, title) in [(a, "one"), (b, "other"), (a, "two")] {
            st.tell(i, Subject::Charger, title, title, To::Sender, Duration::from_secs(9));
        }
        let title = |st: &State, i| st.notice(i).map(|n| n.title.clone()).unwrap_or_default();
        assert_eq!((title(&st, a), title(&st, b)), ("one".into(), "other".into()));
        assert!(st.notices[0].turn.until <= st.notices[2].turn.until);
        assert_eq!(st.hush(a).map(|n| n.title), Some("one".into()));
        assert_eq!((title(&st, a), title(&st, b)), ("two".into(), "other".into()));
        st.hush(a);
        assert!(st.notice(a).is_none() && st.hush(a).is_none());
        // Of the same thing only the last word counts
        st.tell(b, Subject::Commit, "Staged 1 commit!", "engine/main", To::Sender, Duration::from_secs(9));
        for title in ["Staged 2 commits!", "Pushed"] {
            st.tell(b, Subject::Push, title, "engine/main", To::Sender, Duration::from_secs(9));
        }
        assert_eq!(st.notices.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["other", "Pushed"]);
    }

    #[test]
    fn what_is_typed_for_the_hotspot_stays() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let seen = |password: &str, on| Hotspot { on, access: Access { name: "Boat".into(), password: password.into(), band: Band::Auto }, ..Default::default() };
        assert!(st.hotspot_is(seen("first one", false)));
        assert_eq!((st.draft(Field::HotspotName), st.draft(Field::HotspotPassword)), ("Boat", "first one"));
        assert!(!st.hotspot_is(seen("first one", false)), "nothing new");

        // Somebody has changed it in Windows
        st.hotspot_is(seen("second one", false));
        assert_eq!(st.draft(Field::HotspotPassword), "second one");
        st.drafts.insert(Field::HotspotPassword, TextBox::new("half a pass"));
        st.hotspot_is(seen("third one", true));
        assert_eq!(st.draft(Field::HotspotPassword), "half a pass", "while it is being typed here");
        st.fill_hotspot();
        assert_eq!(st.draft(Field::HotspotPassword), "third one");
    }
    #[test]
    fn the_weather_is_that_of_the_town_or_of_where_it_is() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.here = Here::At(Spot::new(47.497913, 19.040236, 50.0).unwrap());
        assert_eq!(st.weather_at(), None, "nobody has asked for it");
        st.cfg.weather.town = Some(Town { name: "Kraków".into(), region: "PL".into(), lat: 50.061, lon: 19.937 });
        assert_eq!(st.weather_at(), Some((50.061, 19.937)));
        st.cfg.weather.here = true;
        assert_eq!(st.weather_at(), Some((47.5, 19.04)));
        st.here = Here::Refused;
        assert_eq!(st.weather_at(), None, "and not that of a town where nobody is");
    }
    #[test]
    fn a_hotspot_on_its_way_is_where_it_was_sent() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        for sent in [true, false] {
            st.hotspot.on = sent;
            st.hotspot_is(Hotspot { busy: true, on: !sent, ..Default::default() });
            assert_eq!(st.hotspot.on, sent);
            st.hotspot_is(Hotspot { on: !sent, ..Default::default() });
            assert_eq!(st.hotspot.on, !sent, "it has not arrived there");
        }
    }

    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn an_app_wears_the_badge_of_one_of_its_windows() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let task = |windows: &[isize]| Task { id: "a".into(), windows: windows.to_vec(), pinned: true };
        let b = Badge::Picture(Bitmap::new(1, 1, vec![255; 4]));
        st.badges.insert(11, b.clone());
        assert!(st.badge(&task(&[10, 11])).is_some_and(|x| x == b));
        assert!(st.badge(&task(&[10])).is_none() && st.badge(&task(&[])).is_none());
        // A Store app has a number instead, with or without a window.
        st.numbers.insert("shop.chat_x!app".into(), "3".into());
        let shop = Task { id: "Shop.Chat_x!App".into(), windows: vec![], pinned: true };
        assert!(st.badge(&shop) == Some(Badge::Number("3".into())));
        assert!(st.badge(&task(&[10])).is_none());
        st.cfg.bar.badges = false;
        assert!(st.badge(&shop).is_none() && st.badge(&task(&[11])).is_none(), "switched off");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn what_is_in_two_calendars_is_shown_once() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        let ev = |title: &str, place: &str, m: i64| Event { title: title.into(), place: place.into(), start: d.at(m), end: d.at(m + 30), all_day: false };
        st.events_from(Source::Addresses, vec![ev("Call", "", 600), ev("Call", "", 660)]);
        st.events_from(Source::Google, vec![ev("", "", 540), ev("Call", "Room 2", 600)]);
        let shown = |st: &State| st.agenda(d).iter().map(|e| format!("{} {} {}", minutes(e.0), e.2, e.3)).collect::<Vec<_>>();
        assert_eq!(shown(&st), ["540 Busy ", "600 Call Room 2", "660 Call "]);
        st.events_from(Source::Google, vec![]);
        assert_eq!(shown(&st), ["600 Call ", "660 Call "], "the others keep theirs");
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false }];
        assert_eq!(st.pill(), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
    }
}
