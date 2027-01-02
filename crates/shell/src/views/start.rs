//! Start and search are one panel: typing turns the first into the second.
use crate::search::{glyph, note, purpose, walked};
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color};
use smooth_core::config::{AppsAs, StartAt, StartSize};
use smooth_core::dictionary::Meaning;
use smooth_core::folders::{shown, Folder};
use smooth_core::groups::{Entry, Group};
use smooth_core::i18n::{plural, tr};
use smooth_core::search::fold;
use smooth_core::start::{Pin, Tile};
use smooth_core::tools::{tool, Tool};
use smooth_core::{rect, Rect};
use std::collections::HashMap;
use std::rc::Rc;

const PAD: f32 = 18.0;
const TILE: f32 = 92.0;
const COLUMN: f32 = 604.0 / 6.0;
pub const ICON_SIZE: f32 = 40.0;
pub const FOLDER_RADIUS: f32 = 11.5;
const HEADER: f32 = 30.0;
const FOLDER_COLS: usize = 4;
/// results that are in view, and how high one is
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// a tool at the end of the search field
const TOOL: f32 = 35.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;
/// What stands above the recent files and all apps.
const HEADING: f32 = 34.0;
const FILE: f32 = 48.0;
/// a row in the list of all apps, and a heading above some of them
const APP: f32 = 36.0;
const HEAD: f32 = 32.0;
/// space around the apps of an open folder in the grid
const EDGE: f32 = 5.0;
/// the headings by themselves, to choose one: how many in a row, and how high
const LETTERS: usize = 10;
const LETTER: f32 = 44.0;
const AZ: &str = "A–Z";

/// How many apps are next to each other, how many rows of pins there are before one has to scroll, and how many of all apps.
fn shape(st: &State) -> (usize, usize, f32) {
    match st.cfg.search.start_size {
        StartSize::Small => (5, 2, 1.4),
        StartSize::Normal => (6, 3, 2.4),
        StartSize::Large => (8, 4, 3.4),
    }
}
/// How many pins are next to each other, in Start itself and in a folder.
pub fn cols(st: &State, folder: bool) -> usize {
    if folder {
        FOLDER_COLS
    } else {
        shape(st).0
    }
}
/// what stands beside the power button, from there outwards
pub fn folders(st: &State) -> Vec<Folder> {
    shown(st.cfg.search.beside.as_deref(), &st.folders)
}
/// sign and name of one of them
pub fn place(f: Folder) -> (char, &'static str) {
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
/// the heading that a typed letter leads to (all digits are under one, and some have a word before their letter, such as `拼音A`)
pub fn heading(st: &State, typed: char) -> Option<&str> {
    let typed = if typed.is_ascii_digit() { '#' } else { fold(typed) };
    let its = |h: &&str| h.chars().next_back().is_some_and(|c| fold(c) == typed);
    listed(st).iter().map(|g| g.heading.as_str()).filter(its).min_by_key(|h| h.chars().count())
}
fn is_open(st: &State, folder: &str) -> bool {
    matches!(&st.listing, Some(Listing::Folder(f)) if f == folder)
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
        Entry::Folder(name, apps) if is_open(st, name) => apps.len().div_ceil(cols(st, false)) as f32 * TILE + 4.0 * EDGE,
        _ => 0.0,
    }
}
/// height of all apps, or of the headings by themselves
fn height(st: &State) -> f32 {
    if st.listing == Some(Listing::Headings) {
        return listed(st).len().div_ceil(LETTERS) as f32 * LETTER;
    }
    let group = |g: &Group| match st.cfg.search.apps_as {
        AppsAs::List => g.entries.iter().map(|e| rows(st, e)).sum::<f32>(),
        AppsAs::Grid => g.entries.len().div_ceil(cols(st, false)) as f32 * TILE + g.entries.iter().map(|e| below(st, e)).sum::<f32>(),
    };
    listed(st).iter().map(|g| HEAD + group(g)).sum()
}
fn searching(st: &State) -> bool {
    !st.query(Field::Search).trim().is_empty()
}

/// Of the pins with their heading, up to that many rows of them.
fn pins_height(st: &State, most: usize) -> f32 {
    if !st.cfg.search.pinned {
        return 0.0;
    }
    let count = st.cfg.bar.start_pins.as_ref().map_or_else(|| st.pins().len(), |p| p.0.len());
    HEADER + count.div_ceil(cols(st, false)).clamp(1, most) as f32 * TILE
}
fn files_height(st: &State) -> f32 {
    match recent(st) {
        0 => 0.0,
        n => HEADING + n.div_ceil(2) as f32 * FILE,
    }
}
fn list_height(st: &State) -> f32 {
    let apps = if listed(st).is_empty() { 0.0 } else { HEADING + height(st) };
    pins_height(st, usize::MAX) + files_height(st) + apps
}
/// The first rows of pins, the recent files, and enough of all apps to see that there is more below.
fn shown_height(st: &State) -> f32 {
    let (_, pins, apps) = shape(st);
    pins_height(st, pins) + files_height(st) + if listed(st).is_empty() { 0.0 } else { HEADING + apps * TILE }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        // What a tool finds comes bit by bit
        let rows = if tool(&st.query(Field::Search)).is_some() { ROWS } else { st.results.len().min(ROWS) };
        let list = (rows as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    rest(st, ctx)
}
/// While nothing is looked for.
fn rest(st: &State, ctx: Ctx) -> (f32, f32) {
    let w = 2.0 * PAD + shape(st).0 as f32 * COLUMN;
    // In the middle of the screen it leaves the bar alone.
    let room = ctx.h - if st.cfg.search.start_at == StartAt::Middle { (2.0 * crate::layout::strip(st)).max(120.0) } else { 24.0 };
    (w.min(ctx.w - 24.0), (PAD + 48.0 + 12.0 + shown_height(st) + 10.0 + 40.0 + PAD).min(room))
}
/// Where it is in the middle of the screen. The field stays where it is when typing turns Start into search.
pub fn middle(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    let (m, top) = (crate::layout::middle(ctx, s), crate::layout::middle(ctx, rest(st, ctx)).y);
    rect(m.x, top.min(ctx.h - s.1 - 12.0).max(12.0), s.0, s.1)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    let now = tool(&st.query(Field::Search)).map(|t| t.0);
    ui.field_with(TOOL * Tool::ALL.len() as f32, top, Field::Search, tr("Search apps, files and the web"), Some(now.map_or(g::SEARCH, glyph)), 15.0);
    tools(ui, top.inset(8.0, 0.0), now);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    ui.out.body = Some((a, list_height(st)));

    // From the right. The first one behind a menu, so that no single click turns the computer off.
    let mut buttons = vec![(g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))), (g::LOCK, tr("Lock"), Act::Session(Session::Lock))];
    for f in folders(st) {
        let (gl, l) = place(f);
        buttons.push((gl, l, Act::Url(f.address().into())));
    }
    // The name gets what the buttons leave
    let me = foot.cut_left((foot.w - 40.0 * buttons.len() as f32).min(260.0));
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    let name = Some(st.cfg.general.name.trim()).filter(|n| !n.is_empty()).unwrap_or(&st.user);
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
    let text = ui.st.query(Field::Search);
    let words = tool(&text).map_or(text.trim(), |t| t.1);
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
/// Ask for the pictures on the first page, so that they are there when it is opened. Some more than can be seen are painted.
pub fn ahead(st: &State) {
    let first = |apps: &[String]| apps.iter().take(4).cloned().collect();
    let many = if st.cfg.search.apps_as == AppsAs::Grid { 5 * cols(st, false) } else { 16 };
    let below = listed(st).iter().flat_map(|g| &g.entries).take(many).flat_map(|e| match e {
        Entry::App(id) => vec![id.clone()],
        Entry::Folder(_, apps) => first(apps),
    });
    let pins = if st.cfg.search.pinned { st.start_pins().0 } else { vec![] };
    let pinned = pins.into_iter().flat_map(|p| match p {
        Pin::App(id) => vec![id],
        Pin::Folder(f) => first(&f.apps),
    });
    for id in pinned.chain(below) {
        st.app_icon(&id);
    }
}

fn app_icon(ui: &Ui, r: Rect, id: &str) {
    ui.picture(&IconRef::App(id.into()), r);
}

/// Centre incomplete rows and let a single row use slightly larger icons.
fn miniature(r: Rect, count: usize, i: usize) -> Rect {
    let size = if count <= 2 { 16.0 } else { 14.0 };
    let x = match (count, i) {
        (1, _) | (3, 2) => 0.0,
        (_, 0 | 2) => -8.0,
        _ => 8.0,
    };
    let y = if count <= 2 {
        0.0
    } else if i < 2 {
        -8.0
    } else {
        8.0
    };
    r.center(size, size).offset(x, y)
}

fn folder_icon<'a>(ui: &Ui, r: Rect, apps: impl Iterator<Item = &'a str> + Clone) {
    if !ui.p.sees(r.inset(-4.0, -4.0)) {
        return;
    }
    if ui.c.edge.is_some() {
        ui.plate(r, FOLDER_RADIUS, ui.c.card);
    }
    let (shadow, top, bottom, rim) = if ui.c.edge.is_some() {
        (0.0, Color::WHITE.alpha(0.0), Color::WHITE.alpha(0.0), 0.0)
    } else if ui.c.dark {
        (0.24, Color::WHITE.alpha(0.33), rgb(0xb9c9ec).alpha(0.18), 0.26)
    } else {
        (0.115, Color::WHITE.alpha(0.90), rgb(0xfafcff).alpha(0.46), 0.84)
    };
    for i in (0..5).rev() {
        let spread = i as f32 * 0.42;
        let shade = rgb(0x02091b).alpha(shadow * (5 - i) as f32 / 15.0);
        ui.p.fill(r.inset(-spread, -spread).offset(0.0, 1.35), FOLDER_RADIUS + spread, shade);
    }
    ui.p.fill_gradient(r, FOLDER_RADIUS, &[(0.0, top), (1.0, bottom)], false);
    ui.p.stroke(r, FOLDER_RADIUS, 0.9, Color::WHITE.alpha(rim));
    ui.p.stroke(r.inset(1.0, 1.0), FOLDER_RADIUS - 1.0, 0.5, Color::WHITE.alpha(0.08));
    let preview = apps.take(4);
    let count = preview.clone().count();
    for (i, id) in preview.enumerate() {
        app_icon(ui, miniature(r, count, i), id);
    }
}

pub fn drag_icon(ui: &Ui, tile: &Tile) {
    let r = ui.p.area().center(ICON_SIZE, ICON_SIZE);
    match tile {
        Tile::App(id) => app_icon(ui, r, id),
        Tile::Folder(id) => {
            if let Some(f) = ui.st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) {
                folder_icon(ui, r, f.apps.iter().map(String::as_str));
            }
        }
    }
}

pub fn folder_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let count = st.start_folder().map_or(0, |f| f.apps.len());
    let rows = count.div_ceil(FOLDER_COLS).clamp(1, 3);
    let height = 80.0 + TILE * rows as f32;
    (436.0, height.min(size(st, ctx).1 - 32.0))
}

pub fn folder(ui: &mut Ui) {
    let Some(f) = ui.st.start_folder() else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let header = a.cut_top(38.0);
    if ui.st.field == Some(Field::FolderName) {
        ui.field(header.inset(24.0, 0.0), Field::FolderName, tr("Folder name"), None, 16.0);
    } else {
        let width = (ui.p.measure(&f.name, 16.0, 600) + 32.0).clamp(72.0, header.w);
        let title = header.center(width, header.h);
        let s = ui.spot(title, &f.name, 12.0, Act::EditFolder(f.id));
        s.tip = Some(tr("Rename").into());
        ui.center(&f.name, title.inset(8.0, 0.0), 16.0, 600, ui.c.text);
    }
    a.cut_top(6.0);
    ui.out.body = Some((a, TILE * f.apps.len().div_ceil(FOLDER_COLS).max(1) as f32));
}

pub fn folder_body(ui: &mut Ui) {
    let Some(f) = ui.st.start_folder() else { return };
    let mut a = ui.p.area();
    grid(ui, &mut a, Some(f.id));
}

/// The icon inside the shortcut's clickable area, also the origin of a folder opening.
pub fn tile_icon(spot: Rect) -> Rect {
    rect(spot.cx() - ICON_SIZE / 2.0, spot.y + 12.0, ICON_SIZE, ICON_SIZE)
}

fn tile_name(ui: &Ui, r: Rect, name: &str) {
    ui.center(name, rect(r.x + 5.0, r.bottom() - 31.0, r.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

/// Draw both the static tiles and their individual layers during a drag.
pub fn paint_tile(ui: &Ui, r: Rect, tile: &Tile, group: Option<&str>) {
    let q = r.inset(4.0, 3.0);
    let icon = tile_icon(q);
    let pins = ui.st.cfg.bar.start_pins.as_ref();
    match (tile, group) {
        (Tile::App(id), None) => {
            app_icon(ui, icon, id);
            tile_name(ui, r, &ui.st.app_name(id));
        }
        (Tile::App(id), Some(held)) => {
            folder_icon(ui, icon, [id.as_str(), held].into_iter());
            let base = tr("New folder");
            let name = pins.map_or_else(|| base.to_owned(), |p| p.folder_name(base));
            tile_name(ui, r, &name);
        }
        (Tile::Folder(id), _) => {
            let Some(f) = pins.and_then(|p| p.folder(*id)) else { return };
            folder_icon(ui, icon, f.apps.iter().map(String::as_str).chain(group));
            tile_name(ui, r, &f.name);
        }
    }
    if group.is_some() {
        ui.p.stroke(q.inset(1.0, 1.0), 15.0, 2.0, ui.c.accent);
    }
}

fn grid(ui: &mut Ui, a: &mut Rect, folder: Option<u32>) {
    let st = ui.st;
    let cols = cols(st, folder.is_some());
    let drag = st.pin_drag.as_ref().filter(|d| d.folder == folder);
    let tiles = st.start_pins().tiles(folder).unwrap_or_default();
    if tiles.is_empty() && folder.is_none() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, ui.c.faint);
    }
    for row in tiles.chunks(cols) {
        for (i, r) in a.cut_top(TILE).columns(cols, 0.0).into_iter().enumerate() {
            ui.out.pin_cells.push(r);
            let Some(tile) = row.get(i) else { continue };
            if drag.is_some() {
                continue;
            }
            let q = r.inset(4.0, 3.0);
            let act = Act::StartTile(tile.clone());
            match tile {
                Tile::App(id) => {
                    ui.spot(q, &st.app_name(id), 16.0, act).alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
                }
                Tile::Folder(id) => {
                    let Some(f) = st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) else { continue };
                    let s = ui.spot(q, &f.name, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::StartFolder(*id)));
                    s.detail = tr("Folder").into();
                    s.tip = Some(f.name.clone());
                }
            }
            paint_tile(ui, r, tile, None);
        }
    }
    if let Some(d) = drag {
        if let Some(r) = ui.out.pin_cells.get(d.gap).filter(|_| d.target == smooth_core::start::Target::Insert) {
            ui.chosen(r.inset(5.0, 4.0), 16.0, 0.13);
        }
    }
}

/// what the apps in the list are called, by their ids
type Names<'a> = HashMap<&'a str, &'a str>;

fn tile(ui: &mut Ui, r: Rect, id: &str, names: &Names) {
    let (q, name) = (r.inset(4.0, 3.0), names.get(id).copied().unwrap_or(id));
    ui.spot(q, name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    app_icon(ui, tile_icon(q), id);
    tile_name(ui, r, name);
}
/// the first apps in a folder are its picture
fn folder_picture(ui: &Ui, b: Rect, apps: &[String]) {
    ui.plate(b, 0.27 * b.w, ui.c.track);
    for (n, id) in apps.iter().take(4).enumerate() {
        let (x, y) = (0.12 + (n % 2) as f32 * 0.4, 0.12 + (n / 2) as f32 * 0.4);
        app_icon(ui, rect(b.x + x * b.w, b.y + y * b.w, 0.36 * b.w, 0.36 * b.w), id);
    }
}
fn folder_tile(ui: &mut Ui, r: Rect, name: &str, apps: &[String]) {
    let (q, open) = (r.inset(4.0, 3.0), is_open(ui.st, name));
    if open {
        ui.plate(q, 16.0, ui.c.card);
    }
    ui.spot(q, name, 16.0, Act::List(Listing::Folder(name.into()))).role = Role::Toggle(open);
    folder_picture(ui, tile_icon(q), apps);
    tile_name(ui, r, name);
}
/// one app in the list
fn app(ui: &mut Ui, r: Rect, id: &str, names: &Names) {
    let (mut r, name) = (r.inset(2.0, 1.0), names.get(id).copied().unwrap_or(id));
    ui.spot(r, name, 12.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    r.cut_left(8.0);
    app_icon(ui, r.cut_left(28.0).center(26.0, 26.0), id);
    r.cut_left(10.0);
    ui.text(name, r, 13.0, 400, ui.c.text);
}
fn app_folder(ui: &mut Ui, r: Rect, name: &str, apps: &[String]) {
    let (c, open) = (ui.c, is_open(ui.st, name));
    let mut r = r.inset(2.0, 1.0);
    ui.spot(r, name, 12.0, Act::List(Listing::Folder(name.into()))).role = Role::Toggle(open);
    r.cut_left(8.0);
    folder_picture(ui, r.cut_left(28.0).center(26.0, 26.0), apps);
    r.cut_left(10.0);
    ui.p.icon(if open { g::UP } else { g::DOWN }, r.cut_right(34.0), 11.0, c.dim);
    ui.text(name, r, 13.0, 400, c.text);
}
/// what stands under one heading, in rows
fn list(ui: &mut Ui, a: &mut Rect, entries: &[Entry], names: &Names) {
    for e in entries {
        let mut r = a.cut_top(rows(ui.st, e));
        match e {
            Entry::App(id) => app(ui, r, id, names),
            Entry::Folder(name, apps) => {
                let open = is_open(ui.st, name);
                if open {
                    ui.plate(r, 14.0, ui.c.card);
                    ui.out.open = Some(r);
                }
                app_folder(ui, r.cut_top(APP), name, apps);
                r.cut_left(36.0);
                for id in apps.iter().filter(|_| open) {
                    app(ui, r.cut_top(APP), id, names);
                }
            }
        }
    }
}
/// the same as tiles, with a card for the apps of an open folder below its row
fn tiles(ui: &mut Ui, a: &mut Rect, entries: &[Entry], names: &Names) {
    let cols = cols(ui.st, false);
    for row in entries.chunks(cols) {
        let mut open = None;
        for (e, r) in row.iter().zip(a.cut_top(TILE).columns(cols, 0.0)) {
            match e {
                Entry::App(id) => tile(ui, r, id, names),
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
        // It points at its folder. An outline would lie across that
        if ui.c.edge.is_none() {
            ui.p.shape(&[(from.cx() - 7.0, r.y), (from.cx(), r.y - 6.0), (from.cx() + 7.0, r.y)], ui.c.card);
        }
        r.cut_top(EDGE);
        for row in apps.chunks(cols) {
            for (id, r) in row.iter().zip(r.cut_top(TILE).columns(cols, 0.0)) {
                tile(ui, r, id, names);
            }
        }
    }
}

pub fn body(ui: &mut Ui) {
    if searching(ui.st) {
        return rows_found(ui);
    }
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.cfg.search.pinned {
        ui.text(tr("Pinned"), a.cut_top(HEADER).inset(6.0, 0.0), 13.0, 600, c.dim);
        grid(ui, &mut a, None);
    }
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(HEADING).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(FILE).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if listed(st).is_empty() {
        return;
    }
    let (from, choosing) = (a, st.listing == Some(Listing::Headings));
    let mut top = a.cut_top(HEADING).inset(6.0, 0.0);
    let w = ui.p.measure(AZ, 12.0, 600) + 20.0;
    let az = top.cut_right(w).center(w, 24.0);
    let s = ui.spot(az, tr("Go to a letter"), 9.0, Act::List(Listing::Headings));
    (s.role, s.tip) = (Role::Toggle(choosing), Some(tr("Go to a letter").into()));
    ui.center(AZ, az, 12.0, 600, if choosing { c.accent } else { c.dim });
    if st.apps.iter().any(|a| !a.folder.is_empty()) {
        let (on, label) = (st.cfg.search.folders, tr("Folders of the Windows menu"));
        let b = top.cut_right(40.0).center(32.0, 32.0);
        ui.p.icon(g::FOLDER, b, 15.0, if on { c.accent } else { c.dim });
        let s = ui.spot(b, label, 16.0, Act::Set(Rc::new(|c| c.search.folders ^= true)));
        (s.role, s.tip) = (Role::Toggle(on), Some(label.into()));
    }
    ui.text(tr("All apps"), top, 13.0, 600, c.dim);
    if choosing {
        ui.out.open = Some(from);
        for row in listed(st).chunks(LETTERS) {
            for (g, r) in row.iter().zip(a.cut_top(LETTER).columns(LETTERS, 0.0)) {
                let r = r.inset(3.0, 2.0);
                // Windows has some that are whole words
                let fits = (r.w - 6.0) / ui.p.measure(&g.heading, 16.0, 600).max(1.0);
                ui.center(&g.heading, r, 16.0 * fits.min(1.0), 600, c.text);
                ui.spot(r, &g.heading, 12.0, Act::List(Listing::Heading(g.heading.clone())));
            }
        }
        return;
    }
    let names: Names = st.apps.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
    for g in listed(st) {
        if matches!(&st.listing, Some(Listing::Heading(h)) if *h == g.heading) {
            ui.out.open = Some(a);
        }
        // A letter stands above the middle of the pictures, anything longer begins with them
        let (as_grid, w) = (st.cfg.search.apps_as == AppsAs::Grid, ui.p.measure(&g.heading, 13.0, 600) + 18.0);
        let mut r = a.cut_top(HEAD);
        // As wide as an app, so that the arrow keys come by
        r = if as_grid { r.cut_left(w.max(a.w / cols(st, false) as f32)).inset(4.0, 1.0) } else { r.inset(2.0, 1.0) };
        ui.spot(r, &g.heading, 12.0, Act::List(Listing::Headings)).detail = tr("Go to a letter").into();
        ui.center(&g.heading, if as_grid { r } else { r.cut_left(w.max(44.0)) }, 13.0, 600, c.dim);
        if as_grid {
            tiles(ui, &mut a, &g.entries, &names);
        } else {
            list(ui, &mut a, &g.entries, &names);
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let text = st.query(Field::Search);
    let now = tool(&text);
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
        ui.plate(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let note = note(st);
    if st.results.is_empty() {
        let (gl, title, more) = note.unwrap_or_else(|| (g::SEARCH, tr("Nothing found").into(), st.query(Field::Search).into_owned()));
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
        ui.plate(rect(a.x, a.y + 1.0, 3.0, used), 1.5, c.track);
    }
    ui.p.unclip();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, Easel};
    use smooth_core::config::Config;
    use smooth_core::groups::grouped;
    use smooth_core::start::StartPins;

    fn state(cfg: Config) -> State {
        State::new(cfg, smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None })
    }
    /// apps that have their names as their ids, under their first letters
    fn under_letters(names: &[&str]) -> Vec<Group> {
        grouped(&names.iter().map(|n| (*n, *n, "")).collect::<Vec<_>>(), str::to_lowercase, |n| n[..1].into())
    }

    #[test]
    fn start_in_the_middle_keeps_its_field_in_place_and_off_the_bar() {
        let mut cfg = Config::default();
        cfg.search.start_at = StartAt::Middle;
        let mut st = state(cfg);
        st.taskbar_pins = (0..20).map(|i| i.to_string()).collect();
        for size in [StartSize::Small, StartSize::Normal, StartSize::Large] {
            st.cfg.search.start_size = size;
            for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (960.0, 540.0)] {
                let ctx = Ctx { apps: 0, monitor: 0, w, h };
                st.drafts.clear();
                let start = middle(&st, ctx, super::size(&st, ctx));
                st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("notes"));
                let search = middle(&st, ctx, super::size(&st, ctx));
                assert!(start.x >= 0.0 && start.right() <= w && start.bottom() <= h - 60.0, "{start:?} on {w}x{h}");
                assert!(search.bottom() <= h && search.y <= start.y, "{search:?} on {w}x{h}");
                assert!(h < 600.0 || search.y == start.y);
            }
        }
    }
    #[test]
    fn a_letter_leads_to_where_its_apps_are() {
        let easel = Easel::new();
        let mut st = state(Config::default());
        st.groups = under_letters(&["Alpha", "Beta", "Bravo", "Calc", "Delta", "Echo", "Fax", "Golf"]);
        let top = pins_height(&st, usize::MAX) + HEADING;
        let at = |st: &mut State, letter: char| {
            let h = heading(st, letter).unwrap().to_string();
            st.listing = Some(Listing::Heading(h));
            easel.draw(st, screen(1080.0), (604.0, list_height(st)), body).open.unwrap().y
        };
        st.cfg.search.apps_as = AppsAs::Grid;
        assert_eq!(at(&mut st, 'g'), top + 6.0 * (HEAD + TILE));
        st.cfg.search.apps_as = AppsAs::List;
        assert_eq!(at(&mut st, 'B'), top + HEAD + APP);
        assert_eq!(list_height(&st), top + 7.0 * HEAD + 8.0 * APP);
        st.listing = Some(Listing::Headings);
        assert_eq!(list_height(&st), top + LETTER);
        st.groups.remove(0);
        assert_eq!(at(&mut st, 'B'), top);
        (st.cfg.search.pinned, st.cfg.search.all_apps) = (false, false);
        assert_eq!(list_height(&st), 0.0);
    }
    #[test]
    fn typing_a_letter_finds_its_heading() {
        let mut st = state(Config::default());
        st.groups = ["#", "A", "Z", "拼音A", "拼音Y"].map(|h| Group { heading: h.into(), entries: vec![] }).into();
        assert_eq!(['a', 'Á', 'y', '#', '7', 'q'].map(|c| heading(&st, c)), [Some("A"), Some("A"), Some("拼音Y"), Some("#"), Some("#"), None]);
        st.cfg.search.all_apps = false;
        assert_eq!(heading(&st, 'a'), None);
    }
    #[test]
    fn what_is_drawn_is_as_high_as_the_page() {
        let easel = Easel::new();
        let mut st = state(Config::default());
        st.taskbar_pins = (0..9).map(|i| i.to_string()).collect();
        st.recent = (0..3).map(|i| (i.to_string(), i.to_string())).collect();
        let tools = Entry::Folder("Tools".into(), (0..9).map(|i| i.to_string()).collect());
        st.groups = vec![Group { heading: "T".into(), entries: vec![tools, Entry::App("last".into())] }];
        for size in [StartSize::Small, StartSize::Normal, StartSize::Large] {
            for apps_as in [AppsAs::List, AppsAs::Grid] {
                (st.cfg.search.start_size, st.cfg.search.apps_as) = (size, apps_as);
                for listing in [None, Some(Listing::Folder("Tools".into())), Some(Listing::Headings)] {
                    st.listing = listing;
                    let out = easel.draw(&st, screen(1080.0), (604.0, list_height(&st)), body);
                    let end = out.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max);
                    // What lies around the last one
                    let left = list_height(&st) - end;
                    assert!((0.0..=3.0 + 2.0 * EDGE).contains(&left), "{left} left with {size:?}, {apps_as:?}, {:?}", st.listing);
                }
            }
        }
    }

    #[test]
    fn folder_previews_centre_each_row_inside_the_tile() {
        let r = rect(31.5, 72.0, ICON_SIZE, ICON_SIZE);
        for count in 1..=4 {
            let icons: Vec<_> = (0..count).map(|i| miniature(r, count, i)).collect();
            for row in icons.chunks(2) {
                assert_eq!((row[0].x + row.last().unwrap().right()) / 2.0, r.cx());
                if row.len() == 2 {
                    assert!(row[0].right() <= row[1].x);
                }
            }
            assert_eq!((icons[0].y + icons.last().unwrap().bottom()) / 2.0, r.cy());
            if count > 2 {
                assert!(icons[0].bottom() < icons[2].y);
            }
        }
    }
    #[test]
    fn the_first_page_is_asked_for_before_it_opens() {
        let mut st = state(Config::default());
        let app = |n: usize| format!("app {n:02}");
        let folder = smooth_core::start::Folder { id: 1, name: "Games".into(), apps: (70..79).map(app).collect() };
        st.cfg.bar.start_pins = Some(StartPins(vec![Pin::App("pinned".into()), Pin::App(app(0)), Pin::Folder(folder)]));
        st.cfg.bar.icons.insert("pinned".into(), "own.png".into());
        let tools = Entry::Folder("Tools".into(), (1..9).map(app).collect());
        st.groups = vec![Group { heading: "A".into(), entries: vec![Entry::App(app(0)), tools] }, Group { heading: "B".into(), entries: (9..60).map(|n| Entry::App(app(n))).collect() }];
        ahead(&st);
        let mut wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
        wanted.sort();
        // Four in the picture of a folder, and only the beginning of the list. An app has its own icon until the chosen one is there
        assert_eq!(wanted, (0..5).chain(9..23).chain(70..74).map(app).chain(["own.png".into(), "pinned".into()]).collect::<Vec<_>>());
    }
    #[test]
    fn searching_is_active_during_ime_preedit() {
        let mut st = state(Config::default());
        assert!(!searching(&st));
        let mut box_ = smooth_core::edit::TextBox::default();
        box_.set_preedit("zalo", 4);
        st.drafts.insert(Field::Search, box_);
        assert!(searching(&st));
        st.drafts.get_mut(&Field::Search).unwrap().set_preedit("   ", 3);
        assert!(!searching(&st));
        st.drafts.get_mut(&Field::Search).unwrap().preedit = None;
        assert!(!searching(&st));
    }
}
