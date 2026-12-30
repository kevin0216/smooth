//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::dictionary::{self, Meaning};
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::tools::{is_word, tool, Names, Tool};
use smooth_core::{calc, quickadd, run, search};
use smooth_platform as os;

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Mobile hotspot", "ms-settings:network-mobilehotspot", g::HOTSPOT),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score, meaning: None }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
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
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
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
    let e = st.cfg.search.engine;
    hit(q, &tr("Search with {}").replace("{}", e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40)
}
fn result(sum: &str, x: f64) -> Hit {
    let (read, plain) = calc::written(&calc::show(x), os::util::decimal_comma());
    hit(&read, sum, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(plain), 1000)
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
            let so_far = calc::so_far(what, os::util::decimal_comma()).map(|x| result(what, x));
            let app = st.apps.iter().find(|a| a.id.starts_with("Microsoft.WindowsCalculator_")).map(|a| Hit { more: vec![], ..app_hit(st, &a.id, 0) });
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
    let (t, what) = tool(st.draft(Field::Search))?;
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

/// Apps, commands and pages of settings by their names. `rank` is told how much less than another one a name is worth
fn named(st: &State, q: &str, rank: impl Fn(&str, i32) -> Option<i32>) -> Vec<Hit> {
    let mut v = vec![];
    for a in &st.apps {
        // Something already open or pinned is more likely to be meant.
        let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
        let own = rank(&a.name, -known);
        let other = a.also.iter().filter_map(|n| Some((rank(n, 20 - known)?, n.as_str()))).max();
        // Programs have strange names, which count only from the beginning
        let program = search::score(q, a.program()).filter(|s| *s > 700).map(|s| (s - 20 + known, a.program()));
        let other = other.max(program);
        let Some(s) = own.max(other.map(|o| o.0)) else { continue };
        let mut h = app_hit(st, &a.id, s);
        if own.is_none() {
            h.sub = other.map(|o| o.1.to_string()).unwrap_or_default();
        }
        v.push(h);
    }
    let commands: [(&'static str, char, Act); 13] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() {
            continue;
        }
        if let Some(s) = rank(tr(name), 30).max(rank(name, 30)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s));
        }
    }
    for (name, url, glyph) in PAGES {
        if let Some(s) = rank(tr(name), 45).max(rank(name, 45)) {
            v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s));
        }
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
    if let Some((t, what)) = tool(query) {
        return with(st, t, what, q);
    }
    let mut v = vec![];
    let comma = os::util::decimal_comma();
    // A bracket that is still open belongs to nothing else
    let so_far = || calc::so_far(q, comma).filter(|_| q.contains(['(', '（']));
    if let Some(x) = calc::eval(q, comma).or_else(so_far) {
        v.push(result(q, x));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if let Some(s) = quickadd::timer(q) {
        v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::i18n::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    let typed = |name: &str, less: i32| search::score(q, name).map(|s| s - less);
    let mut known = named(st, q, typed);
    v.extend(command(st, q, found(&known)).or_else(|| place_typed(q)));
    if !found(&v) && !found(&known) {
        // Perhaps a letter is wrong. This is worth more than the web, but less than files that are called so
        known = named(st, q, |name, less| typed(name, less).or_else(|| search::typos(q, name).map(|n| (58 - 4 * n - less / 15).max(41))));
    }
    v.extend(known);
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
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
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() && tool(query).is_none() {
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
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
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
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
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
