//! Quick settings: what the status island grows into.
use super::bar::{battery_color, charged, device_color, device_glyph, net_glyph, net_name, percent, signal_glyph, volume_glyph, BATTERY};
use super::details;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Theme, Tile};
use smooth_core::hotspot::{Band, Flaw, Obstacle};
use smooth_core::i18n::{comma, pair, plural, tr};
use smooth_core::ime::Method;
use smooth_core::mobile::Mobile;
use smooth_core::qr::Code;
use smooth_core::{rect, Rect};
use smooth_platform::drives::Drive;
use smooth_platform::net::{Bluetooth, Net, Tether, Tethering, Wants, Wifi};
use smooth_platform::power::{Battery, Mode};
use smooth_platform::vpn;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;
const INPUT_H: f32 = 52.0;
/// around the list of Win+Space
const EDGE: f32 = 8.0;
/// how high the card with the code of the hotspot is
const CODE: f32 = 204.0;
/// Where Windows has its Bluetooth devices, and pairs new ones.
const DEVICES: &str = "ms-settings:bluetooth";

/// The icons in the quick settings themselves.
fn tray(st: &State) -> Vec<usize> {
    if st.cfg.bar.tray_arrow {
        vec![]
    } else {
        st.tray_icons()
    }
}
/// All that can be pinned, and last those that are hidden.
fn every_tray(st: &State) -> Vec<usize> {
    let hidden = |i: &usize| st.tray[*i].available() && st.cfg.bar.tray_hidden.contains(&st.tray[*i].pin_key);
    st.tray_icons().into_iter().chain((0..st.tray.len()).filter(hidden)).collect()
}

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn toggle_hidden(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_hidden(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let (tip, key) = (tray_label(ui.st, i), ui.st.tray[i].pin_key.clone());
    if ui.st.tray_drag.as_ref().is_some_and(|d| d.key == key) {
        // It hangs on the pointer, and this is where it would go.
        ui.p.fill(q.center(26.0, 26.0), 9.0, ui.c.track);
    } else {
        ui.picture(&IconRef::File(format!("tray:{i}")), q.center(16.0, 16.0));
    }
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    s.drag = Some(key);
}
fn tray_rows(ui: &mut Ui, a: &mut Rect, icons: &[usize], cols: usize) {
    for row in icons.chunks(cols) {
        for (i, r) in row.iter().zip(a.cut_top(42.0).columns(cols, 0.0)) {
            tray_icon(ui, *i, r.center(38.0, 38.0));
        }
    }
}
/// How many of `n` stand next to each other behind the arrow: one row, or a block that is wider than high with as few gaps as can be.
fn across(n: usize) -> usize {
    if n <= 5 {
        return n.max(1);
    }
    (3..=6usize).filter(|c| (2..*c).contains(&n.div_ceil(*c))).min_by_key(|c| (n.next_multiple_of(*c) - n, n.div_ceil(*c))).unwrap_or(6)
}
#[test]
fn icons_behind_the_arrow_take_no_more_room_than_they_need() {
    let shape = |n: usize| (across(n), n.div_ceil(across(n)));
    assert_eq!([0, 1, 5, 6, 7, 11, 16, 20, 40].map(shape), [(1, 0), (1, 1), (5, 1), (3, 2), (4, 2), (6, 2), (6, 3), (5, 4), (6, 7)]);
    assert!((6..25).all(|n| n % across(n) != 1), "none is alone in the last row");
}
pub fn tray_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = super::bar::other_tray(st, ctx).len().max(1);
    (across(n) as f32 * 42.0 + 14.0, n.div_ceil(across(n)) as f32 * 42.0 + 14.0)
}
pub fn tray_panel(ui: &mut Ui) {
    let icons = super::bar::other_tray(ui.st, ui.ctx);
    let mut a = ui.p.area().inset(7.0, 7.0);
    tray_rows(ui, &mut a, &icons, across(icons.len()));
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    let all = || st.screens.first().filter(|_| st.cfg.quick.all_screens);
    st.screens.iter().find(|s| s.monitor == ctx.monitor).or_else(all)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5, own: false });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3, own: true });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
    // Unless it is there for all of them.
    st.screens.pop();
    st.cfg.quick.all_screens = true;
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.5);
}

#[test]
fn one_click_does_not_cut_the_connection() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let net = |ssid: &str, connected| Wifi { ssid: ssid.into(), secure: true, known: connected, connected, ..Default::default() };
    let joining = |ssid: &str| Some(smooth_platform::net::Joining { ssid: ssid.into(), asks: false });
    let (home, other) = (net("home", true), net("other", false));
    assert!(matches!(click(&st, &home), Some(Act::Network(s)) if s == "home"));
    assert!(matches!(click(&st, &other), Some(Act::Connect(s, true)) if s == "other"));
    st.wifi_open = Some("home".into());
    assert!(opened(&st, &home) && !opened(&st, &other));
    st.net.joining = joining("other");
    assert!(click(&st, &other).is_none());

    // A password is hidden until somebody wants to see it, and nothing else ever is.
    assert!(st.masked(Field::WifiPassword) && !st.masked(Field::Search));
    st.wifi_show = true;
    assert!(!st.masked(Field::WifiPassword));

    // One that could not be joined can be forgotten, if there is something to forget.
    (st.net.joining, st.net.failed) = (None, Some("other".into()));
    assert!(!opened(&st, &other));
    let saved = Wifi { known: true, ..other };
    assert!(opened(&st, &saved));
    st.net.joining = joining("other");
    assert!(!opened(&st, &saved));
}

/// How tiles look and what they are called.
pub fn tile(t: Tile) -> (char, &'static str) {
    match t {
        Tile::Network => (g::WIFI[4], tr("Network")),
        Tile::Bluetooth => (g::BLUETOOTH, "Bluetooth"),
        Tile::Sound => (g::SPEAKER, tr("Sound")),
        Tile::Power => (g::SPEED, tr("Power")),
        Tile::Vpn => (g::VPN, "VPN"),
        Tile::Mobile => (g::SIGNAL[5], tr("Mobile data")),
        Tile::Input => (g::KEYBOARD, tr("Input method")),
        Tile::Quiet => (g::BELL, tr("Do not disturb")),
        Tile::Focus => (g::FOCUS, tr("Focus")),
        Tile::Theme => (g::BRUSH, tr("Theme")),
        Tile::Screenshot => (g::PICTURE, tr("Screenshot")),
        Tile::ColourPicker => (g::PICKER, tr("Colour picker")),
        Tile::NightLight => (g::NIGHT, tr("Night light")),
        Tile::DarkMode => (g::CONTRAST, tr("Dark mode")),
        Tile::Airplane => (g::AIRPLANE, tr("Airplane mode")),
        Tile::Hotspot => (g::HOTSPOT, tr("Hotspot")),
        Tile::BatterySaver => (g::LEAF, tr("Battery saver")),
        Tile::Microphones => (g::MIC_OFF, tr("Mute microphones")),
        Tile::Cast => (g::CAST, tr("Cast")),
        Tile::Project => (g::SCREEN, tr("Project")),
        Tile::Accessibility => (g::ACCESS, tr("Accessibility")),
    }
}
/// Where a right click leads: to the page Windows has for it, or else to the list of tiles.
fn page(t: Tile) -> Act {
    let page = match t {
        Tile::Network => "ms-settings:network",
        Tile::Bluetooth => DEVICES,
        Tile::Sound | Tile::Microphones => "ms-settings:sound",
        Tile::Power => "ms-settings:powersleep",
        Tile::Vpn => vpn::PAGE,
        Tile::Mobile => "ms-settings:network-cellular",
        Tile::Input => "ms-settings:regionlanguage",
        Tile::NightLight => "ms-settings:nightlight",
        Tile::DarkMode => "ms-settings:personalization-colors",
        Tile::Airplane => "ms-settings:network-airplanemode",
        Tile::Hotspot => smooth_platform::hotspot::PAGE,
        Tile::BatterySaver => "ms-settings:batterysaver",
        Tile::Project => "ms-settings:display",
        Tile::Accessibility => "ms-settings:easeofaccess",
        _ => return Act::Open(What::Settings(Page::Quick)),
    };
    Act::Url(page.into())
}
/// Whether this computer has any use for it.
pub fn useful(st: &State, t: Tile) -> bool {
    match t {
        Tile::BatterySaver => st.battery.is_some(),
        Tile::Mobile => st.net.mobile.is_some(),
        Tile::Input => st.input.matters(),
        Tile::Hotspot => shares(st),
        Tile::Airplane => st.net.airplane.is_some(),
        _ => true,
    }
}
/// can this computer be a hotspot?
fn shares(st: &State) -> bool {
    st.net.wifi.is_some() && st.hotspot.barred != Some(Obstacle::Hardware)
}
/// Those of one kind that are shown, in their order.
fn tiles(st: &State, wide: bool) -> Vec<Tile> {
    st.cfg.quick.tiles.iter().copied().filter(|t| t.wide() == wide && useful(st, *t)).collect()
}
const WIDE: (usize, f32) = (2, 62.0);
const SMALL: (usize, f32) = (4, 66.0);
/// What so many tiles take up, with the gap below them.
fn tiles_height(n: usize, (cols, h): (usize, f32)) -> f32 {
    match n.div_ceil(cols) {
        0 => 0.0,
        rows => rows as f32 * (h + 8.0) + 4.0,
    }
}
fn small_height(st: &State) -> f32 {
    let h = tiles_height(tiles(st, false).len(), SMALL);
    // The outputs or the mixer take their place, and have to fit into it.
    if st.drawer.is_some() {
        h.max(tiles_height(8, SMALL))
    } else {
        h
    }
}
/// Brightness and volume, each with the gap below it.
fn sliders_height(st: &State, ctx: Ctx) -> f32 {
    (1.0 + brightness(st, ctx).is_some() as u8 as f32) * 48.0
}
/// how many of the wide tiles stand above the sliders. On a low screen the others come first in the list below them
fn above(st: &State, ctx: Ctx) -> usize {
    let rest = PAD * 2.0 + sliders_height(st, ctx) + SMALL.1 + drives_height(st) + foot_height(st);
    let rows = ((ctx.h - 24.0 - rest - 4.0) / (WIDE.1 + 8.0)).max(0.0) as usize;
    tiles(st, true).len().min(rows * WIDE.0)
}
/// what the tiles below the sliders take up
fn lower_height(st: &State, ctx: Ctx) -> f32 {
    tiles_height(tiles(st, true).len() - above(st, ctx), WIDE) + small_height(st)
}

/// The drives that can be pulled out. With more of them there would be no room for the rest.
fn drives(st: &State) -> &[Drive] {
    let n = if st.cfg.quick.drives { st.drives.len().min(4) } else { 0 };
    &st.drives[..n]
}
fn drives_height(st: &State) -> f32 {
    drives(st).len() as f32 * 54.0
}
/// The icons in the background, and the last row.
fn foot_height(st: &State) -> f32 {
    match tray(st).len().div_ceil(TRAY_COLS) {
        0 => 36.0,
        rows => 28.0 + rows as f32 * 42.0 + 8.0 + 36.0,
    }
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => PAD * 2.0 + tiles_height(above(st, ctx), WIDE) + sliders_height(st, ctx) + lower_height(st, ctx) + drives_height(st) + foot_height(st),
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Vpn => (PAD * 2.0 + 48.0 + (st.net.vpns.len() as f32 * 48.0).max(150.0) + 46.0).min(440.0),
        Quick::Tray => (PAD * 2.0 + 48.0 + every_tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + output_height(st) + 44.0 + session_height(st)).min(620.0),
        Quick::Power => {
            let above = if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 };
            PAD * 2.0 + 48.0 + above + 28.0 + (st.plans.len() as f32 * 42.0).min(260.0) + 44.0
        }
        Quick::Battery => (PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + details::height(&details::battery(st)) + 46.0).min(720.0),
        Quick::Thunderbolt => (PAD * 2.0 + 48.0 + 76.0 + details::height(&details::thunderbolt(st)) + 46.0).min(720.0),
        Quick::Input => (PAD * 2.0 + 48.0 + if st.input.modes().is_some() { 52.0 } else { 0.0 } + st.input.methods.len() as f32 * INPUT_H + 46.0).min(500.0),
        Quick::Mobile => PAD * 2.0 + 48.0 + 78.0 + 46.0,
        Quick::Cellular => (PAD * 2.0 + 48.0 + 76.0 + details::height(&details::cellular(st))).min(760.0),
        Quick::Hotspot => (PAD * 2.0 + 48.0 + hotspot_height(st) + 46.0).min(760.0),
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = every_tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Vpn => {
            let mut a = a;
            head(ui, &mut a, "VPN", None);
            ui.button(a.cut_bottom(36.0), Some(g::SETTINGS), tr("Windows settings"), Kind::Normal, page(Tile::Vpn));
            a.cut_bottom(10.0);
            let n = ui.st.net.vpns.len();
            if n == 0 {
                ui.empty(a, g::VPN, tr("No VPN is set up"), "");
            } else {
                ui.out.body = Some((a, n as f32 * 48.0));
            }
        }
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + output_height(st) + 44.0 + session_height(st)));
        }
        Quick::Power => power(ui, a),
        Quick::Battery => charge(ui, a),
        Quick::Thunderbolt => thunderbolt(ui, a),
        Quick::Input => input(ui, a),
        Quick::Mobile => mobile(ui, a),
        Quick::Cellular => cellular(ui, a),
        Quick::Hotspot => hotspot(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    head_from(ui, a, title, switch, Quick::Main);
}
/// the same on a page that others lead to as well
fn head_from(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>, back: Quick) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(back)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, t: Tile, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    if on {
        ui.chosen(r, 17.0, 0.24);
    } else {
        ui.plate(r, 17.0, c.card);
    }
    // Some have nothing to switch and only lead further.
    let role = if matches!(act, Act::Open(_) | Act::Url(_)) { Role::Button } else { Role::Toggle(on) };
    let s = ui.spot(r, &pair(title, sub), 17.0, act);
    s.role = role;
    s.alt = page(t);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    let ink = if on { c.on_accent } else { c.text };
    if glyph.is_alphabetic() {
        // Letters stand for themselves, and the font of the glyphs has none
        ui.center(&glyph.to_string(), i, 15.0, 600, ink);
    } else {
        ui.p.icon(glyph, i, 16.0, ink);
    }
    a.cut_left(10.0);
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &pair(title, tr("more")), 17.0, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

fn small(ui: &mut Ui, r: Rect, t: Tile, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    let lit = on == Some(true);
    if lit {
        ui.p.fill(r, 15.0, c.accent);
    } else {
        ui.plate(r, 15.0, c.card);
    }
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    let name = rect(r.x + 2.0, r.bottom() - 25.0, r.w - 4.0, 16.0);
    // The same name as in the settings, or a shorter one where a language has no room for it.
    let short = if label == tr("Do not disturb") && ui.p.measure(label, 10.8, 400) > name.w { tr("Quiet") } else { label };
    // Some languages need a little more room. Smaller letters are a little wider in proportion.
    let size = (10.8 * (name.w - 1.0) / ui.p.measure(short, 10.8, 400)).clamp(9.6, 10.8);
    ui.center(short, name, size, 400, if lit { c.on_accent } else { c.dim });
    let s = ui.spot(r, label, 15.0, act);
    s.alt = page(t);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

/// what the modem is doing, in a few words
fn mobile_name(m: &Mobile) -> String {
    let network: Vec<_> = [m.name.as_str(), m.kind].into_iter().filter(|s| !s.is_empty()).collect();
    match m {
        Mobile { on: false, .. } => tr("Off").into(),
        Mobile { registered: false, .. } => tr("Not connected").into(),
        _ if network.is_empty() => tr("On").into(),
        _ => network.join(" · "),
    }
}

fn wide_tile(ui: &mut Ui, r: Rect, t: Tile) {
    let st = ui.st;
    let n = &st.net;
    let open = |q: Quick| Act::Open(What::Quick(q));
    match t {
        Tile::Network => {
            // The modem has a tile of its own, and as long as that is shown this one is about everything else
            let modem = n.mobile.as_ref().filter(|m| m.used);
            let connected = if modem.is_some() { !tiles(st, true).contains(&Tile::Mobile) } else { !n.name.is_empty() };
            // Wi-Fi can be connected while something else, such as a tunnel, leads out
            let beside = n.wifi_name.as_deref().filter(|w| !n.wireless && !w.is_empty());
            let (name, glyph) = match (beside, modem) {
                (Some(w), _) => (w, g::WIFI[n.bars.min(4) as usize]),
                _ if !connected => (tr("Not connected"), g::OFFLINE),
                (_, Some(m)) => (net_name(st), signal_glyph(m)),
                _ => (net_name(st), net_glyph(st)),
            };
            match n.wifi {
                Some(on) if n.wireless || beside.is_some() || !connected => {
                    wide(ui, r, t, if on { glyph } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(open(Quick::Wifi)))
                }
                w => {
                    let act = if w.is_some() { open(Quick::Wifi) } else { page(t) };
                    wide(ui, r, t, glyph, tr("Network"), name, n.online && connected, act, w.map(|_| open(Quick::Wifi)))
                }
            }
        }
        Tile::Bluetooth => {
            let on = n.bluetooth.unwrap_or(false);
            // Of several the one that needs charging first.
            let device = n.devices.iter().filter(|d| d.connected).min_by_key(|d| d.battery.unwrap_or(u8::MAX));
            let device = device.map(|d| d.battery.map_or(d.name.clone(), |v| format!("{} · {}", smooth_core::i18n::percent(v), d.name)));
            let sub = match &device {
                _ if n.bluetooth.is_none() => tr("Not available"),
                _ if !on => tr("Off"),
                Some(d) => d,
                None => tr("On"),
            };
            wide(ui, r, t, g::BLUETOOTH, "Bluetooth", sub, on, Act::Bluetooth(!on), n.bluetooth.map(|_| open(Quick::Bluetooth)));
        }
        Tile::Sound => {
            let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
            wide(ui, r, t, output_glyph(st), tr("Sound"), out.map_or(tr("No output"), |d| &d.name), !st.sound.muted && out.is_some(), Act::Mute, Some(open(Quick::Sound)));
        }
        Tile::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            wide(ui, r, t, if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, open(Quick::Power), Some(open(Quick::Power)));
        }
        Tile::Vpn => {
            let on = n.vpns.iter().find(|v| v.connected);
            let sub = match &n.dialing {
                Some((_, connect)) => under_way(*connect),
                None => on.map_or(tr("Not connected"), |v| &v.name),
            };
            wide(ui, r, t, g::VPN, "VPN", sub, on.is_some(), dial(st), Some(open(Quick::Vpn)));
        }
        Tile::Mobile => {
            if let Some(m) = &n.mobile {
                wide(ui, r, t, signal_glyph(m), tr("Mobile data"), &mobile_name(m), m.on, Act::Mobile(!m.on), Some(open(Quick::Mobile)));
            }
        }
        Tile::Input => {
            let sign = st.input.signs().1.and_then(|s| s.chars().next());
            let native = st.input.modes().is_some_and(|m| m[0].1);
            let name = st.input.method().map_or("", |m| &m.name);
            wide(ui, r, t, sign.unwrap_or(g::KEYBOARD), tr("Input method"), name, native, open(Quick::Input), Some(open(Quick::Input)));
        }
        Tile::Hotspot => {
            let on = st.hotspot.on;
            // The page tells what is in its way
            let act = if barred(st).is_some() { open(Quick::Hotspot) } else { Act::Hotspot(!on) };
            wide(ui, r, t, g::HOTSPOT, tr("Hotspot"), &hotspot_state(st), on, act, Some(open(Quick::Hotspot)));
        }
        _ => {}
    }
}

fn small_tile(ui: &mut Ui, r: Rect, t: Tile) {
    let (st, dark) = (ui.st, ui.c.dark);
    let (mut glyph, mut name) = tile(t);
    let (on, act) = match t {
        Tile::Quiet => (Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
        Tile::Focus => {
            let on = st.timer.as_ref().is_some_and(|t| t.focus);
            (Some(on), if on { Act::TimerStop } else { Act::Focus })
        }
        Tile::Theme => {
            name = if dark { tr("Dark") } else { tr("Light") };
            (Some(dark), Act::Set(Rc::new(move |c| c.look.theme = if dark { Theme::Light } else { Theme::Dark })))
        }
        Tile::Screenshot => (None, Act::Url("ms-screenclip:".into())),
        Tile::ColourPicker => (None, Act::ColorPicker),
        Tile::NightLight => (st.night, st.night.map_or(page(t), |on| Act::Night(!on))),
        Tile::DarkMode => (Some(st.all_dark), Act::AllDark(!st.all_dark)),
        Tile::Airplane => (st.net.airplane, st.net.airplane.map_or(page(t), |on| Act::Airplane(!on))),
        // Windows lets nobody else switch it.
        Tile::BatterySaver => (st.battery.map(|b| b.saver), page(t)),
        Tile::Microphones => {
            let quiet = st.sound.quiet == Some(true);
            (glyph, name) = if quiet { (g::MIC_OFF, tr("Muted")) } else { (g::MIC, tr("Microphone")) };
            (st.sound.quiet, st.sound.quiet.map_or(page(t), |on| Act::Quiet(!on)))
        }
        Tile::Cast => (None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
        Tile::Project => (None, Act::Url(smooth_platform::util::system("DisplaySwitch.exe"))),
        Tile::Accessibility => (None, page(t)),
        _ => return,
    };
    small(ui, r, t, glyph, name, on, act);
}

fn wide_tiles(ui: &mut Ui, mut a: Rect, all: &[Tile]) {
    for row in all.chunks(WIDE.0) {
        // One without a neighbour has the row for itself.
        for (t, r) in row.iter().zip(a.cut_top(WIDE.1).columns(row.len(), 8.0)) {
            wide_tile(ui, r, *t);
        }
        a.cut_top(8.0);
    }
}

fn small_tiles(ui: &mut Ui, mut a: Rect) {
    for row in tiles(ui.st, false).chunks(SMALL.0) {
        for (t, r) in row.iter().zip(a.cut_top(SMALL.1).columns(SMALL.0, 8.0)) {
            small_tile(ui, r, *t);
        }
        a.cut_top(8.0);
    }
}
/// what is below the sliders
fn lower_tiles(ui: &mut Ui, mut a: Rect) {
    let all = tiles(ui.st, true);
    let left = &all[above(ui.st, ui.ctx)..];
    wide_tiles(ui, a.cut_top(tiles_height(left.len(), WIDE)), left);
    small_tiles(ui, a);
}

/// What a slider is set to, at its end. The filled part may reach into the text, which changes its colour there.
fn level(ui: &mut Ui, r: Rect, v: f32, text: &str) {
    if !ui.st.cfg.quick.percent {
        return;
    }
    let (mut rest, c) = (r, ui.c);
    let full = rest.cut_left(r.h + (r.w - r.h) * v.clamp(0.0, 1.0));
    for (part, ink) in [(full, c.on_accent), (rest, c.text)] {
        ui.p.clip(part);
        ui.right(text, r.inset(14.0, 0.0), 12.5, 600, ink);
        ui.p.unclip();
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = tiles(st, true);
    let all = &all[..above(st, ui.ctx)];
    wide_tiles(ui, a.cut_top(tiles_height(all.len(), WIDE)), all);
    if let Some(s) = brightness(st, ui.ctx) {
        let r = a.cut_top(38.0);
        ui.slider(r, s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        level(ui, r, s.level, &percent(s.level));
        a.cut_top(10.0);
    }
    let mut volume = a.cut_top(38.0);
    let buttons = volume.cut_right(2.0 * 38.0).columns(2, 0.0);
    volume.cut_right(6.0);
    let loud = if st.sound.muted { 0.0 } else { st.sound.volume };
    ui.slider(volume, loud, Some(volume_glyph(st)), tr("Volume"), Slide::Volume).alt = Act::Open(What::Quick(Quick::Sound));
    level(ui, volume, loud, &if st.sound.muted { tr("Muted").to_string() } else { percent(loud) });
    a.cut_top(10.0);

    let mut list = None;
    for (r, d) in buttons.into_iter().zip([Drawer::Outputs, Drawer::Mixer]) {
        let open = st.drawer == Some(d);
        let (glyph, label, height) = match d {
            Drawer::Outputs => (output_glyph(st), tr("Play through"), output_height(st)),
            Drawer::Mixer => (if open { g::UP } else { g::DOWN }, tr("Volume mixer"), session_height(st)),
        };
        ui.p.icon(glyph, r, 15.0, if open { c.accent } else { c.dim });
        let toggle = ui.spot(r, label, 19.0, Act::Drawer(d));
        toggle.role = Role::Toggle(open);
        toggle.tip = Some(label.into());
        if open {
            list = Some((label, height));
        }
    }

    // Use the tile area so the volume control and the tray stay under the pointer.
    let all = lower_height(st, ui.ctx);
    let mut area = a.cut_top(all.min((a.h - drives_height(st) - foot_height(st)).max(SMALL.1)));
    if let Some((label, height)) = list {
        ui.text(label, area.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        area.cut_bottom(12.0);
        ui.out.body = Some((area, height));
    } else if area.h < all - 1.0 {
        // A low screen has no room for all of them at once.
        area.cut_bottom(8.0);
        ui.out.body = Some((area, all - 12.0));
    } else {
        lower_tiles(ui, area);
    }
    for d in drives(st) {
        drive(ui, a.cut_top(46.0), d);
        a.cut_top(8.0);
    }
    let icons = tray(st);
    if !icons.is_empty() {
        let mut heading = a.cut_top(28.0).inset(4.0, 0.0);
        let label = tr("Pin icons");
        let width = ui.p.measure(label, 13.0, 600) + 40.0;
        ui.button(heading.cut_right(width), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
        ui.text(tr("In the background"), heading, 12.5, 600, c.dim);
        tray_rows(ui, &mut a, &icons, TRAY_COLS);
        a.cut_top(8.0);
    }
    let mut foot = a.cut_top(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    if !tiles(st, false).contains(&Tile::Accessibility) {
        let (glyph, name) = tile(Tile::Accessibility);
        ui.icon_button(foot.cut_right(36.0), glyph, name, page(Tile::Accessibility));
    }
    if st.cfg.quick.thunderbolt && !st.thunderbolt.controllers.is_empty() {
        let (state, tone) = details::connected(st);
        let r = foot.cut_right(36.0);
        bolt(ui.p, r, 15.0, thunder_ink(c, tone));
        let label = pair(details::family(st), state);
        ui.spot(r, &label, r.h / 2.0, Act::Open(What::Quick(Quick::Thunderbolt))).tip = Some(label.clone());
    }
    if let Some(b) = &st.battery {
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::i18n::span(m as i64 * 60))).unwrap_or_default();
        let text = smooth_core::i18n::percent(b.percent) + &left;
        let mut now = foot.cut_left(BATTERY.0 + 6.0 + ui.p.measure(&text, 12.5, 400) + 2.0);
        ui.spot(rect(now.x - 10.0, now.y, now.w + 20.0, now.h), &(tr("Battery").to_string() + comma() + &text), now.h / 2.0, Act::Open(What::Quick(Quick::Battery)));
        super::bar::battery(ui, b, now.cut_left(BATTERY.0));
        now.cut_left(6.0);
        ui.text(&text, now, 12.5, 400, c.dim);
        foot.cut_left(14.0);
    }
    if let Some(m) = st.in_use.microphone.first().filter(|_| foot.w >= 20.0) {
        let place = foot;
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        let name = st.app_name(m);
        let whole = tr("{} is listening").replace("{}", &name);
        // Next to the battery there is often only room for the name, or not even for that.
        let fits = ui.p.measure(&whole, 12.5, 400) <= foot.w;
        if fits || foot.w > 24.0 {
            ui.text(if fits { &whole } else { &name }, foot, 12.5, 400, c.dim);
        }
        let s = ui.spot(place, &whole, 0.0, Act::None);
        (s.role, s.glow, s.tip) = (Role::Text, None, (!fits).then(|| whole.clone()));
    }
}

/// sign of Thunderbolt, which Windows' icons do not have: a bolt with an arrow at its end (in parts of its height)
fn bolt(p: &Painter, r: Rect, size: f32, col: Color) {
    const BOLT: [(f32, f32); 4] = [(0.25, -0.48), (-0.27, -0.02), (0.23, -0.02), (-0.23, 0.47)];
    const TIP: [(f32, f32); 3] = [(-0.23, 0.16), (-0.23, 0.47), (0.08, 0.47)];
    // It looks the same in every language
    let across = if p.mirrored() { -size } else { size };
    let at = |(x, y): (f32, f32)| (r.cx() + x * across, r.cy() + y * size);
    let width = size * 0.08;
    p.line(&BOLT.map(at), width, col);
    p.line(&TIP.map(at), width, col);
}
fn thunder_ink(c: Palette, tone: details::Tone) -> Color {
    match tone {
        details::Tone::Plain => c.accent,
        details::Tone::Faint => c.dim,
        details::Tone::Warn => c.warn,
    }
}

/// A click opens it, the button lets go of it.
fn drive(ui: &mut Ui, r: Rect, d: &Drive) {
    let c = ui.c;
    let (name, going) = (d.name(), ui.st.ejecting.contains(&d.number));
    let free = || d.free().map(|n| tr("{} free").replace("{}", &bytes(n))).unwrap_or_default();
    let sub = if going { tr("Ejecting…").into() } else { free() };
    ui.card(r);
    let mut q = r.inset(14.0, 0.0);
    ui.p.icon(g::USB, q.cut_left(20.0), 16.0, c.text);
    q.cut_left(12.0);
    let label = tr("Eject");
    let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 24.0);
    let b = b.center(b.w, 28.0);
    q.cut_right(8.0);
    ui.text(&name, if sub.is_empty() { q } else { rect(q.x, q.y + 5.0, q.w, 19.0) }, 13.0, 600, c.text);
    ui.text(&sub, rect(q.x, q.y + 23.0, q.w, 16.0), 11.5, 400, c.dim);
    if let Some(first) = d.disks.first().filter(|_| !going) {
        ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", first.letter))).detail = sub;
        ui.plate(b, 10.0, c.track);
        ui.center(label, b, 12.0, 600, c.text);
        ui.spot(b, &pair(label, name), 10.0, Act::Eject(d.number));
    }
}

/// What the battery is doing, in words.
pub fn battery(b: &Battery) -> String {
    if b.charging {
        tr("Charging").to_string()
    } else if b.plugged {
        tr("Plugged in").to_string()
    } else {
        b.minutes.map_or(tr("On battery").to_string(), |m| tr("{} left").replace("{}", &smooth_core::i18n::span(m as i64 * 60)))
    }
}

/// the list of Windows, where it asks what it has to know about a network
const WINDOWS_LIST: &str = "ms-availablenetworks:";
fn joining(st: &State, w: &Wifi) -> bool {
    st.net.joining.as_ref().is_some_and(|j| j.ssid == w.ssid)
}
/// is this network waiting for somebody to answer Windows?
fn windows_asks(st: &State, w: &Wifi) -> bool {
    st.net.joining.as_ref().is_some_and(|j| j.asks && j.ssid == w.ssid)
}
/// what has to be typed for a network now
fn typed(st: &State, w: &Wifi) -> &'static [Field] {
    match w.wants {
        _ if st.wifi_ask.as_deref() != Some(&w.ssid) => &[],
        Wants::Login => &[Field::WifiUser, Field::WifiPassword],
        _ => &[Field::WifiPassword],
    }
}
/// not everybody signs in with a name and a password: Windows also takes a certificate or a SIM card, and knows where to sign up
fn other_ways(st: &State, w: &Wifi) -> bool {
    !w.known && typed(st, w).contains(&Field::WifiUser)
}
/// lines that belong to a network
fn below(st: &State, w: &Wifi) -> usize {
    windows_asks(st, w) as usize + typed(st, w).len() + other_ways(st, w) as usize + opened(st, w) as usize
}
/// what there is to say about a network, and whether it is bad news
fn about(st: &State, w: &Wifi) -> (String, bool) {
    let (state, bad) = match &st.net {
        _ if joining(st, w) => (tr("Connecting…"), false),
        _ if w.connected => (tr("Connected"), false),
        Net { failed: Some(f), .. } if *f == w.ssid => (tr("Could not connect"), true),
        _ => ("", false),
    };
    // The one who gets somebody in has given it the name of its profile
    let provider = if w.passpoint && w.profile != w.ssid { w.profile.as_str() } else { "" };
    let all: Vec<_> = [state, if w.passpoint { "Passpoint" } else { "" }, provider].into_iter().filter(|s| !s.is_empty()).collect();
    (all.join(" · "), bad)
}

/// what there is to say about the hotspot of a phone, and whether it is bad news
fn about_tether(t: &Tether) -> (String, bool) {
    let state = match t.state {
        Tethering::Joining => return (tr("Connecting…").into(), false),
        Tethering::Failed => return (tr("Could not connect").into(), true),
        Tethering::Joined => tr("Connected"),
        Tethering::On => tr("On"),
        Tethering::Off => tr("Off"),
    };
    ([tr("Mobile hotspot"), state].join(" · "), false)
}
/// whether there is a button under the hotspot of a phone: when it is in use and was clicked
fn opened_tether(st: &State, t: &Tether) -> bool {
    t.state == Tethering::Joined && st.wifi_open.as_ref() == Some(&t.key())
}
/// what a click on it does
fn click_tether(t: &Tether) -> Option<Act> {
    match t.state {
        Tethering::Joining => None,
        Tethering::Joined => Some(Act::Network(t.key())),
        _ => Some(Act::Tether(t.id)),
    }
}
enum Near<'a> {
    Network(&'a Wifi),
    Phone(&'a Tether),
}
/// What is around: the one in use, then the phones, then all the others. The network of a phone is only told twice when it can
/// be joined in no other way
fn near(st: &State) -> Vec<Near<'_>> {
    let phones = &st.net.tethers;
    let told = |w: &Wifi| phones.iter().any(|t| t.ssid == w.ssid && t.state != Tethering::Failed || w.connected && t.state == Tethering::Joined);
    let networks = |used| st.net.networks.iter().filter(move |w| w.connected == used && !told(w)).map(Near::Network);
    networks(true).chain(phones.iter().map(Near::Phone)).chain(networks(false)).collect()
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on {
        let refresh = foot.cut_left(132.0);
        foot.cut_left(8.0);
        if st.net.scanning {
            ui.button(refresh, None, tr("Refreshing…"), Kind::Quiet, Act::None).glow = None;
        } else {
            ui.button(refresh, Some(g::REFRESH), tr("Refresh"), Kind::Normal, Act::RefreshWifi);
        }
    }
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else {
        let all = near(st);
        if all.is_empty() {
            return ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
        }
        let below = all.iter().map(|n| match n {
            Near::Network(w) => below(st, w),
            Near::Phone(t) => opened_tether(st, t) as usize,
        });
        ui.out.body = Some((a, all.len() as f32 * 48.0 + below.sum::<usize>() as f32 * 46.0));
    }
}

/// What a click on a paired device does. Only headphones and speakers can be asked, and one that was asked is left alone
/// until it has answered. Windows knows more about the others.
fn device(st: &State, d: &Bluetooth) -> Option<Act> {
    match st.net.asked(d) {
        Some(a) if !a.failed => None,
        _ if d.audio => Some(Act::Device(d.container, !d.connected)),
        _ => Some(Act::Url(DEVICES.into())),
    }
}

/// Whether there are buttons under a network: when the one in use was clicked, and when a saved one could not be joined.
/// Its password may have changed, and Windows asks for the new one only after the old one is forgotten.
fn opened(st: &State, w: &Wifi) -> bool {
    let is = |n: &Option<String>| n.as_deref() == Some(&w.ssid);
    !joining(st, w) && if w.connected { is(&st.wifi_open) } else { w.known && is(&st.net.failed) }
}

/// What a click on a network does. The one in use is not given up before somebody has seen what the button says,
/// and one that is being joined is left alone, until that takes so long that Windows may wait for an answer.
fn click(st: &State, w: &Wifi) -> Option<Act> {
    let failed = st.net.failed.as_deref() == Some(&w.ssid);
    Some(match w.wants {
        _ if windows_asks(st, w) => Act::Disconnect,
        _ if joining(st, w) => return None,
        _ if w.connected => Act::Network(w.ssid.clone()),
        // We would not know what to ask for
        Wants::Other if !w.known => Act::Url(WINDOWS_LIST.into()),
        // Passwords of companies change, and what is saved about them stays
        Wants::Login => Act::Connect(w.ssid.clone(), !w.known || failed),
        _ => Act::Connect(w.ssid.clone(), w.secure && !w.known),
    })
}

/// What a click on the tile does: with a single VPN there is nothing to choose.
fn dial(st: &State) -> Act {
    let all = &st.net.vpns;
    match (all.iter().find(|v| v.connected), all.as_slice()) {
        _ if st.net.dialing.is_some() => Act::Open(What::Quick(Quick::Vpn)),
        (Some(v), _) => Act::Vpn(v.name.clone(), false),
        (_, [v]) => Act::Vpn(v.name.clone(), true),
        (_, []) => page(Tile::Vpn),
        _ => Act::Open(What::Quick(Quick::Vpn)),
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url(DEVICES.into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let r = a.cut_top(64.0);
        a.cut_top(12.0);
        let now = gauge(ui, r, b);
        ui.p.icon(g::RIGHT, rect(r.right() - 34.0, r.y, 22.0, r.h), 11.0, c.dim);
        ui.spot(r, &(tr("Battery").to_string() + comma() + &now), 16.0, Act::Open(What::Quick(Quick::Battery)));
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    ui.button(a.cut_bottom(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
    a.cut_bottom(8.0);
    ui.out.body = Some((a, st.plans.len() as f32 * 42.0));
}

/// how full the battery is and what it is doing, which is also returned in words
fn gauge(ui: &mut Ui, r: Rect, b: &Battery) -> String {
    let c = ui.c;
    ui.card(r);
    let mut r = r.inset(16.0, 0.0);
    let ring = r.cut_left(44.0);
    ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, battery_color(b, &c, c.good), c.track);
    r.cut_left(12.0);
    let full = smooth_core::i18n::percent(b.percent);
    ui.text(&full, rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
    let wait = ui.st.charge.wait().filter(|_| b.charging).map(|m| tr("{} until full").replace("{}", &smooth_core::i18n::span(m as i64 * 60)));
    let sub = [battery(b)].into_iter().chain(wait).collect::<Vec<_>>().join(" · ");
    ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    full + comma() + &sub
}

/// everything about the battery and what charges it
fn charge(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    head_from(ui, &mut a, tr("Battery"), None, st.back);
    if let Some(b) = &st.battery {
        let r = a.cut_top(64.0);
        a.cut_top(12.0);
        let now = gauge(ui, r, b);
        ui.reading(r, &now);
    }
    ui.button(a.cut_bottom(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
    a.cut_bottom(10.0);
    ui.out.body = Some((a, details::height(&details::battery(st))));
}

/// everything about the controllers for Thunderbolt and what is connected to them
fn thunderbolt(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, details::family(st), None);
    let card = a.cut_top(64.0);
    a.cut_top(12.0);
    ui.card(card);
    let mut r = card.inset(16.0, 0.0);
    let (state, tone) = details::connected(st);
    bolt(ui.p, r.cut_left(30.0), 26.0, thunder_ink(c, tone));
    r.cut_left(14.0);
    let names = details::names(st);
    ui.text(&names, rect(r.x, r.cy() - 21.0, r.w, 22.0), 15.0, 600, c.text);
    ui.text(&state, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, if tone == details::Tone::Warn { c.warn } else { c.dim });
    ui.reading(card, &(names + comma() + &state));
    ui.button(a.cut_bottom(36.0), None, tr("USB settings"), Kind::Normal, Act::Url("ms-settings:usb".into()));
    a.cut_bottom(10.0);
    ui.out.body = Some((a, details::height(&details::thunderbolt(st))));
}

fn mobile(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(m) = &st.net.mobile else { return head(ui, &mut a, tr("Mobile data"), None) };
    head(ui, &mut a, tr("Mobile data"), Some((m.on, Act::Mobile(!m.on))));
    ui.button(a.cut_bottom(36.0), None, tr("Network settings"), Kind::Normal, page(Tile::Mobile));
    a.cut_bottom(10.0);
    if !m.registered {
        return ui.empty(a, signal_glyph(m), if m.on { tr("Not connected") } else { tr("Mobile data is off") }, "");
    }
    let now = network(ui, a, m, &mobile_state(m), 22.0);
    ui.p.icon(g::RIGHT, rect(a.right() - 34.0, a.y, 22.0, a.h), 11.0, c.dim);
    ui.spot(a, &now, 16.0, Act::Open(What::Quick(Quick::Cellular)));
}
fn mobile_state(m: &Mobile) -> String {
    let state = [m.roaming.then(|| tr("Roaming")), Some(if m.connected { tr("Connected") } else { tr("Not connected") })];
    state.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}
/// the network of the modem and what there is to say about it, which is also returned in words (`free`: at the right)
fn network(ui: &mut Ui, r: Rect, m: &Mobile, about: &str, free: f32) -> String {
    let c = ui.c;
    ui.card(r);
    let mut r = r.inset(18.0, 0.0);
    ui.p.icon(signal_glyph(m), r.cut_left(28.0), 24.0, if m.used { c.accent } else { c.text });
    r.cut_left(16.0);
    r.cut_right(free);
    let name = mobile_name(m);
    ui.text(&name, rect(r.x, r.cy() - 21.0, r.w, 22.0), 15.0, 600, c.text);
    ui.text(about, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    name + comma() + about
}

/// everything about the network of the modem, and how well it is heard
fn cellular(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head_from(ui, &mut a, tr("Network details"), None, Quick::Mobile);
    if let Some(m) = &st.net.mobile {
        let card = a.cut_top(64.0);
        a.cut_top(12.0);
        let (id, sum) = (&st.cellular.network, smooth_core::cellular::sum(&st.cellular.carriers));
        let w = ui.p.measure(id, 12.5, 400) + 1.0;
        // Not every modem tells about its carriers
        let mut now = network(ui, card, m, &if sum.is_empty() { mobile_state(m) } else { sum }, w + 12.0);
        if !id.is_empty() {
            ui.right(id, rect(card.right() - 18.0 - w, card.cy() - 21.0, w, 22.0), 12.5, 400, c.dim);
            now = now + comma() + id;
        }
        ui.reading(card, &now);
    }
    ui.out.body = Some((a, details::height(&details::cellular(st))));
}

/// what keeps the hotspot from being switched on (while it is on, nothing does)
fn barred(st: &State) -> Option<Obstacle> {
    st.hotspot.barred.filter(|_| !st.hotspot.on)
}
pub fn obstacle(o: Obstacle) -> &'static str {
    match o {
        Obstacle::Offline => tr("There is no connection to share"),
        Obstacle::WifiOff => tr("Wi-Fi is off"),
        Obstacle::MobileOff => tr("Mobile data is off"),
        Obstacle::Provider => tr("The provider does not allow it"),
        Obstacle::Policy => tr("Your organisation does not allow it"),
        Obstacle::Hardware => tr("Not available"),
        Obstacle::Unknown => tr("That did not work"),
    }
}
fn hotspot_state(st: &State) -> String {
    let h = &st.hotspot;
    match h.guests.len() {
        _ if barred(st).is_some() => tr("Not available").into(),
        _ if !h.on => tr("Off").into(),
        0 => tr("On").into(),
        n => plural(n as u64, "device", "devices"),
    }
}
fn guests(st: &State) -> details::Group {
    let (h, mut g) = (&st.hotspot, details::Group::new(tr("Devices")));
    g.note = format!("{} / {}", h.guests.len(), h.room);
    for d in &h.guests {
        g.fact(if d.name.is_empty() { tr("Unknown") } else { &d.name }, &d.address);
    }
    g
}
fn hotspot_height(st: &State) -> f32 {
    let h = &st.hotspot;
    if barred(st).is_some() {
        return 110.0;
    }
    let bands = if h.bands.len() > 1 { 12.0 + 28.0 + 40.0 } else { 0.0 };
    28.0 + 40.0 + 6.0 + 40.0 + bands + if h.on { 12.0 + sharing_height(st) } else { 0.0 }
}
/// what there is to see while others can get in
fn sharing_height(st: &State) -> f32 {
    let code = if st.hotspot.invitation().is_some() { CODE + 12.0 } else { 0.0 };
    code + details::height(&[guests(st)])
}
/// a code with which a phone gets in, and what to do with it
fn invitation(ui: &mut Ui, r: Rect, code: Rc<Code>) {
    let c = ui.c;
    ui.card(r);
    let mut a = r.inset(12.0, 12.0);
    let plate = a.cut_left(a.h);
    a.cut_left(16.0);
    let (at, dot) = super::clips::squares(ui, &code, plate, 10.0);
    ui.out.code = Some((at.inset(-dot, -dot), code));
    let (title, how) = (tr("Scan to connect"), tr("Point the camera of a phone at the code"));
    let h = ui.p.height(title, 14.0, 600, a.w);
    let mut text = a.center(a.w, h + 4.0 + ui.p.height(how, 12.5, 400, a.w));
    ui.p.text(title, text.cut_top(h), TextStyle { wrap: true, ..Ui::style(14.0, 600, c.text, Align::Left) });
    text.cut_top(4.0);
    ui.para(how, text, 12.5, c.dim);
    ui.reading(r, &aloud(title, how));
}

/// how others get into the network this computer opens for them, and who is in
fn hotspot(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (h, barred) = (&st.hotspot, barred(st));
    head(ui, &mut a, tr("Mobile hotspot"), barred.is_none().then(|| (h.on, Act::Hotspot(!h.on))));
    ui.button(a.cut_bottom(36.0), None, tr("Network settings"), Kind::Normal, page(Tile::Hotspot));
    a.cut_bottom(10.0);
    if let Some(o) = barred {
        let why = if o == Obstacle::Unknown { tr("Not available") } else { obstacle(o) };
        return ui.empty(a, g::HOTSPOT, why, if o == Obstacle::Provider { tr("Other connections can still be shared") } else { "" });
    }
    let mut title = a.cut_top(28.0).inset(4.0, 0.0);
    let typed = st.hotspot_typed();
    if typed != h.access {
        let hint = match typed.flaw() {
            None => {
                let label = tr("Save");
                let r = title.cut_right(ui.p.measure(label, 13.0, 600) + 28.0);
                ui.button(rect(r.x + 4.0, r.y, r.w, r.h - 3.0), None, label, Kind::Primary, Act::Submit(Field::HotspotPassword));
                ""
            }
            Some(Flaw::NoName) => "",
            Some(Flaw::LongName) => tr("The name is too long"),
            Some(Flaw::Password) => tr("8 to 63 characters, no accents"),
        };
        ui.right(hint, title.cut_right(ui.p.measure(hint, 12.5, 400) + 1.0), 12.5, 400, c.warn);
    }
    ui.text(tr("Network"), title, 12.5, 600, c.dim);
    ui.field(a.cut_top(40.0), Field::HotspotName, tr("Name"), Some(g::WIFI[4]), 13.0);
    a.cut_top(6.0);
    ui.field(a.cut_top(40.0), Field::HotspotPassword, tr("Password"), Some(g::KEY), 13.0);
    if h.bands.len() > 1 {
        a.cut_top(12.0);
        ui.text(tr("Band"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let name = |b: Band| match b {
            Band::Auto => tr("Auto").into(),
            Band::Two => amount(2400, 1, "GHz"),
            Band::Five => amount(5000, 1, "GHz"),
            Band::Six => amount(6000, 1, "GHz"),
        };
        let items: Vec<_> = h.bands.iter().map(|b| (name(*b), *b == h.access.band, Act::Band(*b))).collect();
        ui.segments(a.cut_top(40.0), &items);
    }
    ui.out.fold = Some(a.y);
    if h.on {
        a.cut_top(12.0);
        ui.out.body = Some((a, sharing_height(st)));
    }
}

fn input(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    head(ui, &mut a, tr("Input method"), None);
    ui.button(a.cut_bottom(36.0), None, tr("Language and region"), Kind::Normal, page(Tile::Input));
    a.cut_bottom(10.0);
    if let Some([own, letters]) = st.input.modes() {
        ui.segments(a.cut_top(40.0), &[(own.0.into(), own.1, Act::Native(true)), (letters.0.into(), letters.1, Act::Native(false))]);
        a.cut_top(12.0);
    }
    ui.out.body = Some((a, st.input.methods.len() as f32 * INPUT_H));
}

/// input method with its sign (on: this is the one, used: it already types)
fn method(ui: &mut Ui, r: Rect, m: &Method, on: bool, used: bool) {
    let c = ui.c;
    if on {
        ui.chosen(r, 12.0, 0.22);
    } else {
        ui.plate(r, 12.0, c.card);
    }
    ui.spot(r, &(m.name.clone() + comma() + &m.language), 12.0, Act::Input(m.id)).role = Role::Radio(on);
    let mut r = r.inset(14.0, 0.0);
    let check = r.cut_right(20.0);
    if used {
        ui.p.icon(g::CHECK, check, 13.0, c.accent);
    }
    ui.center(&smooth_core::ime::language(m.id.lang, &m.tag), r.cut_left(28.0), 15.0, 600, if on { c.accent } else { c.dim });
    r.cut_left(12.0);
    ui.text(&m.name, rect(r.x, r.cy() - 18.0, r.w, 19.0), 13.0, if on { 600 } else { 400 }, c.text);
    ui.text(&m.language, rect(r.x, r.cy() + 1.0, r.w, 16.0), 11.5, 400, c.dim);
}

/// list of Win+Space, as wide as its names
pub fn methods_size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let all = &st.input.methods;
    let text = all.iter().map(|m| sh.measure(&m.name, 13.0, 600, None).0.max(sh.measure(&m.language, 11.5, 400, None).0)).fold(0.0, f32::max);
    ((text.ceil() + 88.0 + 2.0 * EDGE).clamp(240.0, W), (all.len() as f32 * INPUT_H + 2.0 * EDGE).min(ctx.h - 120.0))
}
pub fn methods(ui: &mut Ui) {
    ui.out.body = Some((ui.p.area().inset(EDGE, EDGE), ui.st.input.methods.len() as f32 * INPUT_H));
}
pub fn methods_body(ui: &mut Ui) {
    let (st, mut a) = (ui.st, ui.p.area());
    for (i, m) in st.input.methods.iter().enumerate() {
        let r = a.cut_top(INPUT_H).inset(0.0, 2.0);
        let on = st.method == Some(m.id);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        method(ui, r, m, on, st.input.current == Some(i));
    }
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    if on {
        ui.chosen(r, 12.0, 0.22);
    } else {
        ui.plate(r, 12.0, c.card);
    }
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => {
            for i in every_tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                let hidden = st.cfg.bar.tray_hidden.contains(&key);
                ui.plate(r, 13.0, c.card);
                let mut row = r.inset(12.0, 0.0);
                if hidden {
                    let label = tr("Show again");
                    let w = ui.p.measure(label, 13.0, 600) + 24.0;
                    ui.button(row.cut_right(w).center(w, 28.0), None, label, Kind::Normal, toggle_hidden(key));
                    row.cut_right(8.0);
                } else {
                    ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key.clone()));
                    row.cut_right(50.0);
                    ui.icon_button(row.cut_right(28.0).center(28.0, 28.0), g::HIDE, tr("Hide this icon"), toggle_hidden(key)).tip = Some(tr("Hide this icon").into());
                    row.cut_right(6.0);
                }
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                ui.text(&label, row, 13.0, 500, if hidden { c.dim } else { c.text });
            }
        }
        Quick::Wifi => {
            for n in near(st) {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let w = match n {
                    Near::Network(w) => w,
                    Near::Phone(t) => {
                        tether(ui, r, t);
                        if opened_tether(st, t) {
                            ui.button(a.cut_top(46.0).inset(0.0, 4.0), None, tr("Disconnect"), Kind::Normal, Act::Untether);
                        }
                        continue;
                    }
                };
                let (about, bad) = about(st, w);
                if let Some(act) = click(st, w) {
                    let s = ui.spot(r, &w.ssid, 12.0, act);
                    (s.role, s.detail) = (Role::Radio(w.connected), about.clone());
                } else {
                    ui.reading(r, &(w.ssid.clone() + comma() + &about));
                }
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if about.is_empty() {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                } else {
                    let weight = if w.connected || joining(st, w) { 600 } else { 400 };
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, weight, c.text);
                    ui.text(&about, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, if bad { c.warn } else { c.dim });
                }
                let hint = |ui: &mut Ui, mut f: Rect, text: &str, kind| {
                    let open = f.cut_right(90.0);
                    ui.text(text, f.inset(12.0, 0.0), 12.0, 400, c.dim);
                    ui.button(open, None, tr("Open"), kind, Act::Url(WINDOWS_LIST.into()));
                };
                if windows_asks(st, w) {
                    hint(ui, a.cut_top(46.0).inset(0.0, 4.0), tr("Windows may be waiting for an answer"), Kind::Primary);
                }
                for field in typed(st, w) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    if *field == Field::WifiUser {
                        ui.field(f, *field, tr("User name"), Some(g::PERSON), 13.0);
                    } else {
                        let go = f.cut_right(90.0);
                        f.cut_right(4.0);
                        let eye = f.cut_right(34.0);
                        f.cut_right(4.0);
                        ui.field(f, *field, tr("Password"), Some(g::KEY), 13.0);
                        ui.icon_button(eye, if st.wifi_show { g::HIDE } else { g::SEE }, tr("Show password"), Act::ShowPassword).role = Role::Toggle(st.wifi_show);
                        ui.button(go, None, tr("Connect"), Kind::Primary, Act::Submit(*field));
                    }
                }
                if other_ways(st, w) {
                    hint(ui, a.cut_top(46.0).inset(0.0, 4.0), tr("Other ways to sign in"), Kind::Normal);
                }
                if opened(st, w) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    if st.wifi_forget.as_deref() == Some(&w.ssid) {
                        ui.button(f.cut_right(84.0), None, tr("Forget"), Kind::Primary, Act::Forget(w.ssid.clone()));
                        f.cut_right(8.0);
                        ui.button(f.cut_right(84.0), None, tr("Cancel"), Kind::Normal, Act::AskForget(None));
                        f.cut_right(8.0);
                        f.cut_left(12.0);
                        ui.text(tr("Forget this network?"), f, 13.0, 400, c.text);
                    } else {
                        if w.connected {
                            let half = if w.known { (f.w - 8.0) / 2.0 } else { f.w };
                            ui.button(f.cut_left(half), None, tr("Disconnect"), Kind::Normal, Act::Disconnect);
                            f.cut_left(8.0);
                        }
                        if w.known {
                            ui.button(f, None, tr("Forget"), Kind::Normal, Act::AskForget(Some(w.ssid.clone())));
                        }
                    }
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let (sub, col) = match st.net.asked(d) {
                    Some(a) if !a.failed => (under_way(a.connect), c.dim),
                    Some(a) => (if a.connect { tr("Could not connect") } else { tr("That did not work") }, c.warn),
                    None => (if d.connected { tr("Connected") } else { tr("Paired") }, c.dim),
                };
                line(ui, r, (Tile::Bluetooth, device_glyph(d.kind)), &d.name, (sub, col), d.connected, d.battery, device(st, d));
            }
        }
        Quick::Vpn => {
            for v in &st.net.vpns {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let (sub, act) = match &st.net.dialing {
                    Some((name, connect)) if *name == v.name => (under_way(*connect), None),
                    _ => (if v.connected { tr("Connected") } else { tr("Not connected") }, Some(Act::Vpn(v.name.clone(), !v.connected))),
                };
                line(ui, r, (Tile::Vpn, g::VPN), &v.name, (sub, c.dim), v.connected, None, act);
            }
        }
        Quick::Sound => {
            // Windows also has spatial sound, and an output of its own for each app.
            part(ui, a.cut_top(28.0), tr("Play through"), "ms-settings:sound");
            outputs(ui, a.cut_top(output_height(st)));
            a.cut_top(12.0);
            part(ui, a.cut_top(28.0), tr("Apps"), "ms-settings:apps-volume");
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Power => {
            for p in &st.plans {
                choice(ui, a.cut_top(42.0).inset(0.0, 2.0), &p.name, p.active, Act::Plan(p.id));
            }
        }
        Quick::Battery => details::draw(ui, a, &details::battery(st)),
        Quick::Thunderbolt => details::draw(ui, a, &details::thunderbolt(st)),
        Quick::Cellular => details::draw(ui, a, &details::cellular(st)),
        Quick::Hotspot => {
            if let Some(code) = st.hotspot.invitation().and_then(|t| Code::new(&t)) {
                invitation(ui, a.cut_top(CODE), Rc::new(code));
                a.cut_top(12.0);
            }
            details::draw(ui, a, &[guests(st)]);
        }
        Quick::Input => {
            for (i, m) in st.input.methods.iter().enumerate() {
                let used = st.input.current == Some(i);
                method(ui, a.cut_top(INPUT_H).inset(0.0, 2.0), m, used, used);
            }
        }
        // All of it is on the page
        Quick::Mobile => {}
        Quick::Main => match st.drawer {
            Some(Drawer::Outputs) => outputs(ui, a),
            Some(Drawer::Mixer) => sessions(ui, a),
            None => lower_tiles(ui, a),
        },
    }
}

/// A heading with the way to the page of Windows that can do more.
fn part(ui: &mut Ui, r: Rect, title: &str, page: &str) {
    let mut r = r.inset(4.0, 0.0);
    let more = tr("Windows settings");
    let b = ui.icon_button(r.cut_right(28.0).center(28.0, 28.0), g::SETTINGS, &pair(title, more), Act::Url(page.into()));
    b.tip = Some(more.into());
    ui.text(title, r, 12.5, 600, ui.c.dim);
}

fn under_way(connect: bool) -> &'static str {
    if connect {
        tr("Connecting…")
    } else {
        tr("Disconnecting…")
    }
}
/// Something that can be connected, and how things stand. Without anything to do it is left alone.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Ui, r: Rect, (t, glyph): (Tile, char), name: &str, (sub, col): (&str, Color), on: bool, battery: Option<u8>, act: Option<Act>) {
    let c = ui.c;
    let mut q = r.inset(12.0, 0.0);
    ui.p.icon(glyph, q.cut_left(20.0), 15.0, if on { c.accent } else { c.dim });
    q.cut_left(12.0);
    match &act {
        Some(Act::Device(_, connect) | Act::Vpn(_, connect)) => {
            let label = if *connect { tr("Connect") } else { tr("Disconnect") };
            let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 22.0);
            let b = b.center(b.w, 28.0);
            ui.plate(b, 10.0, c.track);
            ui.center(label, b, 12.0, 600, c.text);
        }
        Some(_) => ui.p.icon(g::RIGHT, q.cut_right(12.0), 11.0, c.faint),
        None => {}
    }
    if let Some(b) = battery {
        q.cut_right(if act.is_some() { 10.0 } else { 0.0 });
        ui.right(&smooth_core::i18n::percent(b), q.cut_right(44.0), 12.5, 600, device_color(b, &c));
    }
    q.cut_right(8.0);
    ui.text(name, rect(q.x, q.y + 4.0, q.w, 20.0), 13.0, 600, c.text);
    ui.text(sub, rect(q.x, q.y + 22.0, q.w, 16.0), 11.5, 400, col);
    if let Some(act) = act {
        let s = ui.spot(r, name, 12.0, act);
        s.detail = sub.into();
        s.alt = page(t);
    }
}

/// The hotspot of a phone among the networks. At the end is what Windows shows there, too: how well the phone is connected, and
/// how full its battery is
fn tether(ui: &mut Ui, r: Rect, t: &Tether) {
    let c = ui.c;
    let (about, bad) = about_tether(t);
    let (used, more) = (t.state == Tethering::Joined, t.battery.map(smooth_core::i18n::percent));
    let said = [about.clone()].into_iter().chain(more).collect::<Vec<_>>().join(comma());
    if let Some(act) = click_tether(t) {
        let s = ui.spot(r, &t.name, 12.0, act);
        (s.role, s.detail) = (Role::Radio(used), said);
    } else {
        ui.reading(r, &(t.name.clone() + comma() + &said));
    }
    let mut r = r.inset(12.0, 0.0);
    ui.p.icon(g::PHONE, r.cut_left(20.0), 16.0, if used { c.accent } else { c.text });
    r.cut_left(12.0);
    if let Some(percent) = t.battery {
        let b = Battery { percent: percent.min(100), charging: false, plugged: false, saver: false, minutes: None };
        charged(ui, &b, false, r.cut_right(BATTERY.0));
        r.cut_right(8.0);
    }
    if let Some(bars) = t.bars {
        ui.p.icon(g::SIGNAL[bars.min(5) as usize], r.cut_right(18.0), 14.0, c.dim);
        r.cut_right(8.0);
    }
    let weight = if used || t.state == Tethering::Joining { 600 } else { 400 };
    ui.text(&t.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, weight, c.text);
    ui.text(&about, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, if bad { c.warn } else { c.dim });
}

fn output_glyph(st: &State) -> char {
    let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
    if out.is_some_and(|d| d.headphones) {
        g::HEADPHONES
    } else {
        g::SPEAKER
    }
}
fn output_height(st: &State) -> f32 {
    st.sound.devices.len().max(1) as f32 * 44.0
}

fn outputs(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    if st.sound.devices.is_empty() {
        ui.text(tr("No output"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, ui.c.faint);
    }
    for d in &st.sound.devices {
        choice(ui, a.cut_top(44.0).inset(0.0, 2.0), &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
    }
}

fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
        ui.text(&name, top, 12.5, 600, c.text);
        // The handle reaches past the end of the line, which leaves it that much room.
        let line = rect(r.x, r.y, r.w - 3.0, 18.0);
        let v = if s.muted { 0.0 } else { s.volume };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.p.fill(b, 3.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
        ui.p.circle(b.x + b.w * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_core::hotspot::Access;
    use smooth_platform::net::Joining;

    #[test]
    fn every_paired_device_answers_a_click() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let (phones, mouse) = (Bluetooth { container: 1, audio: true, ..Default::default() }, Bluetooth { container: 2, ..Default::default() });
        assert!(matches!(device(&st, &phones), Some(Act::Device(1, true))));
        assert!(matches!(device(&st, &Bluetooth { connected: true, ..phones.clone() }), Some(Act::Device(_, false))));
        assert!(matches!(device(&st, &mouse), Some(Act::Url(u)) if u == DEVICES));
        let asked = |failed| vec![smooth_platform::net::Asked { device: 1, connect: true, failed }];
        st.net.asked = asked(false);
        assert!(device(&st, &phones).is_none() && device(&st, &mouse).is_some());
        st.net.asked = asked(true);
        assert!(matches!(device(&st, &phones), Some(Act::Device(_, true))));
    }
    #[test]
    fn mixer_keeps_volume_and_tray_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.drawer = Some(Drawer::Mixer);
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }

    #[test]
    fn outputs_take_the_place_of_the_mixer() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.drawer = Some(Drawer::Outputs);
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(output_height(&st), 44.0, "one line that says there is none");
        st.sound.devices = vec![smooth_platform::audio::Device { id: String::new(), name: String::new(), headphones: false }; 5];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(output_height(&st), 220.0);
    }
    #[test]
    fn project_opens_the_windows_chooser_and_offers_display_settings() {
        let mut st = state();
        st.cfg.quick.tiles = vec![Tile::Project];
        let ctx = screen(1080.0);
        let out = Easel::new().draw(&st, ctx, size(&st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
        let spot = out.spots.iter().find(|s| s.label == tr("Project")).unwrap();
        assert!(matches!(spot.role, Role::Button));
        assert!(matches!(&spot.act, Act::Url(path) if path == &smooth_platform::util::system("DisplaySwitch.exe")));
        assert!(matches!(&spot.alt, Act::Url(url) if url == "ms-settings:display"));
    }
    /// a computer that has a use for every tile
    fn full() -> State {
        let mut st = state();
        st.battery = Some(Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: None });
        (st.net.wifi, st.net.airplane, st.net.mobile) = (Some(true), Some(false), Some(Default::default()));
        st.input.methods = vec![Default::default(); 2];
        st
    }
    #[test]
    fn every_tile_that_was_chosen_is_there_and_answers() {
        let easel = Easel::new();
        let mut st = full();
        let ctx = screen(1080.0);
        for n in 0..=Tile::ALL.len() {
            st.cfg.quick.tiles = Tile::ALL[..n].to_vec();
            let (w, h) = size(&st, ctx, Quick::Main);
            let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
            // Whatever is chosen, the last row ends where the panel does.
            assert_eq!(out.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max), h - PAD);
            let slider = out.spots.iter().find(|s| matches!(s.act, Act::Slide(Slide::Volume))).unwrap().r;
            let above = out.spots.iter().filter(|s| s.r.bottom() <= slider.y && s.r.w > 100.0).count();
            let below = out.spots.iter().filter(|s| s.r.y >= slider.bottom() && s.r.h == SMALL.1).count();
            let wide = Tile::ALL[..n].iter().filter(|t| t.wide()).count();
            assert_eq!((above, below), (wide, n - wide));
        }
        // On a low screen they are in a list, and the row below stays in reach.
        let ctx = screen(420.0);
        let (w, h) = size(&st, ctx, Quick::Main);
        let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
        assert_eq!(out.spots.last().unwrap().r.bottom(), h - PAD);
        let (area, whole) = out.body.unwrap();
        let list = easel.draw(&st, ctx, (area.w, whole), |ui| body(ui, Quick::Main));
        assert!(area.h < whole && list.spots.last().unwrap().r.bottom() == whole);
    }
    #[test]
    fn no_tile_is_lost_on_a_low_screen() {
        let easel = Easel::new();
        let mut st = full();
        st.cfg.quick.tiles = Tile::ALL.to_vec();
        let shown = |out: &Out| out.spots.iter().filter(|s| (s.r.h == WIDE.1 && s.r.w > 100.0) || s.r.h == SMALL.1).count();
        for h in (300..1100).step_by(25) {
            let ctx = screen(h as f32);
            let s = size(&st, ctx, Quick::Main);
            let out = easel.draw(&st, ctx, s, |ui| draw(ui, Quick::Main));
            let list = out.body.map(|(a, whole)| easel.draw(&st, ctx, (a.w, whole), |ui| body(ui, Quick::Main)));
            assert_eq!(shown(&out) + list.as_ref().map_or(0, shown), Tile::ALL.len(), "at {h}");
            assert_eq!(out.spots.last().unwrap().r.bottom(), s.1 - PAD, "at {h}");
            // What takes the place of the tiles does not push the volume away
            let volume = |out: &Out| out.spots.iter().find(|s| matches!(s.act, Act::Slide(Slide::Volume))).unwrap().r.y;
            st.drawer = Some(Drawer::Mixer);
            assert_eq!(size(&st, ctx, Quick::Main), s, "at {h}");
            assert_eq!(volume(&easel.draw(&st, ctx, s, |ui| draw(ui, Quick::Main))), volume(&out), "at {h}");
            st.drawer = None;
        }
    }
    #[test]
    fn the_bolt_is_there_if_there_is_a_controller_and_it_is_wanted() {
        let (easel, mut st, ctx) = (Easel::new(), state(), screen(1080.0));
        let bolt = |st: &State| {
            let out = easel.draw(st, ctx, size(st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
            out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Quick(Quick::Thunderbolt))))
        };
        assert!(!bolt(&st));
        st.thunderbolt.controllers = vec![Default::default()];
        assert!(bolt(&st));
        st.cfg.quick.thunderbolt = false;
        assert!(!bolt(&st));
    }
    #[test]
    fn accessibility_is_at_the_foot_unless_it_has_a_tile() {
        let easel = Easel::new();
        let (mut st, ctx) = (state(), screen(1080.0));
        for tiles in [vec![], vec![Tile::Accessibility]] {
            let height = if tiles.is_empty() { 36.0 } else { SMALL.1 };
            st.cfg.quick.tiles = tiles;
            let out = easel.draw(&st, ctx, size(&st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
            let all: Vec<_> = out.spots.iter().filter(|s| s.label == tr("Accessibility")).map(|s| s.r.h).collect();
            assert_eq!(all, [height]);
        }
    }

    #[test]
    fn tiles_of_some_computers_need_a_row_of_their_own() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let height = |st: &State| size(st, ctx, Quick::Main).1;
        let plain = height(&st);
        st.input.methods = vec![Default::default(); 2];
        assert_eq!(height(&st), plain + 70.0, "a choice of input methods");
        st.net.mobile = Some(Default::default());
        assert_eq!(height(&st), plain + 70.0, "a modem beside it");
        st.input = Default::default();
        assert_eq!(height(&st), plain + 70.0, "a modem alone");
    }

    #[test]
    fn the_modem_is_told_once() {
        let easel = Easel::new();
        let (mut st, ctx) = (state(), screen(1080.0));
        let modem = Mobile { on: true, name: "Telecom".into(), kind: "LTE", registered: true, connected: true, used: true, ..Default::default() };
        (st.net.online, st.net.name, st.net.mobile) = (true, "Telecom".into(), Some(modem));
        let tiles = |st: &State| {
            let out = easel.draw(st, ctx, size(st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
            out.spots.iter().filter(|s| s.r.h == WIDE.1 && s.r.w > 100.0).map(|s| s.label.clone()).collect::<Vec<_>>()
        };
        st.cfg.quick.tiles = vec![Tile::Network, Tile::Mobile];
        assert_eq!(tiles(&st), ["Network: Not connected", "Mobile data: Telecom · LTE"]);
        st.cfg.quick.tiles = vec![Tile::Network];
        assert_eq!(tiles(&st), ["Network: Telecom"]);
    }

    fn office(wants: Wants, known: bool) -> Wifi {
        Wifi { ssid: "Office".into(), secure: wants != Wants::Nothing, wants, known, profile: if known { "Office" } else { "" }.into(), ..Default::default() }
    }

    #[test]
    fn a_click_on_a_network_asks_for_what_it_needs() {
        let mut st = state();
        let does = |st: &State, wants, known| match click(st, &office(wants, known)) {
            Some(Act::Connect(_, true)) => "asks",
            Some(Act::Connect(_, false)) => "joins",
            Some(Act::Url(_)) => "leaves it to Windows",
            Some(Act::Disconnect) => "stops",
            None => "nothing",
            _ => "",
        };
        for (wants, new, known) in [(Wants::Nothing, "joins", "joins"), (Wants::Password, "asks", "joins"), (Wants::Login, "asks", "joins"), (Wants::Other, "leaves it to Windows", "joins")] {
            assert_eq!((does(&st, wants, false), does(&st, wants, true)), (new, known), "{wants:?}");
        }
        st.net.failed = Some("Office".into());
        assert_eq!(does(&st, Wants::Login, true), "asks", "companies want a new password every now and then");
        assert_eq!(does(&st, Wants::Other, true), "joins", "there is nothing to type");
        st.net.joining = Some(Joining { ssid: "Office".into(), asks: false });
        assert_eq!(does(&st, Wants::Login, false), "nothing", "it was only clicked twice");
        st.net.joining = Some(Joining { ssid: "Office".into(), asks: true });
        assert_eq!(does(&st, Wants::Login, false), "stops", "Windows may wait for an answer that never comes");
    }

    #[test]
    fn signing_in_needs_some_lines_below_the_network() {
        let mut st = state();
        let new = office(Wants::Login, false);
        assert_eq!(below(&st, &new), 0);
        st.wifi_ask = Some("Office".into());
        assert_eq!(below(&st, &new), 3, "the name, the password, and other ways");
        assert_eq!(below(&st, &office(Wants::Login, true)), 2, "how it is done there is settled");
        assert_eq!(below(&st, &office(Wants::Password, false)), 1);
        assert_eq!(below(&st, &Wifi { ssid: "Library".into(), ..new.clone() }), 0);
        st.net.failed = Some("Office".into());
        assert_eq!(below(&st, &office(Wants::Login, true)), 3, "what is saved can be forgotten");
        (st.wifi_ask, st.net.failed, st.net.joining) = (None, None, Some(Joining { ssid: "Office".into(), asks: true }));
        assert_eq!(below(&st, &new), 1, "Windows may be asking something");
    }

    #[test]
    fn the_list_of_networks_is_as_high_as_it_says() {
        let easel = Easel::new();
        let (mut st, ctx) = (state(), screen(1080.0));
        st.net.wifi = Some(true);
        let home = Wifi { ssid: "Home".into(), known: true, connected: true, ..office(Wants::Password, true) };
        st.net.networks = vec![home, office(Wants::Login, true), Wifi { ssid: "Library".into(), ..office(Wants::Login, false) }];
        (st.wifi_open, st.wifi_ask, st.net.failed) = (Some("Home".into()), Some("Library".into()), Some("Office".into()));
        let out = easel.draw(&st, ctx, size(&st, ctx, Quick::Wifi), |ui| draw(ui, Quick::Wifi));
        let (area, whole) = out.body.unwrap();
        assert_eq!(whole, 3.0 * 48.0 + 5.0 * 46.0, "disconnect or forget, forget, and three lines to sign in");
        let list = easel.draw(&st, ctx, (area.w, whole), |ui| body(ui, Quick::Wifi));
        assert_eq!(list.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max), whole - 4.0);
        assert_eq!(list.edits.iter().map(|e| e.0).collect::<Vec<_>>(), [Field::WifiUser, Field::WifiPassword]);
    }

    fn phone(state: Tethering) -> Tether {
        Tether { id: 1, name: "Ada's phone".into(), ssid: "Ada".into(), state, bars: Some(4), battery: Some(85) }
    }
    #[test]
    fn one_click_has_a_phone_switch_its_hotspot_on() {
        let does = |state| match click_tether(&phone(state)) {
            Some(Act::Tether(1)) => "joins",
            Some(Act::Network(_)) => "opens",
            None => "nothing",
            _ => "",
        };
        assert_eq!([Tethering::Off, Tethering::On, Tethering::Failed].map(does), ["joins"; 3]);
        assert_eq!(does(Tethering::Joining), "nothing", "it was only clicked twice");
        assert_eq!(does(Tethering::Joined), "opens", "one click does not cut the connection");
        let says = |state| about_tether(&phone(state));
        assert_eq!([says(Tethering::Off).0, says(Tethering::On).0, says(Tethering::Joined).0], ["Mobile hotspot · Off", "Mobile hotspot · On", "Mobile hotspot · Connected"]);
        assert_eq!(says(Tethering::Joining), ("Connecting…".into(), false));
        assert_eq!(says(Tethering::Failed), ("Could not connect".into(), true));
    }
    #[test]
    fn phones_come_after_the_network_in_use_and_are_listed_once() {
        let mut st = state();
        let names = |st: &State| {
            let name = |n: &Near| match n {
                Near::Network(w) => w.ssid.clone(),
                Near::Phone(t) => t.name.clone(),
            };
            near(st).iter().map(name).collect::<Vec<_>>()
        };
        let net = |ssid: &str, connected| Wifi { ssid: ssid.into(), connected, ..office(Wants::Password, false) };
        (st.net.networks, st.net.tethers) = (vec![net("Home", true), net("Ada", false), net("Office", false)], vec![phone(Tethering::On)]);
        assert_eq!(names(&st), ["Home", "Ada's phone", "Office"]);
        st.net.networks = vec![net("Android", true), net("Office", false)];
        assert_eq!(names(&st), ["Android", "Ada's phone", "Office"]);
        st.net.tethers = vec![phone(Tethering::Joined)];
        assert_eq!(names(&st), ["Ada's phone", "Office"], "only one can be in use, whatever it is called");
        (st.net.networks, st.net.tethers) = (vec![net("Ada", false)], vec![phone(Tethering::Failed)]);
        assert_eq!(names(&st), ["Ada's phone", "Ada"], "its password may still help");
        st.net.networks.clear();
        assert_eq!(names(&st), ["Ada's phone"]);
    }
    #[test]
    fn a_phone_in_use_can_be_left_with_the_button_below_it() {
        let easel = Easel::new();
        let (mut st, ctx) = (state(), screen(1080.0));
        (st.net.wifi, st.net.tethers) = (Some(true), vec![phone(Tethering::Joined)]);
        let list = |st: &State| {
            let (area, whole) = easel.draw(st, ctx, size(st, ctx, Quick::Wifi), |ui| draw(ui, Quick::Wifi)).body.unwrap();
            (whole, easel.draw(st, ctx, (area.w, whole), |ui| body(ui, Quick::Wifi)).spots)
        };
        let (closed, spots) = list(&st);
        assert_eq!((closed, spots.len()), (48.0, 1), "there is something to see without any other network");
        assert_eq!((spots[0].label.as_str(), spots[0].detail.as_str()), ("Ada's phone", "Mobile hotspot · Connected, 85%"));
        st.wifi_open = Some(phone(Tethering::Joined).key());
        let (open, spots) = list(&st);
        assert_eq!(open, 48.0 + 46.0);
        assert!(matches!(spots[1].act, Act::Untether) && spots[1].r.bottom() == open - 4.0);
        st.net.tethers = vec![phone(Tethering::On)];
        assert_eq!(list(&st).0, 48.0, "it has been left");
    }

    #[test]
    fn passpoint_is_told_with_its_provider() {
        let mut st = state();
        let new = Wifi { passpoint: true, ..office(Wants::Login, false) };
        let known = Wifi { known: true, profile: "Harbour Mobile".into(), ..new.clone() };
        assert_eq!(about(&st, &office(Wants::Login, false)), (String::new(), false));
        assert_eq!(about(&st, &new), ("Passpoint".into(), false));
        assert_eq!(about(&st, &known).0, "Passpoint · Harbour Mobile");
        assert_eq!(about(&st, &Wifi { connected: true, ..known }).0, "Connected · Passpoint · Harbour Mobile");
        assert_eq!(about(&st, &Wifi { passpoint: true, ..office(Wants::Login, true) }).0, "Passpoint", "its own name says nothing new");
        st.net.failed = Some("Office".into());
        assert_eq!(about(&st, &new), ("Could not connect · Passpoint".into(), true));
    }

    #[test]
    fn a_hotspot_has_a_tile_wherever_there_is_wifi() {
        let mut st = state();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let height = |st: &State| size(st, ctx, Quick::Main).1;
        let plain = height(&st);
        st.net.wifi = Some(false);
        assert_eq!(height(&st), plain + 70.0);
        st.net.mobile = Some(Default::default());
        assert_eq!(height(&st), plain + 70.0, "beside the modem");
        st.input.methods = vec![Default::default(); 2];
        assert_eq!(height(&st), plain + 140.0, "below the two others");
        st.hotspot.barred = Some(Obstacle::Provider);
        assert_eq!(height(&st), plain + 140.0, "it may work with another connection");
        st.hotspot.barred = Some(Obstacle::Hardware);
        assert_eq!(height(&st), plain + 70.0, "this computer never will");
    }

    #[test]
    fn a_hotspot_says_what_it_is_doing() {
        let mut st = state();
        assert_eq!(hotspot_state(&st), "Off");
        st.hotspot.barred = Some(Obstacle::Offline);
        assert_eq!(hotspot_state(&st), "Not available");
        st.hotspot.on = true;
        assert_eq!((hotspot_state(&st).as_str(), barred(&st)), ("On", None), "it can always be switched off");
        st.hotspot.guests = vec![Default::default(); 2];
        assert_eq!(hotspot_state(&st), "2 devices");
    }

    #[test]
    fn a_hotspot_shows_its_code_while_others_can_get_in() {
        let mut st = state();
        let height = |st: &State| size(st, Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 }, Quick::Hotspot).1;
        st.hotspot.access = Access { name: "Boat".into(), password: "red-boat".into(), ..Default::default() };
        let off = height(&st);
        st.hotspot.on = true;
        assert!(height(&st) > off + CODE);
        st.hotspot.access = Default::default();
        assert!(height(&st) < off + CODE, "Windows has not told the password");
    }

    #[test]
    fn a_hotspot_folds_at_the_same_place_when_on_and_off() {
        let easel = Easel::new();
        let mut st = state();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let fold = |st: &State| {
            let (w, h) = size(st, ctx, Quick::Hotspot);
            let out = easel.draw(st, ctx, (w, h), |ui| draw(ui, Quick::Hotspot));
            // Below it, the page has the same things at the same distance from its lower edge
            (out.fold.unwrap(), out.body.map_or(h, |(a, _)| h - a.h - 12.0) - out.fold.unwrap())
        };
        for bands in [vec![], vec![Band::Auto, Band::Two]] {
            (st.hotspot.bands, st.hotspot.on) = (bands, false);
            let off = fold(&st);
            st.hotspot.on = true;
            assert_eq!(fold(&st), off);
        }
    }

    #[test]
    fn a_code_is_painted_where_its_cover_will_lie() {
        let (_queue, gfx) = super::super::paper();
        let mut st = state();
        st.hotspot.access = Access { name: "Boat".into(), password: "red-boat".into(), ..Default::default() };
        st.hotspot.on = true;
        // From right to left it has another place, but is the same
        for (scale, rtl) in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0].into_iter().flat_map(|s| [(s, false), (s, true)]) {
            st.rtl = rtl;
            let (wide, mut out) = ((400.0 * scale) as usize, Out::default());
            let seen = gfx.offscreen(wide as u32, (CODE * scale).ceil() as u32, scale, |p| {
                let mut ui = Ui::new(p, &st, Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 });
                body(&mut ui, Quick::Hotspot);
                out = ui.done();
            });
            let (seen, (r, code)) = (seen.unwrap(), out.code.unwrap());
            assert_eq!(r.x > 200.0, rtl);
            let (r, n) = (crate::surface::px(r, scale), code.size + 2);
            let dot = r.w as usize / n;
            assert_eq!((dot * n, r.h), (r.w as usize, r.w), "whole pixels at {scale}");
            let rows: Vec<_> = code.rows().collect();
            for (y, x) in (0..n * dot).flat_map(|y| (0..n * dot).map(move |x| (y, x))) {
                let dark = |x: usize, y: usize| x.min(y) > 0 && x.max(y) <= code.size && rows[y - 1][x - 1];
                let light = seen[((r.y as usize + y) * wide + r.x as usize + x) * 4];
                assert_eq!(light, if dark(x / dot, y / dot) { 0 } else { 255 }, "{x},{y} at {scale}");
            }
        }
    }

    #[test]
    fn a_modem_says_what_it_is_doing() {
        let m = Mobile { on: true, name: "Telecom".into(), kind: "LTE", registered: true, ..Default::default() };
        assert_eq!(mobile_name(&m), "Telecom · LTE");
        assert_eq!(mobile_name(&Mobile { name: String::new(), ..m.clone() }), "LTE");
        assert_eq!(mobile_name(&Mobile { registered: false, ..m.clone() }), "Not connected");
        assert_eq!(mobile_name(&Mobile { on: false, ..m }), "Off");
    }

    #[test]
    fn power_panel_caps_height_for_many_plans() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        st.plans = (0..12).map(|i| smooth_platform::power::Plan { id: i, name: format!("Plan {i}"), active: i == 0 }).collect();
        assert!(size(&st, ctx, Quick::Power).1 <= 520.0);
    }
}
