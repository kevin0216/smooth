//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::deck::{Hand, DIM};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::bubble::About;
use smooth_core::cellular::{Carrier, Role};
use smooth_core::charge::{Cell, Contract, Offer, Pace, Partner, Port};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Agents, AppsAs, Config, Island, Order};
use smooth_core::date::Date;
use smooth_core::dictionary::Meaning;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::folders::Folder;
use smooth_core::hotspot::{Access, Band, Guest, Hotspot, Obstacle};
use smooth_core::i18n::{plural, tr};
use smooth_core::ics::Event;
use smooth_core::ime;
use smooth_core::place::{Here, Spot};
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::thunderbolt::{Controller, Device, Link, Router};
use smooth_core::tools::{tool, Tool};
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::net::Wants;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [en|pl|ru|…] [scale=1.5] [wall=picture.jpg] [face=picture.jpg] [accent=#rrggbb]`
/// With an accent the picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_language(args.iter().find(|a| smooth_core::i18n::find(a).is_some()).map_or("en", |a| a.as_str()));
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(smooth_core::i18n::tag());
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        st.user_picture = val("face").map(Into::into);
        let name = args.first().map_or("bar", |s| s.as_str());
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && smooth_core::i18n::find(a).is_none() && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            gfx.shared.cut();
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        for s in gfx.shared.cut() {
            eprintln!("does not fit: {s}");
        }
        Ok(())
    }
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let (name, value) = name.split_once(':').unwrap_or((name, ""));
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "bar-apps" => {
            // So many that the gauges have to make room
            let n = value.parse().unwrap_or(18);
            st.tasks.extend(('A'..='Z').skip(st.tasks.len()).map(|c| Task { id: format!("{c}…"), windows: vec![], pinned: true }));
            st.tasks.truncate(n);
            return Some(vec![]);
        }
        "home" => What::Home,
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" => {
            st.tab = Tab::Notes;
            What::Home
        }
        "start" => What::Start,
        "start-folders" => {
            st.cfg.search.folders = Some(Folder::ALL.to_vec());
            What::Start
        }
        "start-apps" | "start-grid" | "start-letters" => {
            // Few pins, so that the list begins further up
            (st.cfg.search.recent, st.cfg.search.app_folders, st.cfg.search.order) = (false, true, Order::Japanese);
            st.cfg.bar.start_pins = Some(st.taskbar_pins.clone());
            for (i, folder) in [(1, "Accessories"), (3, "Accessories"), (4, "Accessories"), (0, "Windows Tools"), (7, "Windows Tools")] {
                st.apps[i].folder = folder.into();
            }
            let names = ["3D Viewer", "Почта", "カメラ", "メモ", "設定"].map(String::from);
            let grid = name == "start-grid";
            // Tiles are higher: the open folder is in the picture only when it comes first
            for name in names.into_iter().skip(grid as usize).chain(('B'..='Z').map(|c| format!("{c}…"))) {
                st.apps.push(os::apps::App { id: name.clone(), name, ..Default::default() });
            }
            st.arrange();
            st.unfolded = Some(if name == "start-letters" { Unfolded::Headings } else { Unfolded::Folder("Accessories".into()) });
            if grid {
                st.cfg.search.apps_as = AppsAs::Grid;
            }
            What::Start
        }
        "settings-search" => {
            // A name like this one brings another choice
            st.apps[0].name = "檔案總管".into();
            What::Settings(Page::Search)
        }
        "search" => {
            let (words, selected) = if value.is_empty() { ("no", st.selected) } else { (value, 0) };
            st.selected = selected;
            st.drafts.insert(Field::Search, TextBox::new(words));
            st.field = Some(Field::Search);
            match tool(words) {
                Some((Tool::Dictionary, word)) => st.lookup = looked_up(word),
                Some((Tool::Files, words)) => st.walk = walked(words),
                _ => {}
            }
            st.results = crate::search::results(st, words);
            What::Start
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "run" | "run-chosen" | "run-missing" => {
            ran(st, value);
            match name {
                "run-chosen" => {
                    st.run.chosen = Some(1);
                    st.drafts.insert(Field::Run, TextBox::new(&st.run.rows.get(1)?.text));
                }
                "run-missing" => st.run.trouble = Some(tr("“{}” was not found").replace("{}", value)),
                _ => {}
            }
            What::Run
        }
        "google" | "google-home" => {
            st.google = match value {
                "key" => Google::Key,
                "asking" => Google::Asking,
                "in" => Google::In("ola@example.com".into()),
                "off" => Google::Off,
                "ended" => Google::Ended,
                _ => Google::None,
            };
            if name == "google" {
                What::Settings(Page::Feeds)
            } else {
                What::Home
            }
        }
        "place" | "weather-here" => {
            st.cfg.weather.here = true;
            st.here = match value {
                "asked" => Here::Asked,
                "unasked" => Here::Unasked,
                "refused" => Here::Refused,
                "unknown" => Here::Unknown,
                _ => Here::At(Spot::new(50.06, 19.94, 100.0)?),
            };
            st.here_at = Some(st.now - 300);
            st.here_name = (value != "unnamed").then(|| "Kraków".into());
            if name == "place" {
                What::Settings(Page::Feeds)
            } else {
                What::Weather
            }
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" => What::Switcher,
        "windows" => What::Windows("Notes".into()),
        "apps" | "apps-windows" => {
            // More than the bar has room for, and one of these has windows
            st.tasks.extend(('A'..='R').skip(st.tasks.len()).map(|c| Task { id: format!("{c}…"), windows: vec![], pinned: true }));
            let k = st.tasks.iter().position(|t| t.id == "Notes")?;
            let notes = st.tasks.remove(k);
            st.tasks.insert(11, notes);
            (st.panel_at, st.more) = (960.0, (name == "apps-windows").then(|| "Notes".into()));
            What::Widget(Island::Apps)
        }
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id, None) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github | Island::Ai));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" | "wifi-refreshing" => {
            st.net.scanning = name == "wifi-refreshing";
            What::Quick(Quick::Wifi)
        }
        "wifi-passpoint" => {
            // One that a provider gets somebody into, and one nobody has been to yet
            let near = os::net::Wifi { ssid: "Ferry Terminal".into(), signal: 90, secure: true, wants: Wants::Other, passpoint: true, known: true, connected: true, profile: "Harbour Mobile".into() };
            let new = os::net::Wifi { ssid: "Airport".into(), signal: 60, secure: true, wants: Wants::Login, passpoint: true, ..Default::default() };
            (st.wifi_ask, st.net.networks) = (Some(new.ssid.clone()), vec![near, new]);
            What::Quick(Quick::Wifi)
        }
        "wifi-login" | "wifi-asks" => {
            // The network of a company, and what comes after a sign-in when Windows does not know whom to trust there
            let office = os::net::Wifi { ssid: "Harbour Office".into(), signal: 80, secure: true, wants: Wants::Login, ..Default::default() };
            let ssid = office.ssid.clone();
            st.net.networks.insert(1, office);
            if name == "wifi-login" {
                st.wifi_ask = Some(ssid);
                st.drafts.insert(Field::WifiUser, TextBox::new("anna@example.com"));
                st.field = Some(Field::WifiPassword);
            } else {
                (st.wifi_ask, st.net.joining) = (None, Some(os::net::Joining { ssid, asks: true }));
            }
            What::Quick(Quick::Wifi)
        }
        "hotspot" | "hotspot-edit" | "hotspot-save" | "hotspot-tile" => {
            let access = Access { name: "Harbour 4711".into(), password: "blue-boat-7".into(), band: Band::Auto };
            let guest = |name: &str, n| Guest { name: name.into(), address: format!("02:00:5E:10:00:0{n}") };
            let on = matches!(name, "hotspot" | "hotspot-tile");
            st.hotspot_is(Hotspot { on, access, bands: vec![Band::Auto, Band::Two, Band::Five], guests: vec![guest("Annas-Phone", 1), guest("", 2)], room: 8, ..Default::default() });
            if !on {
                st.drafts.insert(Field::HotspotPassword, TextBox::new(if name == "hotspot-edit" { "boat" } else { "red-boat-8" }));
                st.field = Some(Field::HotspotPassword);
            }
            if name == "hotspot-tile" {
                // Beside the one of the modem there is less room for it
                st.input = Default::default();
            }
            What::Quick(if name == "hotspot-tile" { Quick::Main } else { Quick::Hotspot })
        }
        "hotspot-barred" => {
            st.hotspot.barred = Some(Obstacle::Provider);
            What::Quick(Quick::Hotspot)
        }
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "outputs" => {
            st.drawer = Some(Drawer::Outputs);
            What::Quick(Quick::Main)
        }
        "mixer" | "mixer-empty" => {
            st.drawer = Some(Drawer::Mixer);
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "battery" | "battery-adapter" => {
            if let Some(b) = &mut st.battery {
                (b.charging, b.plugged, b.minutes) = (true, true, None);
            }
            if name == "battery-adapter" {
                st.charge.ports.clear();
            }
            What::Quick(Quick::Battery)
        }
        "battery-used" => {
            st.charge.cells[0].flow = Some(-6400);
            st.charge.ports[0] = Default::default();
            What::Quick(Quick::Battery)
        }
        "thunderbolt" => What::Quick(Quick::Thunderbolt),
        "thunderbolt-none" => {
            st.thunderbolt.controllers[0].devices.clear();
            What::Quick(Quick::Thunderbolt)
        }
        "input" => What::Quick(Quick::Input),
        "methods" => {
            st.method = st.input.next(None, false);
            What::Methods
        }
        "mobile" => What::Quick(Quick::Mobile),
        "cellular" => What::Quick(Quick::Cellular),
        "mobile-bar" | "mobile-quick" => {
            // On the train: no Wi-Fi, and typing in another language
            let mobile = st.net.mobile.as_mut()?;
            mobile.used = true;
            (st.net.name, st.net.wireless) = (mobile.name.clone(), false);
            st.input.current = Some(1);
            if name == "mobile-bar" {
                return Some(vec![]);
            }
            What::Quick(Quick::Main)
        }
        "airplane" | "airplane-bar" => {
            st.net = os::net::Net { airplane: Some(true), wifi: Some(false), bluetooth: Some(false), mobile: Some(Default::default()), ..Default::default() };
            if name == "airplane-bar" {
                return Some(vec![]);
            }
            What::Quick(Quick::Main)
        }
        "github-told" => {
            let (about, title, text) = match value {
                "push" => (Subject::Push, tr("Local changes have been pushed to remote").to_string(), "engine/fix/valves"),
                "pull" => (Subject::Pull, tr("Pull request opened").to_string(), "engine #42: Open the valves a little earlier"),
                "news" => (Subject::News, "Notes on the second edition".to_string(), &*format!("notes · {}", tr("Your review is wanted"))),
                _ => (Subject::Commit, tr("Staged {}!").replace("{}", &plural(3, "commit", "commits")), "engine/main"),
            };
            st.tell(Island::Github, about, &title, text, To::Sender, Duration::from_secs(60));
            if value == "bar" {
                return Some(vec![]);
            }
            What::Island(Island::Github)
        }
        "battery-slow" | "battery-slow-home" => {
            let b = st.battery.as_mut()?;
            (b.charging, b.plugged, b.minutes) = (true, true, None);
            st.look.animations = value != "still";
            // Told once it has been like this for a while
            let from = Instant::now() - Duration::from_secs(120);
            st.drip.look(true, true, b.percent, Some(2400), from);
            st.drip.look(true, true, b.percent, Some(2400), Instant::now());
            if name == "battery-slow-home" {
                return Some(vec![What::Quick(Quick::Main)]);
            }
            let text = tr("The battery gets only {}").replace("{}", &amount(2400, 1, "W"));
            st.tell(Island::Status, Subject::Charger, tr("Slow charger"), &text, To::Panel(What::Quick(Quick::Battery)), Duration::from_secs(60));
            match value {
                "alone" => What::Island(Island::Status),
                "top" => {
                    st.cfg.bar.edge = smooth_core::config::Edge::Top;
                    What::Island(Island::Status)
                }
                _ => return Some(vec![]),
            }
        }
        "battery-charging" | "battery-saving" | "battery-saving-charging" | "battery-below" | "battery-below-charging" => {
            let b = st.battery.as_mut()?;
            (b.plugged, b.saver) = (name.ends_with("charging"), name.contains("saving"));
            st.cfg.bar.battery_percent_below = name.contains("below");
            return Some(vec![]);
        }
        "weather" => What::Weather,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-system" => What::Menu(Menu::System),
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-language" => What::Menu(Menu::Language),
        "menu-order" => What::Menu(Menu::Order),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    // Nothing to tell, with and without the greeting.
                    "idle" | "dot" => {
                        st.events.clear();
                        st.own.clear();
                        st.cfg.bar.greeting = mode == "idle";
                    }
                    "volume" => st.bubble = Some((About::Volume, soon)),
                    "brightness" => st.bubble = Some((About::Brightness, soon)),
                    "airplane" => (st.bubble, st.net.airplane) = (Some((About::Airplane, soon)), Some(true)),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// a dictionary with a single word
fn looked_up(word: &str) -> Lookup {
    let all = [
        ("Noun", "A place at the coast where ships lie sheltered from wind and waves, often behind a wall that was built into the sea.", "The harbour freezes over in January."),
        ("Noun", "Any place where somebody is safe.", ""),
        ("Verb", "To give shelter to somebody, or to hide them.", ""),
        ("Verb", "To have a feeling for a long time without showing it.", "She harboured no doubts."),
        ("Verb", "To drop anchor in a sheltered place.", ""),
    ];
    let one = |word: &str, kind: &str, text: &str, example: &str| Meaning {
        word: word.into(),
        kind: kind.into(),
        language: "English".into(),
        text: text.into(),
        example: example.into(),
        form_of: String::new(),
    };
    let mut all: Vec<_> = all.iter().map(|(kind, text, example)| one("harbour", kind, text, example)).collect();
    match word {
        "harbours" => all.insert(0, Meaning { form_of: "harbour".into(), ..one(word, "Noun", "plural of harbour", "") }),
        "harbour" => {}
        _ => all.clear(),
    }
    Lookup { word: word.into(), reply: if word == "…" { Reply::Waiting } else { Reply::Is(all) } }
}
fn walked(words: &str) -> Walk {
    let folders = [r"D:\Office", r"D:\Office\2025", r"D:\Office\2025\Drafts", r"E:\Backup\Desk", r"C:\ProgramData\Notes\Samples"];
    let names = ["Report.pdf", "Reports", "Annual report.docx", "Weather report.txt", "report-template.html"];
    let file = |(dir, name): (&str, &str)| os::files::Hit { name: name.into(), path: format!(r"{dir}\{name}"), folder: !name.contains('.') };
    Walk { words: words.into(), files: folders.into_iter().flat_map(|d| names.map(|n| file((d, n)))).collect(), done: false }
}

/// The Run box of somebody who has run a few things, and is typing the next one
fn ran(st: &mut State, typed: &str) {
    let entry = |name: &str| smooth_core::run::Entry { name: name.into(), folder: !name.contains('.'), hidden: false };
    st.run = RunBox {
        before: ["cmd", "notepad", "control", r"C:\Users\Public", "ms-settings:display", "shell:startup", "example.com"].map(String::from).to_vec(),
        typed: typed.into(),
        folder: (String::new(), ["PerfLogs", "Program Files", "Program Files (x86)", "Users", "Windows", "Packing list.txt"].map(entry).to_vec()),
        ..Default::default()
    };
    st.drafts.insert(Field::Run, TextBox::new(typed));
    st.field = Some(Field::Run);
    crate::run::offer(st);
}
/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, full) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        lighten(p, &st, &what);
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                        if let Some(h) = &out.hand {
                            cards(p, &st, h, false);
                        }
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, begins(&out, a, h), a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, s, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let hand = out.hand.as_ref();
            let shots = hand.iter().flat_map(|h| &h.cards).map(|c| (c.win, c.shot.offset(c.at.x, c.at.y)));
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r.h), "sprites": sprites,
                "ring": out.ring.or(hand.and_then(|h| h.ring)).map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().copied().chain(shots).map(|(h, r)| serde_json::json!({ "id": h, "at": four(r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Smooth updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 }));
    }
    p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
    p.stroke(r, radius, 1.0, st.pal.rim);
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        lighten(p, st, w);
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        for s in &out.sprites {
            draw_sprite(p, &st.pal, s, s.r);
            if let Some((b, r)) = s.badge.as_ref().zip(s.badge_at()) {
                draw_badge(p, b, r);
            }
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some(f) = &out.flash {
            p.inner(f.r, |p| p.shape(&f.shape, f.col));
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (_, r) in &out.thumbs {
            p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some(h) = &out.hand {
            cards(p, st, h, true);
            if let Some((r, q)) = h.ring {
                p.stroke(r, q, 2.0, st.pal.text);
            }
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            p.inner(rect(r.x, begins(&out, r, h), r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            p.unclip();
        }
    });
    out
}
/// The lighter part of a panel, cut as the glass would do it
fn lighten(p: &mut Painter, st: &State, w: &What) {
    let a = p.area();
    if let Some(g) = views::lighter(st, w, a) {
        p.clip(g);
        p.fill(a, views::radius(w, a.h), st.pal.card);
        p.unclip();
    }
}
/// how high a list is on its page, before anybody scrolls
fn begins(out: &Out, a: Rect, h: f32) -> f32 {
    if out.upwards {
        a.y.min(a.bottom() - h)
    } else {
        a.y
    }
}
/// The cards of the switcher, some with a made-up picture
fn cards(p: &mut Painter, st: &State, h: &Hand, pictured: bool) {
    for (i, c) in h.cards.iter().enumerate() {
        let k = if c.chosen { 1.0 } else { DIM };
        let pictured = pictured && !st.wins.iter().any(|w| w.hwnd == c.win && w.minimized);
        p.inner(c.at, |p| {
            if pictured {
                p.fill_gradient(c.shot, h.round, &[(0.0, rgb(0x2b3350).alpha(k)), (1.0, rgb(0x10131f).alpha(k))], false);
            }
            views::switcher::face(p, st, i, pictured, k);
        });
    }
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    let (w, h) = match list.first() {
        None => (1920.0, 130.0),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                for (i, r) in all {
                    let r = r.offset(0.0, h - ctx.h);
                    let what = What::Island(i);
                    glass(p, st, r, views::radius(&what, r.h));
                    view(p, st, ctx, &what, r);
                }
            }
            Some(x) => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(x, r.h));
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk, Island::ShowDesktop];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: "en", accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::new(dark, st.accent, st.cfg.look.tint);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    st.programs = os::run::programs();
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    // A red dot, the plainest badge there is.
    let round: Vec<u8> = (0..1024i32).flat_map(|i| if (i % 32 * 2 - 31).pow(2) + (i / 32 * 2 - 31).pow(2) < 900 { [60, 60, 230, 255] } else { [0; 4] }).collect();
    st.badges.insert(61, crate::ui::Badge::picture(32, 32, &round));
    st.numbers.insert(st.apps[1].id.to_lowercase(), "3".into());
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi {
        ssid: s.into(),
        signal,
        secure,
        wants: if secure { Wants::Password } else { Wants::Nothing },
        known,
        connected,
        ..Default::default()
    };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        scanning: false,
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        mobile: Some(smooth_core::mobile::Mobile { on: true, name: "Skyline".into(), kind: "5G", bars: 4, registered: true, connected: true, ..Default::default() }),
        airplane: Some(false),
        joining: None,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
    };
    let method = |lang, name: &str, tag: &str, language: &str| ime::Method { id: ime::Id { lang, ..Default::default() }, name: name.into(), tag: tag.into(), language: language.into() };
    st.input =
        ime::Input {
            methods: vec![method(0x411, "Microsoft IME", "ja-JP", "日本語"), method(0x409, "US", "en-US", "English")], current: Some(0), mode: Some(ime::Mode { open: true, conversion: 9 })
        };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    // A charger with 65 W, and one that also lets the computer choose the voltage
    let offers: Vec<_> = [0x0801_912C, 0x0002_D12C, 0x0003_C12C, 0x0004_B12C, 0x0006_4145, 0xC1A4_213C].map(Offer::read).into();
    st.charge.ports = vec![
        Port { partner: Partner::Host, takes: true, host: Some(false), plain: 0, contract: Contract::read(0x5305_1545, &offers), offers, pace: Some(Pace::Normal) },
        Port { partner: Partner::Device, host: Some(true), plain: 3000, ..Default::default() },
    ];
    st.charge.cells = vec![Cell {
        maker: "Acme".into(),
        model: "BT-53".into(),
        kind: "Li-ion".into(),
        designed: Some(53000),
        full: Some(49800),
        left: Some(38800),
        cycles: Some(212),
        millivolts: Some(12420),
        flow: Some(31500),
        temperature: Some(31.0),
        ..Default::default()
    }];
    let router = |model: &str, firmware: &str, version| Router { maker: "Acme".into(), model: model.into(), firmware: firmware.into(), version, ..Default::default() };
    let dock = Router { link: Link::read(4, 2), ..router("Dock 40", "41.2", Some((1, 0))) };
    let disk = Router { link: Link::read(4, 2), old: true, ..router("Speed Disk", "33.1", None) };
    st.thunderbolt.guarded = Some(true);
    st.thunderbolt.controllers = vec![Controller {
        chip: (0x8086, 0x9a1b),
        driver: "Microsoft 10.0.26100.1".into(),
        problem: 0,
        router: Some(Router { screens: Some((1, 2)), ..router("Laptop 14", "18.3", Some((1, 0))) }),
        devices: vec![Device { router: dock, ..Default::default() }, Device { router: disk, behind: Some(0), ..Default::default() }],
    }];
    // Two carriers of LTE, the second one with nothing to do, and one of 5G
    let main = Carrier {
        width: Some(20.0),
        pci: Some(214),
        cell: Some(812043 << 8 | 21),
        area: Some(10421),
        rssi: Some(-51.8),
        rsrp: Some(-80.6),
        rsrq: Some(-9.5),
        snr: Some(18.6),
        advance: Some(2),
        ..Carrier::lte(1300)
    };
    let second = Carrier { role: Role::Waiting, width: Some(10.0), pci: Some(214), rssi: Some(-63.4), rsrp: Some(-92.1), rsrq: Some(-12.4), ..Carrier::lte(2850) };
    let third = Carrier { role: Role::Active, pci: Some(500), rsrp: Some(-88.0), rsrq: Some(-11.0), snr: Some(14.5), ..Carrier::nr(633984) };
    st.cellular = smooth_core::cellular::Cellular {
        network: "001 01".into(),
        carriers: vec![main, second, third],
        addresses: ["192.0.2.17", "2001:db8:a4f1:c20a:5d3e:91b7:a64c:3f28"].map(|a| a.parse().unwrap()).into(),
        access_point: "internet".into(),
    };
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7, own: true }];
    st.light = Some(0.7);
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), claude: true, ..Default::default() };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.folders = vec![Folder::Explorer, Folder::Personal];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st
}
