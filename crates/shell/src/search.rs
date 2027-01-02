//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::date::Date;
use smooth_core::dictionary::{self, Meaning};
use smooth_core::i18n::{capital, exact, pair, plural, tr};
use smooth_core::removal::Remove;
use smooth_core::tools::{self, is_word, Names, Tool};
use smooth_core::{calc, quickadd, run, search};
use smooth_platform as os;
use smooth_platform::apps::App;

/// Pages of Windows settings and tools people look for: the name, what they might type instead, separated by commas, and
/// what to open. Without a colon in it that is a file in the folder of the system.
const PAGES: &[(&str, &str, &str, char)] = &[
    ("Display", "screen resolution, scaling, refresh rate", "ms-settings:display", g::SCREEN),
    ("Sound", "speakers, microphone, headphones", "ms-settings:sound", g::SPEAKER),
    ("Volume mixer", "", "ms-settings:apps-volume", g::SPEAKER),
    ("Bluetooth and devices", "", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "Ethernet, proxy, IP address", "ms-settings:network", g::NETWORK),
    ("VPN", "", "ms-settings:network-vpn", g::SHIELD),
    ("Mobile hotspot", "", "ms-settings:network-mobilehotspot", g::HOTSPOT),
    ("Wallpaper", "desktop background", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "dark mode, light mode, accent color", "ms-settings:personalization-colors", g::BRUSH),
    ("Lock screen", "", "ms-settings:lockscreen", g::LOCK),
    ("Fonts", "", "ms-settings:fonts", g::TEXT),
    ("Installed apps", "uninstall a program, add or remove programs", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "default browser, file types", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "", "ms-settings:startupapps", g::APPS),
    ("Optional features", "", "ms-settings:optionalfeatures", g::ADD),
    ("Windows Update", "check for updates", "ms-settings:windowsupdate", g::RESTART),
    ("Recovery", "reset this PC, advanced startup", "ms-settings:recovery", g::RESTART),
    ("Power and sleep", "battery, screen timeout", "ms-settings:powersleep", g::POWER),
    ("Storage", "free up space, temporary files", "ms-settings:storagesense", g::DISK),
    ("Mouse", "", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Touchpad", "", "ms-settings:devices-touchpad", g::SETTINGS),
    ("Keyboard", "on-screen keyboard, sticky keys", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "add a language, keyboard layout", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "time zone", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "", "ms-settings:printers", g::FILE),
    ("Accounts", "", "ms-settings:yourinfo", g::PERSON),
    ("Sign-in options", "password, PIN, fingerprint", "ms-settings:signinoptions", g::KEY),
    ("Privacy and security", "camera, location, permissions", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "antivirus, firewall, virus scan", "windowsdefender:", g::SHIELD),
    ("Device encryption", "BitLocker", "ms-settings:deviceencryption", g::LOCK),
    ("Notifications", "do not disturb", "ms-settings:notifications", g::BELL),
    ("Accessibility", "text size, magnifier, animation effects, contrast", "ms-settings:easeofaccess", g::ACCESS),
    ("Night light", "", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "", "ms-settings:taskbar", g::APPS),
    ("About this PC", "computer name, Windows version, system information", "ms-settings:about", g::INFO),
    ("Device Manager", "drivers", "devmgmt.msc", g::CPU),
    ("Computer Management", "", "compmgmt.msc", g::SCREEN),
    ("Disk Management", "partitions, drive letters", "diskmgmt.msc", g::DISK),
    ("Services", "", "services.msc", g::SETTINGS),
    ("Windows features", "turn Windows features on or off", "OptionalFeatures.exe", g::ADD),
    ("Event Viewer", "", "eventvwr.msc", g::TODO),
    ("Task Scheduler", "", "taskschd.msc", g::TIMER),
    ("Advanced system settings", "environment variables, virtual memory", "SystemPropertiesAdvanced.exe", g::SETTINGS),
    ("Create a restore point", "System Restore", "SystemPropertiesProtection.exe", g::RESTART),
    ("Control Panel", "", "control.exe", g::SETTINGS),
    ("Network connections", "", "shell:::{7007ACC7-3202-11D1-AAD2-00805FC1270E}", g::NETWORK),
    ("Power options", "power plan", "shell:::{025A5937-A6BE-4686-A844-36FE4BEC8B6D}", g::BOLT),
    ("Credential Manager", "saved passwords", "shell:::{1206F5F1-0569-412C-8FEC-3204630DFB70}", g::KEY),
];

/// One of them by its name, if this Windows has it.
pub fn tool(name: &str) -> Option<(char, &'static str, Act)> {
    let (name, _, to, glyph) = PAGES.iter().find(|p| p.0 == name)?;
    let to = if to.contains(':') { to.to_string() } else { Some(os::util::system(to)).filter(|p| std::path::Path::new(p).exists())? };
    Some((*glyph, tr(name), Act::Url(to)))
}

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score, meaning: None }
}

fn app_hit(st: &State, app: &App, score: i32) -> Hit {
    let id = app.id.as_str();
    let game = id.starts_with("steam:");
    let mut h = hit(&app.name, "", IconRef::App(id.into()), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = app_actions(st, id, Some(app)).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    app_place(id, st.app(st.profile(id).map_or(id, |p| &p.app)))
}
fn app_place(id: &str, a: Option<&App>) -> Option<(char, &'static str, Act)> {
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    app_actions(st, id, st.app(id))
}
fn app_actions(st: &State, id: &str, app: Option<&App>) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(app_place(id, app));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let pinned = st.pins().iter().any(|p| p == id);
    let start = st.cfg.bar.start_pins.as_ref().map_or(pinned, |pins| pins.contains(id));
    // One that is hidden from the bar is not there, pinned or not.
    let bar = pinned && !st.cfg.bar.hidden_apps.iter().any(|h| h == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match app.map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(query: &str, f: &smooth_platform::files::Hit) -> Hit {
    // With a typing error in a short word it is as likely that the web is meant
    let score = match search::typos(query, &f.name) {
        None | Some(0) => 60,
        Some(n) => (if query.chars().count() as i32 >= 6 * n { 50 } else { 38 }) - n,
    };
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), score);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h
}

/// Files arrive when everything else is there already, unless their path was typed
pub fn late(h: &Hit) -> bool {
    matches!(h.icon, IconRef::File(_)) && h.score <= 60
}

/// the program that a command starts, if there is one
pub fn program(st: &State, c: &run::Command) -> Option<String> {
    match run::path(&c.program) {
        Some(p) if c.named() => os::run::at(&p).map(|f| f.path),
        Some(_) => None,
        None => c.files().iter().find_map(|name| st.programs.get(name)).cloned(),
    }
}
/// A program and what it is given, as in the Run box of Windows. `known`: there is something else that is called so
fn command(st: &State, q: &str, known: bool) -> Option<Hit> {
    let c = run::command(q)?;
    let program = program(st, &c)?;
    let near = os::run::near(&program);
    let score = match c.plausible() {
        true if c.named() || !c.args.is_empty() => 1100,
        true if known => return None,
        true if near && !os::run::console(&program) => 900,
        false if !c.named() => return None,
        // The web is more likely: many programs for a console are called by ordinary words, and others are talked about
        _ => 39,
    };
    let title = format!("{} {}", c.program.rsplit(['\\', '/']).next().unwrap_or_default(), c.args);
    let icon = if near { IconRef::App(program.clone()) } else { IconRef::Glyph(g::WINDOW) };
    let act = |admin| Act::Run(program.clone(), c.args.clone(), admin);
    let mut h = hit(title.trim(), &program, icon, tr("Command"), act(false), score);
    h.more = vec![(g::SHIELD, tr("Run as administrator"), act(true)), (g::FOLDER, tr("Open file location"), Act::Reveal(program.clone()))];
    Some(h)
}
/// A path leads to Explorer, whatever there is
fn place_typed(q: &str) -> Option<Hit> {
    let f = os::run::at(&run::path(q)?)?;
    let mut h = file_hit("", &f);
    h.score = 1100;
    if !os::run::near(&f.path) {
        h.icon = IconRef::Glyph(g::FOLDER);
    }
    if !f.folder {
        h.act = Act::Reveal(f.path.clone());
        h.more[0] = (g::WINDOW, tr("Open"), Act::Url(f.path));
    }
    Some(h)
}

fn web(st: &State, q: &str) -> Hit {
    let (name, url) = st.cfg.search.web(q);
    hit(q, &tr("Search with {}").replace("{}", name), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 40)
}
/// What a calculation comes to, with days or with numbers. `open`: it may go on
fn sum(st: &State, q: &str, open: bool) -> Option<Hit> {
    let result = |title: &str, sub: &str, glyph: char, copy: String| hit(title, sub, IconRef::Glyph(glyph), tr("Result"), Act::Copy(copy), 1000);
    // `2027-02-01 - 2026-12-24` would also be a calculation.
    if let Some(days) = quickadd::sum(q, Date::of(st.now)) {
        return Some(match days {
            quickadd::Sum::Day(d) => result(&capital(&st.long_date(d)), &d.key(), g::CALENDAR, d.key()),
            quickadd::Sum::Days(n) => result(&plural(n, "day", "days"), q, g::CALENDAR, n.to_string()),
        });
    }
    let (comma, points) = (os::util::decimal_comma(), os::util::thousand_points());
    let x = calc::eval(q, comma, points).or_else(|| open.then(|| calc::so_far(q, comma, points)).flatten())?;
    let (read, plain) = calc::written(&calc::show(x, false), comma);
    Some(result(&read, q, g::CALC, plain))
}
/// `word` is the one that was asked for
fn meaning(word: &str, m: &Meaning) -> Hit {
    let other = if m.word == word { String::new() } else { format!("{} · ", m.word) };
    let mut h = hit(&m.text, &format!("{other}{} · {}", m.kind, m.language), IconRef::Glyph(g::BOOK), "", Act::Url(dictionary::page(&m.word)), 0);
    h.more = vec![(g::COPY, tr("Copy"), Act::Copy(m.text.clone()))];
    if !m.form_of.is_empty() {
        h.more.push((g::GLOBE, tr("Open in the browser"), h.act));
        h.act = Act::Search(Tool::Dictionary.with(&m.form_of));
    }
    h.meaning = Some(m.clone());
    h
}

pub fn glyph(t: Tool) -> char {
    match t {
        Tool::Calculator => g::CALC,
        Tool::Dictionary => g::BOOK,
        Tool::Files => g::FILE,
    }
}
/// what it is good for
pub fn purpose(t: Tool) -> &'static str {
    match t {
        Tool::Calculator => tr("Calculator"),
        Tool::Dictionary => tr("Look it up in the dictionary"),
        Tool::Files => tr("Look for files on all drives"),
    }
}
/// What one of the tools has found so far. `q` is all that was typed, which may be meant for the web after all
fn with(st: &State, t: Tool, what: &str, q: &str) -> Vec<Hit> {
    match t {
        Tool::Calculator => {
            let so_far = sum(st, what, true);
            let app = st.apps.iter().find(|a| a.id.starts_with("Microsoft.WindowsCalculator_")).map(|a| Hit { more: vec![], ..app_hit(st, a, 0) });
            let words = so_far.is_none() && !what.is_empty() && q.starts_with(char::is_alphabetic);
            so_far.into_iter().chain(app).chain(words.then(|| web(st, q))).collect()
        }
        Tool::Dictionary if what.is_empty() || st.lookup.word != what => vec![],
        Tool::Dictionary => match &st.lookup.reply {
            Reply::Waiting => vec![],
            Reply::Is(all) if !all.is_empty() => all.iter().map(|m| meaning(&all[0].word, m)).collect(),
            _ => vec![web(st, q)],
        },
        Tool::Files if what.is_empty() => vec![],
        // What was found for the words before these may still be right
        Tool::Files => {
            let names = Names::new(what);
            st.walk.files.iter().filter(|f| names.fits(&f.name)).map(|f| file_hit("", f)).collect()
        }
    }
}
/// What a tool says as long as there is nothing else to see: a sign, a line and some words more
pub fn note(st: &State) -> Option<(char, String, String)> {
    let text = st.query(Field::Search);
    let (t, what) = tools::tool(&text)?;
    let (title, more) = match t {
        Tool::Calculator if st.results.iter().any(|h| matches!(h.act, Act::Copy(_))) => return None,
        Tool::Calculator => (tr("Calculator").into(), "2*(3+4)   80 + 15%   sqrt(2)"),
        Tool::Dictionary if what.is_empty() => (tr("Dictionary").into(), tr("Type a word to see what it means")),
        Tool::Dictionary if st.lookup.word != what => (tr("Looking it up…").into(), what),
        Tool::Dictionary => match &st.lookup.reply {
            Reply::Waiting => (tr("Looking it up…").into(), what),
            Reply::Is(all) if all.is_empty() => (tr("No entry for “{}”").replace("{}", what), ""),
            Reply::Is(..) => return None,
            Reply::Failed => (tr("The dictionary cannot be reached").into(), ""),
        },
        Tool::Files if what.is_empty() => (purpose(t).into(), tr("Type a part of the name, or a pattern such as *.pdf")),
        Tool::Files if !st.results.is_empty() => return None,
        Tool::Files if walked(st, what) => (tr("Nothing found").into(), what),
        Tool::Files => (tr("Looking for files…").into(), what),
    };
    Some((glyph(t), title, more.into()))
}
/// have all drives been gone through for these words?
pub fn walked(st: &State, words: &str) -> bool {
    st.walk.done && st.walk.words == words
}

/// How much a name is worth, where it is worth `less` than another one. `slips`: letters may be wrong or missing. This is
/// worth more than the web, but less than files that are called so
fn rank(q: &str, name: &str, less: i32, slips: bool) -> Option<i32> {
    let near = || search::typos(q, name).map(|n| (58 - 4 * n - less / 15).max(41));
    // The beginning of a short word is more likely to be another one
    let nearly = || search::score(q, name).map(|_| 39 - less / 15);
    search::score_exact(q, name).map(|s| s - less).or_else(|| slips.then(|| near().or_else(nearly)).flatten())
}
/// Typed in the other layout by mistake. What was typed right comes first.
fn mistaken(other: Option<&str>, name: &str) -> Option<i32> {
    let o = other.filter(|o| o.is_ascii() || !name.is_ascii())?;
    search::score_exact(o, name).map(|s| s - 90)
}
/// Apps, commands and pages of settings by their names
fn named(st: &State, q: &str, slips: bool) -> Vec<Hit> {
    let mut v = vec![];
    let other = search::other_layout(q);
    let score = |name: &str, less: i32| rank(q, name, less, slips).max(mistaken(other.as_deref(), name).map(|s| s - less));
    let habits = st.habits.lifts(q);
    let habit = |what: &str| habits.get(what).copied().unwrap_or(0);
    for a in &st.apps {
        // Something already open or pinned is more likely to be meant.
        let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25 + habit(&a.id);
        let own = score(&a.name, -known);
        let also = a.also.iter().filter_map(|n| Some((score(n, 20 - known)?, n.as_str()))).max();
        // Programs have strange names, which count only from the beginning. One that starts others says nothing
        let file = Some(a.program()).filter(|p| search::program_score(p, &a.target).is_some());
        let called = |p| search::score_exact(q, p).filter(|s| *s > 700).max(search::program_score(q, &a.target));
        let program = file.and_then(|p| Some((called(p)? - 20 + known, p)));
        let other = also.max(program);
        let Some(s) = own.max(other.map(|o| o.0)) else { continue };
        let mut h = app_hit(st, a, s);
        if own.is_none() {
            h.sub = other.map(|o| o.1.to_string()).unwrap_or_default();
        }
        v.push(h);
    }
    let commands: [(&'static str, char, Act); 18] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Hibernate", g::HIBERNATE, Act::Session(Session::Hibernate)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Stopwatch", g::TIMER, Act::Stopwatch),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Task Manager", g::SPEED, Act::Url(os::util::system("taskmgr.exe"))),
        ("Run", g::WINDOW, Act::RunDialog),
        ("Show desktop", g::HIDE, Act::ShowDesktop),
        ("Calendar", g::CALENDAR, Act::Open(What::Calendar)),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() || name == "Hibernate" && !st.can_hibernate {
            continue;
        }
        // Nobody wants the computer to restart because of a slip in "reset".
        let found = |name: &str| if matches!(act, Act::Session(_)) { rank(q, name, 30, false) } else { score(name, 30) };
        if let Some(s) = found(tr(name)).max(found(name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s));
        }
    }
    // "Windows recovery" is the page "Recovery", while "Windows Update" has it in its name.
    let bare = q.get(..8).filter(|w| w.eq_ignore_ascii_case("windows ")).map(|w| q[w.len()..].trim_start());
    for (name, also, url, glyph) in PAGES {
        let tool = !url.contains(':');
        let found = |q: &str| {
            // Exactly, and more than letters here and there: there are many of them.
            let enough = 230 * q.split_whitespace().count() as i32;
            let called = [*also, tr(also)].into_iter().flat_map(|w| w.split(", ")).filter_map(|w| search::score_exact(q, w)).max().filter(|s| *s > enough);
            let file = tool.then(|| search::program_score(q, url)).flatten();
            rank(q, tr(name), 45, slips).max(rank(q, name, 45, slips)).max(called.map(|s| s - 70)).max(file.map(|s| s - 45))
        };
        let Some(s) = found(q).max(bare.and_then(found)).max(score(tr(name), 45)).max(score(name, 45)) else { continue };
        // Windows has some of its tools among its apps.
        if tool && st.apps.iter().any(|a| a.target.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(url))) {
            continue;
        }
        let (sub, kind, to) = if tool { (*url, tr("App"), os::util::system(url)) } else { (tr("Windows settings"), tr("Settings"), url.to_string()) };
        v.push(hit(tr(name), sub, IconRef::Glyph(*glyph), kind, Act::Url(to), s + habit(url)));
    }
    v
}
/// is there anything that is called what was typed, and not only something like it?
pub fn found(v: &[Hit]) -> bool {
    v.iter().any(|h| h.score > 200)
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    if let Some((t, what)) = tools::tool(query) {
        return with(st, t, what, q);
    }
    let mut v = vec![];
    // A bracket that is still open belongs to nothing else
    v.extend(sum(st, q, q.contains(['(', '（'])));
    let words: Vec<&str> = q.split_whitespace().collect();
    if let Some(s) = quickadd::timer(q) {
        v.push(hit(&format!("{} {}", tr("Timer"), exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&pair(name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    let mut known = named(st, q, false);
    v.extend(command(st, q, found(&known)).or_else(|| place_typed(q)));
    if !found(&v) && !found(&known) {
        // Perhaps a letter is wrong
        known = named(st, q, true);
    }
    v.extend(known);
    let other = search::other_layout(q);
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score_exact(q, &w.title).max(mistaken(other.as_deref(), &w.title)).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    if !found(&v) {
        let files = st.cfg.search.files && words.len() <= 3 && q.chars().count() >= 2 && run::path(q).is_none();
        for (t, fits, score) in [(Tool::Dictionary, is_word(q), 38), (Tool::Files, files, 37)] {
            if fits {
                v.push(hit(q, purpose(t), IconRef::Glyph(glyph(t)), t.name(), Act::Search(t.with(q)), score));
            }
        }
    }
    v.push(web(st, q));
    sort(&mut v);
    v
}
/// The name a result is remembered by when it is chosen: apps, tools and pages of the settings. What is typed to find
/// anything else, the web above all, is nobody's business and is not written down.
pub fn habit(h: &Hit) -> Option<&str> {
    match &h.act {
        Act::Launch(id) => Some(id),
        Act::Url(u) => PAGES.iter().map(|p| p.2).find(|p| u == p || !p.contains(':') && u.ends_with(p)),
        _ => None,
    }
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() && tools::tool(query).is_none() {
        v.extend(previous.iter().filter(|h| late(h)).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st.programs = ["explorer.exe", "notepad.exe", "winver.exe", "find.exe", "ping.exe", "services.msc"].iter().map(|n| (n.to_string(), format!(r"C:\Windows\System32\{n}"))).collect();
        st
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("100-10-20+5"), "75");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("таймер 10"), "Timer 10m");
        assert_eq!(first("таймер 1ч 30м"), "Timer 1h 30m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn a_wrong_letter_does_not_hide_an_app() {
        let st = state();
        // Without what it could be searched for with instead
        let titles = |q: &str| results(&st, q).into_iter().filter(|h| !matches!(h.act, Act::Search(_))).map(|h| h.title).collect::<Vec<_>>();
        for (typed, meant) in [("notpead", "Notepad"), ("calculater", "Calculator"), ("setam", "Steam"), ("blutooth", "Bluetooth and devices"), ("scrennshot", "Screenshot")] {
            assert_eq!(titles(typed)[0], meant, "{typed}");
        }
        // What is called so is enough
        assert!(!titles("notion").iter().any(|t| t == "Notepad"));
        assert_eq!(titles("eiffel tower"), ["eiffel tower"]);
    }
    #[test]
    fn apps_are_found_by_their_names_in_english() {
        let mut st = state();
        st.apps.push(smooth_platform::apps::App { id: "e".into(), name: "エクスプローラー".into(), also: vec!["File Explorer".into()], ..Default::default() });
        st.apps.push(smooth_platform::apps::App { id: "r".into(), name: "レジストリ エディター".into(), target: r"C:\Windows\regedit.exe".into(), ..Default::default() });
        for (typed, meant, as_well) in
            [("explorer", "エクスプローラー", "File Explorer"), ("exploerr", "エクスプローラー", "File Explorer"), ("エクスプ", "エクスプローラー", ""), ("rege", "レジストリ エディター", "regedit")]
        {
            let h = &results(&st, typed)[0];
            assert_eq!((h.title.as_str(), h.sub.as_str()), (meant, as_well), "{typed}");
        }
        assert!(!matches!(results(&st, "edit")[0].act, Act::Launch(_)));
    }
    #[test]
    fn commands_are_run_and_paths_opened() {
        let st = state();
        let first = |q: &str| results(&st, q).remove(0);
        let runs = |q: &str| if let Act::Run(program, args, false) = first(q).act { Some((program.rsplit_once('\\').unwrap().1.to_string(), args)) } else { None };
        for (typed, program, args) in [
            ("explorer.exe", "explorer.exe", ""),
            ("Notepad.exe C:\\a.txt", "notepad.exe", "C:\\a.txt"),
            ("winver", "winver.exe", ""),
            ("services.msc", "services.msc", ""),
            ("ping -t example.com", "ping.exe", "-t example.com"),
            (r"c:/windows/explorer.exe /e", "explorer.exe", "/e"),
        ] {
            assert_eq!(runs(typed), Some((program.to_string(), args.to_string())), "{typed}");
        }
        // Apps go first, and so do questions for the web
        for q in ["notepad", "find my keys", "explorer.exe not working", "nothing.exe", r"C:\nowhere\explorer.exe"] {
            assert_eq!(runs(q), None, "{q}");
        }
        assert!(matches!(&results(&st, "find")[..], [web, find, ..] if web.score == 40 && matches!(find.act, Act::Run(..))));
        assert!(first("winver").more.iter().any(|m| matches!(&m.2, Act::Run(_, _, true))));

        let system = r"C:\Windows\System32";
        assert!(matches!(first(system).act, Act::Url(p) if p == system));
        assert!(matches!(first("%windir%/win.ini").act, Act::Reveal(p) if p.to_lowercase() == r"c:\windows\win.ini"));
        assert!(matches!(first(r"\\server\share").act, Act::Url(p) if p == r"\\server\share"));
        assert!(!results(&st, r"C:\nowhere").iter().any(|h| h.score > 60));
        // Files that arrive later do not take its place
        assert_eq!(refresh(&st, system, &results(&st, system)).iter().filter(|h| h.score == 1100).count(), 1);
    }
    fn searching(text: &str) -> State {
        let mut st = state();
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(text));
        st
    }
    /// what can be seen: the titles, and what the tool has to say
    fn seen(st: &mut State) -> (Vec<String>, Option<(String, String)>) {
        st.results = results(st, st.draft(Field::Search));
        (st.results.iter().map(|h| h.title.clone()).collect(), note(st).map(|(_, title, more)| (title, more)))
    }
    #[test]
    fn the_calculator_answers_before_the_end() {
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
        for (typed, sum) in [("= 1250*(12+3", "18750"), ("calc 7*", "7"), ("＝２＋２", "4"), ("1250*15", "18750"), ("1250*(12+3", "18750")] {
            let h = results(&state(), typed).remove(0);
            assert_eq!(digits(&h.title), sum, "{typed}");
            assert!(matches!(h.act, Act::Copy(s) if s == sum), "{typed}");
        }
        let mut st = searching("= 2+2");
        st.apps.push(smooth_platform::apps::App { id: "Microsoft.WindowsCalculator_x!App".into(), name: "Calculator".into(), ..Default::default() });
        assert_eq!(seen(&mut st), (vec!["4".into(), "Calculator".into()], None));
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("="));
        assert!(matches!(seen(&mut st), (v, Some(_)) if v == ["Calculator"]));
        // It was the beginning of a question
        assert_eq!(results(&st, "calc exe not found")[1].title, "calc exe not found");
    }
    #[test]
    fn a_word_is_looked_up_only_when_it_is_asked_for() {
        let offered = |q: &str| results(&state(), q).into_iter().filter_map(|h| if let Act::Search(s) = h.act { Some(s) } else { None }).collect::<Vec<_>>();
        assert_eq!(offered("harbour"), ["define harbour", "? harbour"]);
        assert_eq!(offered("2026 report"), ["? 2026 report"]);
        for q in ["notepad", "2+2", "2*(3+", "rust-lang.org", "how tall is the eiffel tower", r"C:\nowhere"] {
            assert_eq!(offered(q), [""; 0], "{q}");
        }
        let mut st = state();
        st.cfg.search.files = false;
        assert!(!results(&st, "harbour").iter().any(|h| matches!(&h.act, Act::Search(s) if s.starts_with('?'))));
    }
    #[test]
    fn the_dictionary_says_what_it_knows() {
        let mut st = searching("define harbour");
        let waiting = (vec![], Some(("Looking it up…".to_string(), "harbour".to_string())));
        assert_eq!(seen(&mut st), waiting);
        st.lookup = Lookup { word: "harbour".into(), reply: Reply::Waiting };
        assert_eq!(seen(&mut st), waiting);
        let meaning = |word: &str, kind: &str, text: &str, form_of: &str| Meaning {
            word: word.into(),
            kind: kind.into(),
            language: "English".into(),
            text: text.into(),
            example: String::new(),
            form_of: form_of.into(),
        };
        st.lookup.reply = Reply::Is(vec![meaning("harbour", "Noun", "Spelling of harbor", "harbor"), meaning("harbor", "Verb", "To give shelter", "")]);
        assert_eq!(seen(&mut st), (vec!["Spelling of harbor".into(), "To give shelter".into()], None));
        assert_eq!([st.results[0].about(), st.results[1].about()], ["Noun · English", "harbor · Verb · English"]);
        assert!(matches!(&st.results[0].act, Act::Search(s) if s == "define harbor"));
        assert!(matches!(&st.results[1].act, Act::Url(u) if u == "https://en.wiktionary.org/wiki/harbor"));
        for (reply, says) in [(Reply::Is(vec![]), "No entry for “harbour”"), (Reply::Failed, "The dictionary cannot be reached")] {
            st.lookup.reply = reply;
            assert_eq!(seen(&mut st), (vec!["define harbour".into()], Some((says.into(), String::new()))));
        }
        // An answer that comes too late is about another word
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("define harbours"));
        assert!(st.results.len() == 1 && seen(&mut st).0.is_empty());
    }
    #[test]
    fn files_stay_where_they_are_while_more_are_found() {
        let file = |path: &str| smooth_platform::files::Hit { name: path.rsplit('\\').next().unwrap().into(), path: path.into(), folder: false };
        let mut st = searching("? rep");
        assert_eq!(seen(&mut st).1.unwrap().0, "Looking for files…");
        st.walk = Walk { words: "rep".into(), files: vec![file(r"D:\a\Yearly report.pdf"), file(r"D:\rep.txt")], done: false };
        assert_eq!(seen(&mut st), (vec!["Yearly report.pdf".into(), "rep.txt".into()], None));
        st.walk.files.push(file(r"E:\rep"));
        let more = refresh(&st, "? rep", &st.results);
        assert_eq!(more.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Yearly report.pdf", "rep.txt", "rep"]);
        // Those that are still right are there at once
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("? repo *.pdf"));
        assert_eq!(seen(&mut st).0, ["Yearly report.pdf"]);
        st.walk = Walk { words: "repo *.pdf".into(), files: vec![], done: true };
        assert_eq!(seen(&mut st), (vec![], Some(("Nothing found".into(), "repo *.pdf".into()))));
    }
    #[test]
    fn files_with_other_letters_come_later() {
        let score = |q: &str, name: &str| file_hit(q, &smooth_platform::files::Hit { name: name.into(), path: format!(r"C:\{name}"), folder: false }).score;
        let web = results(&state(), "zzzz")[0].score;
        assert!(score("report", "Report.pdf") > score("reprot", "Report.pdf") && score("reprot", "Report.pdf") > web);
        // One letter of five, or more that are left out
        assert!([score("crate", "create.txt"), score("rdme", "README.md")].iter().all(|s| *s < web));
    }
    #[test]
    fn an_app_hidden_from_the_bar_can_be_pinned_there_again() {
        let mut st = state();
        st.cfg.bar.pins = Some(vec!["notion".into()]);
        let bar = |st: &State| with_app(st, "notion")[1].last().map(|a| a.1);
        assert_eq!(bar(&st), Some("Unpin from the bar"));
        st.cfg.bar.hidden_apps.push("notion".into());
        assert_eq!(bar(&st), Some("Pin to the bar"));
        assert_eq!(with_app(&st, "notion")[1][0].1, "Unpin from Start", "there it still is");
    }
    #[test]
    fn a_slip_finds_an_app_but_ends_no_session() {
        let st = state();
        assert_eq!(results(&st, "claculator")[0].title, "Calculator");
        for q in ["reset", "shot down", "sleap"] {
            assert!(!results(&st, q).iter().any(|h| matches!(h.act, Act::Session(_))), "{q}");
        }
        assert!(matches!(results(&st, "restart")[0].act, Act::Session(Session::Restart)));
    }
    #[test]
    fn the_wrong_layout_finds_the_same() {
        let mut st = state();
        (st.apps[0].name, st.apps[1].name) = ("Discord".into(), "Блокнот".into());
        for (typed, found) in [("вшысщкв", "Discord"), (",kjryjn", "Блокнот"), ("ыщгтв", "Sound")] {
            assert_eq!(results(&st, typed)[0].title, found);
        }
        assert!(!results(&st, "куыефке").iter().any(|h| matches!(h.act, Act::Session(_))), "that is restart");
        st.apps[2].name = "вшысщкв".into();
        assert_eq!(results(&st, "вшысщкв")[0].title, "вшысщкв");
    }
    #[test]
    fn a_hit_uses_the_matched_app_for_its_name_and_actions() {
        let st = state();
        let app = App { id: "notes".into(), name: "Notes".into(), target: r"C:\Notes\notes.exe".into(), remove: Remove::Entry(Default::default()), ..Default::default() };
        let h = app_hit(&st, &app, 100);
        assert_eq!(h.title, app.name);
        assert!(h.more.iter().any(|m| matches!(&m.2, Act::Reveal(path) if path == &app.target)));
        assert!(h.more.iter().any(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == &app.id)));
    }
    #[test]
    fn what_was_chosen_before_comes_first() {
        let mut st = state();
        let first = |st: &State, q: &str| results(st, q)[0].title.clone();
        assert_eq!(first(&st, "not"), "Notion");
        let chosen = results(&st, "not").into_iter().find(|h| h.title == "Notepad").unwrap();
        st.habits.learn("not", habit(&chosen).unwrap(), 1);
        assert_eq!((first(&st, "not"), first(&st, "no"), first(&st, "noti")), ("Notepad".into(), "Notepad".into(), "Notion".into()));
        assert!(results(&st, "zzzz").iter().all(|h| habit(h).is_none()), "the web is not remembered");
    }
    #[test]
    fn settings_answer_to_what_people_call_them() {
        let st = state();
        for (q, name) in [
            ("dark mode", "Colours"),
            ("resolution", "Display"),
            ("add or remove", "Installed apps"),
            ("bitlocker", "Device encryption"),
            ("environment var", "Advanced system settings"),
            ("restore point", "Create a restore point"),
            ("time zone", "Date and time"),
        ] {
            let found: Vec<_> = results(&st, q).into_iter().filter(|h| h.title == name).collect();
            assert!(found.len() == 1 && results(&st, q)[0].title == name, "{q}");
        }
        assert!(!results(&st, "rkm").iter().any(|h| h.title == "Colours"), "letters here and there are not enough");
    }
    #[test]
    fn a_page_is_found_with_windows_in_front() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        for (typed, page) in [
            ("windows recovery", "Recovery"),
            ("Windows restore point", "Create a restore point"),
            ("windows bluetooth", "Bluetooth and devices"),
            ("windows sound", "Sound"),
            ("windows update", "Windows Update"),
        ] {
            assert_eq!(first(typed), page, "{typed}");
        }
        assert!(!results(&st, "windows notepad").iter().any(|h| h.title == "Notepad"), "only what belongs to Windows");
    }
    #[test]
    fn a_program_is_found_by_its_file() {
        let mut st = state();
        for (id, name, target) in [("git", "Git CMD", r"C:\Git\git-cmd.exe"), ("cmd", "Eingabeaufforderung", r"C:\Windows\System32\cmd.exe"), ("chat", "Chat", r"C:\Chat\Update.exe")] {
            st.apps.push(App { id: id.into(), name: name.into(), target: target.into(), ..Default::default() });
        }
        for (q, name) in [("cmd", "Eingabeaufforderung"), ("CMD.exe", "Eingabeaufforderung"), ("git cmd", "Git CMD"), ("devmgmt.msc", "Device Manager"), ("diskmgmt", "Disk Management")] {
            assert_eq!(results(&st, q)[0].title, name, "{q}");
        }
        assert!(!results(&st, "update").iter().any(|h| h.title == "Chat"));
    }
    #[test]
    fn tools_of_windows_are_found_once() {
        let mut st = state();
        let hits = |st: &State| results(st, "device man").into_iter().filter(|h| h.title.starts_with("Device")).collect::<Vec<_>>();
        let found = hits(&st);
        assert!(matches!(&found[..], [Hit { act: Act::Url(u), .. }] if u.to_lowercase().ends_with(r"\system32\devmgmt.msc")), "by its full path");
        assert_eq!(habit(&found[0]), Some("devmgmt.msc"));
        // Some have it in their Start menu.
        (st.apps[0].name, st.apps[0].target) = ("Device Manager".into(), r"C:\Windows\system32\devmgmt.msc".into());
        assert!(matches!(&hits(&st)[..], [Hit { act: Act::Launch(_), .. }]));
    }
    #[test]
    fn what_win_x_offers_is_found_by_its_name() {
        let st = state();
        for name in [
            "Installed apps",
            "Power options",
            "Event Viewer",
            "About this PC",
            "Device Manager",
            "Network connections",
            "Disk Management",
            "Computer Management",
            "Services",
            "Task Manager",
            "Run",
            "Show desktop",
        ] {
            assert_eq!(results(&st, name)[0].title, name);
        }
    }
    #[test]
    fn hibernate_is_found_only_while_windows_has_it() {
        let mut st = state();
        let found = |st: &State| results(st, "hiber").iter().any(|h| matches!(h.act, Act::Session(Session::Hibernate)));
        assert!(!found(&st));
        st.can_hibernate = true;
        assert!(found(&st));
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(smooth_core::start::StartPins::from_bar(&["notepad".into()]));
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        let pins = st.cfg.bar.start_pins.as_mut().unwrap();
        use smooth_core::start::Tile;
        pins.set_pin("notion", true);
        pins.group(&Tile::App("notepad".into()), &Tile::App("notion".into()), "Tools");
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        st.cfg.bar.start_pins.as_mut().unwrap().set_pin("notepad", false);
        pins_changed(&mut st);
        assert!(can(&st, true) && !can(&st, false));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().flat_map(|p| [p.0, p.1]).filter(|t| !t.is_empty()).map(String::from).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit("notep", &smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
