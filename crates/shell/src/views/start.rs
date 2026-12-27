//! Start and search are one panel: typing turns the first into the second.
use crate::search::{glyph, note, purpose, walked};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::AppsAs;
use smooth_core::dictionary::Meaning;
use smooth_core::folders::{shown, Folder};
use smooth_core::groups::{Entry, Group};
use smooth_core::i18n::{plural, tr};
use smooth_core::tools::{tool, Tool};
use smooth_core::{rect, Rect};
use std::rc::Rc;

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
/// a row in the list of all apps, and a heading above some of them
const APP: f32 = 36.0;
const HEAD: f32 = 32.0;
/// space around the apps of an open folder in the grid
const EDGE: f32 = 5.0;
/// the headings by themselves, to choose one: how many in a row, and how high
const LETTERS: usize = 10;
const LETTER: f32 = 44.0;
/// results that are in view, and how high one is
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// a tool at the end of the search field
const TOOL: f32 = 35.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// what stands beside the power button, from there outwards
pub fn folders(st: &State) -> Vec<Folder> {
    shown(st.cfg.search.folders.as_deref(), &st.folders)
}
pub fn folder(f: Folder) -> (char, &'static str) {
    match f {
        Folder::Settings => (g::SETTINGS, tr("Windows settings")),
        Folder::Explorer => (g::EXPLORER, tr("File Explorer")),
        Folder::Documents => (g::FILE, tr("Documents")),
        Folder::Downloads => (g::DOWNLOAD, tr("Downloads")),
        Folder::Music => (g::MUSIC, tr("Music")),
        Folder::Pictures => (g::PHOTO, tr("Pictures")),
        Folder::Videos => (g::VIDEO, tr("Videos")),
        Folder::Network => (g::MY_NETWORK, tr("Network")),
        Folder::Personal => (g::PERSONAL_FOLDER, tr("Personal folder")),
    }
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[Group] {
    if st.cfg.search.all_apps {
        &st.groups
    } else {
        &[]
    }
}
fn is_open(st: &State, folder: &str) -> bool {
    matches!(&st.unfolded, Some(Unfolded::Folder(f)) if f == folder)
}
/// height of one entry in the list, with what is open in it
fn rows(st: &State, e: &Entry) -> f32 {
    match e {
        Entry::Folder(name, apps) if is_open(st, name) => APP * (1 + apps.len()) as f32 + 6.0,
        _ => APP,
    }
}
/// height of what the grid has below an open folder
fn below(st: &State, e: &Entry) -> f32 {
    match e {
        Entry::Folder(name, apps) if is_open(st, name) => apps.len().div_ceil(COLS) as f32 * TILE + 4.0 * EDGE,
        _ => 0.0,
    }
}
/// height of all apps, or of the headings by themselves
fn height(st: &State) -> f32 {
    if st.unfolded == Some(Unfolded::Headings) {
        return listed(st).len().div_ceil(LETTERS) as f32 * LETTER;
    }
    let group = |g: &Group| match st.cfg.search.apps_as {
        AppsAs::List => g.entries.iter().map(|e| rows(st, e)).sum::<f32>(),
        AppsAs::Grid => g.entries.len().div_ceil(COLS) as f32 * TILE + g.entries.iter().map(|e| below(st, e)).sum::<f32>(),
    };
    listed(st).iter().map(|g| HEAD + group(g)).sum()
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        // What a tool finds comes bit by bit
        let rows = if tool(st.draft(Field::Search)).is_some() { ROWS } else { st.results.len().min(ROWS) };
        let list = (rows as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 3) as f32;
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + HEAD + 5.3 * APP };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    let now = tool(st.draft(Field::Search)).map(|t| t.0);
    ui.field_with(TOOL * Tool::ALL.len() as f32, top, Field::Search, tr("Search apps, files and the web"), Some(now.map_or(g::SEARCH, glyph)), 15.0);
    tools(ui, top.inset(8.0, 0.0), now);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = 30.0
        + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + height(st) };
    ui.out.body = Some((a, list));

    let mut buttons = vec![
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
    ];
    for f in folders(st) {
        let (gl, l) = folder(f);
        buttons.push((gl, l, Act::Url(f.address().into())));
    }

    // The name gets what the buttons leave
    let me = foot.cut_left((foot.w - 40.0 * buttons.len() as f32).min(260.0));
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    match st.user_picture.as_ref().and_then(|p| st.icon(p)) {
        Some(b) => ui.p.image(&b, pic, 15.0, 1.0),
        None => {
            ui.p.fill(pic, 15.0, c.accent);
            let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
            ui.center(&initial, pic, 13.5, 600, c.on_accent);
        }
    }
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in buttons {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
/// what can be done with the words instead of looking through everything (another click takes it back)
fn tools(ui: &mut Ui, mut r: Rect, now: Option<Tool>) {
    let text = ui.st.draft(Field::Search);
    let words = tool(text).map_or(text.trim(), |t| t.1);
    for (t, b) in Tool::ALL.into_iter().zip(r.cut_right(TOOL * Tool::ALL.len() as f32).columns(Tool::ALL.len(), 0.0)) {
        let (on, b, label) = (now == Some(t), b.center(32.0, 32.0), format!("{} ({})", purpose(t), t.key()));
        ui.p.icon(glyph(t), b, 15.0, if on { ui.c.accent } else { ui.c.dim });
        let s = ui.spot(b, &label, 16.0, Act::Search(if on { words.into() } else { t.with(words) }));
        (s.role, s.tip) = (Role::Toggle(on), Some(label));
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

/// the icon of an app may be one the user has chosen
fn key<'a>(st: &'a State, id: &'a str) -> &'a str {
    st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str())
}
fn icon(st: &State, id: &str) -> IconRef {
    IconRef::App(key(st, id).into())
}
/// Ask for the pictures on the first page, so that they are there when it is opened. Some more than can be seen are painted.
pub fn ahead(st: &State) {
    let many = if st.cfg.search.apps_as == AppsAs::Grid { 5 * COLS } else { 16 };
    let below = listed(st).iter().flat_map(|g| &g.entries).take(many).flat_map(|e| match e {
        Entry::App(id) => std::slice::from_ref(id),
        Entry::Folder(_, apps) => &apps[..apps.len().min(4)],
    });
    for id in pinned(st).iter().chain(below) {
        st.icon(key(st, id));
    }
}
fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    ui.picture(&icon(ui.st, id), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}
fn tiles(ui: &mut Ui, a: &mut Rect, ids: &[String]) {
    for row in ids.chunks(COLS) {
        for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, id);
        }
    }
}
/// the first apps in a folder are its picture
fn folder_picture(ui: &mut Ui, b: Rect, apps: &[String]) {
    ui.p.fill(b, 0.27 * b.w, ui.c.track);
    for (n, id) in apps.iter().take(4).enumerate() {
        let (x, y) = (0.12 + (n % 2) as f32 * 0.4, 0.12 + (n / 2) as f32 * 0.4);
        ui.picture(&icon(ui.st, id), rect(b.x + x * b.w, b.y + y * b.w, 0.36 * b.w, 0.36 * b.w));
    }
}
fn folder_tile(ui: &mut Ui, r: Rect, name: &str, apps: &[String]) {
    let (c, open) = (ui.c, is_open(ui.st, name));
    let q = r.inset(4.0, 3.0);
    if open {
        ui.p.fill(q, 16.0, c.card);
    }
    ui.spot(q, name, 16.0, Act::Unfold(Unfolded::Folder(name.into()))).role = Role::Toggle(open);
    folder_picture(ui, rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0), apps);
    ui.center(name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, c.text);
}
/// one app in the list
fn app(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let mut r = r.inset(2.0, 1.0);
    ui.spot(r, &name, 12.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    r.cut_left(8.0);
    ui.picture(&icon(ui.st, id), r.cut_left(28.0).center(26.0, 26.0));
    r.cut_left(10.0);
    ui.text(&name, r, 13.0, 400, ui.c.text);
}
fn app_folder(ui: &mut Ui, r: Rect, name: &str, apps: &[String]) {
    let (c, open) = (ui.c, is_open(ui.st, name));
    let mut r = r.inset(2.0, 1.0);
    ui.spot(r, name, 12.0, Act::Unfold(Unfolded::Folder(name.into()))).role = Role::Toggle(open);
    r.cut_left(8.0);
    folder_picture(ui, r.cut_left(28.0).center(26.0, 26.0), apps);
    r.cut_left(10.0);
    ui.p.icon(if open { g::UP } else { g::DOWN }, r.cut_right(34.0), 11.0, c.dim);
    ui.text(name, r, 13.0, 400, c.text);
}
/// what stands under one heading, in rows
fn list(ui: &mut Ui, a: &mut Rect, entries: &[Entry]) {
    for e in entries {
        let mut r = a.cut_top(rows(ui.st, e));
        match e {
            Entry::App(id) => app(ui, r, id),
            Entry::Folder(name, apps) => {
                let open = is_open(ui.st, name);
                if open {
                    ui.p.fill(r, 14.0, ui.c.card);
                    ui.out.open = Some(r);
                }
                app_folder(ui, r.cut_top(APP), name, apps);
                r.cut_left(36.0);
                for id in apps.iter().filter(|_| open) {
                    app(ui, r.cut_top(APP), id);
                }
            }
        }
    }
}
/// the same as tiles, with a card for the apps of an open folder below its row
fn grid(ui: &mut Ui, a: &mut Rect, entries: &[Entry]) {
    for row in entries.chunks(COLS) {
        let mut open = None;
        for (e, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            match e {
                Entry::App(id) => tile(ui, r, id),
                Entry::Folder(name, apps) => {
                    folder_tile(ui, r, name, apps);
                    open = open.or(is_open(ui.st, name).then_some((r, e, apps)));
                }
            }
        }
        let Some((from, e, apps)) = open else { continue };
        let mut r = a.cut_top(below(ui.st, e)).inset(0.0, EDGE);
        ui.out.open = Some(rect(r.x, from.y, r.w, r.bottom() - from.y));
        ui.card(r);
        ui.p.shape(&[(from.cx() - 7.0, r.y), (from.cx(), r.y - 6.0), (from.cx() + 7.0, r.y)], ui.c.card);
        r.cut_top(EDGE);
        tiles(ui, &mut r, apps);
    }
}

pub fn body(ui: &mut Ui) {
    if searching(ui.st) {
        return rows_found(ui);
    }
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    tiles(ui, &mut a, &pins);
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    let from = a;
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        let mut head = a.cut_top(34.0);
        if st.apps.iter().any(|a| !a.folder.is_empty()) {
            let (on, label) = (st.cfg.search.app_folders, tr("Keep apps in their folders"));
            let b = head.cut_right(40.0).center(32.0, 32.0);
            ui.p.icon(g::FOLDER, b, 15.0, if on { c.accent } else { c.dim });
            let s = ui.spot(b, label, 16.0, Act::Set(Rc::new(|c| c.search.app_folders ^= true)));
            (s.role, s.tip) = (Role::Toggle(on), Some(label.into()));
        }
        ui.text(tr("All apps"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    if st.unfolded == Some(Unfolded::Headings) {
        ui.out.open = Some(from);
        for row in listed(st).chunks(LETTERS) {
            for (g, r) in row.iter().zip(a.cut_top(LETTER).columns(LETTERS, 0.0)) {
                let r = r.inset(3.0, 2.0);
                // Windows has some that are whole words
                let fits = (r.w - 6.0) / ui.p.measure(&g.heading, 16.0, 600).max(1.0);
                ui.center(&g.heading, r, 16.0 * fits.min(1.0), 600, c.text);
                ui.spot(r, &g.heading, 12.0, Act::Unfold(Unfolded::Heading(g.heading.clone())));
            }
        }
        return;
    }
    for g in listed(st) {
        if matches!(&st.unfolded, Some(Unfolded::Heading(h)) if *h == g.heading) {
            ui.out.open = Some(a);
        }
        // A letter stands above the middle of the pictures, anything longer begins with them
        let (as_grid, w) = (st.cfg.search.apps_as == AppsAs::Grid, ui.p.measure(&g.heading, 13.0, 600) + 18.0);
        let mut r = a.cut_top(HEAD);
        // As wide as an app, so that the arrow keys come by
        r = if as_grid { r.cut_left(w.max(a.w / COLS as f32)).inset(4.0, 1.0) } else { r.inset(2.0, 1.0) };
        ui.spot(r, &g.heading, 12.0, Act::Unfold(Unfolded::Headings));
        ui.center(&g.heading, if as_grid { r } else { r.cut_left(w.max(44.0)) }, 13.0, 600, c.dim);
        if as_grid {
            grid(ui, &mut a, &g.entries);
        } else {
            list(ui, &mut a, &g.entries);
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let now = tool(st.draft(Field::Search));
    let mut foot = a.cut_bottom(20.0);
    let aside = match now {
        Some((Tool::Dictionary, _)) if st.results.iter().any(|h| h.meaning.is_some()) => "Wiktionary, CC BY-SA 4.0".into(),
        Some((Tool::Files, words)) if words.is_empty() || st.results.is_empty() => String::new(),
        Some((Tool::Files, words)) if walked(st, words) => plural(st.results.len() as u64, "item", "items"),
        Some((Tool::Files, _)) => tr("Still looking…").into(),
        _ => String::new(),
    };
    let w = ui.p.measure(&aside, 11.5, 400) + 4.0;
    ui.right(&aside, foot.cut_right(w), 11.5, 400, c.faint);
    let open = match st.results.get(st.selected).map(|h| &h.act) {
        // The path of a file leads to its folder
        Some(Act::Reveal(_)) => tr("Show in folder"),
        Some(Act::Copy(_)) => tr("Copy"),
        _ => tr("Open"),
    };
    let mut keys = vec![("Enter", open), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))];
    // Not all of them are of use to a tool
    keys.retain(|k| now.is_none() || k.0 == "Esc" || !st.results.is_empty() && k.0 != "Ctrl + Enter");
    for (key, what) in keys {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let note = note(st);
    if st.results.is_empty() {
        let (gl, title, more) = note.unwrap_or((g::SEARCH, tr("Nothing found").into(), st.draft(Field::Search).into()));
        return ui.empty(a, gl, &title, &more);
    }
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(12.0);
    let list = st.results.len() as f32 * ROW;
    ui.out.body = Some((a, list));
    if let Some((gl, title, more)) = note {
        a.cut_top(list);
        ui.empty(a, gl, &title, &more);
    }
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    if let Some(m) = &h.meaning {
        return entry(ui, side, m, h);
    }
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, open, Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
fn rows_found(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let mut number = 0;
    for (i, h) in st.results.iter().enumerate() {
        // Meanings are counted anew for every part of speech
        number = if i > 0 && st.results[i - 1].sub == h.sub { number + 1 } else { 1 };
        let q = a.cut_top(ROW).inset(2.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &h.label(), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        if !ui.p.sees(q) {
            continue;
        }
        let mut r = q.inset(8.0, 0.0);
        let pic = r.cut_left(30.0);
        r.cut_left(12.0);
        let weight = match h.meaning {
            Some(_) => {
                ui.center(&number.to_string(), pic, 13.5, 600, c.dim);
                400
            }
            None => {
                ui.picture(&h.icon, pic.center(28.0, 28.0));
                600
            }
        };
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, weight, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, weight, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
}
/// a word from the dictionary with the whole of one meaning
fn entry(ui: &mut Ui, mut a: Rect, m: &Meaning, h: &Hit) {
    let c = ui.c;
    let mut foot = a.cut_bottom(36.0);
    for (gl, l, act) in &h.more {
        ui.icon_button(foot.cut_right(36.0).center(34.0, 34.0), *gl, l, act.clone()).tip = Some(l.to_string());
        foot.cut_right(6.0);
    }
    // A form leads to its word
    let (gl, l) = if m.form_of.is_empty() { (None, tr("Open in the browser")) } else { (Some(g::BOOK), m.form_of.as_str()) };
    ui.button(foot, gl, l, Kind::Primary, Act::Result(ui.st.selected));
    a.cut_bottom(12.0);
    ui.text(&m.word, a.cut_top(26.0), 19.0, 600, c.text);
    ui.text(&format!("{} · {}", m.kind, m.language), a.cut_top(20.0), 12.0, 400, c.dim);
    a.cut_top(10.0);
    ui.p.clip(a);
    let used = ui.para(&m.text, a, 14.0, c.text);
    a.cut_top(used + 10.0);
    if !m.example.is_empty() && a.h > 16.0 {
        let q = rect(a.x + 11.0, a.y, a.w - 11.0, a.h);
        let used = ui.para(&m.example, q, 12.5, c.dim);
        ui.p.fill(rect(a.x, a.y + 1.0, 3.0, used), 1.5, c.track);
    }
    ui.p.unclip();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_page_is_asked_for_before_it_opens() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let app = |n: usize| format!("app {n:02}");
        st.cfg.search.all_apps = true;
        st.cfg.bar.start_pins = Some(vec!["pinned".into(), app(0)]);
        st.cfg.bar.icons.insert("pinned".into(), "own.png".into());
        let tools = Entry::Folder("Tools".into(), (1..9).map(app).collect());
        st.groups = vec![Group { heading: "A".into(), entries: vec![Entry::App(app(0)), tools] }, Group { heading: "B".into(), entries: (9..60).map(|n| Entry::App(app(n))).collect() }];
        ahead(&st);
        let mut wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
        wanted.sort();
        // Four in the picture of the folder, and only the beginning of the list
        assert_eq!(wanted, (0..5).chain(9..23).map(app).chain(["own.png".into()]).collect::<Vec<_>>());
    }
}
