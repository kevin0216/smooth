//! The phone: what its island says, and the panel with the ways into Phone Link.
use super::bar::utc;
use crate::state::*;
use crate::ui::*;
use smooth_core::bluetooth::DeviceKind;
use smooth_core::color::{Color, Palette};
use smooth_core::date::{minutes, Date};
use smooth_core::i18n::{comma, percent, short_date, tr};
use smooth_core::phone::{Link, Over, Phone, Recent, Sign, OPEN};
use smooth_core::{rect, Rect};
use smooth_platform::phone::FAMILY;
use smooth_platform::util::to_local;

const PAD: f32 = 18.0;
const GAP: f32 = 8.0;
/// the phone, with a screen that is as high as twice its width
const HEAD: f32 = 64.0;
/// the signs below its name, and how large each is
const SIGNS: f32 = 24.0;
const SIGN: f32 = 16.0;
const WAY: f32 = 44.0;
const FOOT: f32 = 36.0;
const HEADING: f32 = 30.0;
/// what has happened is listed up to here; there is more of it in Phone Link
const MOST: usize = 5;
/// After so many seconds one should know when all of this was true, and after so many it hardly is any more
const WHILE: i64 = 10 * 60;
const OLD: i64 = 60 * 60;
/// Phone Link in the store
const STORE: &str = "ms-windows-store://pdp/?productid=9NMPJ99VJBWV";

/// Phone Link, as Windows calls it
pub fn link_name(st: &State) -> &str {
    st.apps.iter().find(|a| a.id.starts_with(FAMILY)).map_or("Phone Link", |a| &a.name)
}
/// the phone, and whether it can be reached at the moment
pub fn phone(st: &State) -> Option<(&Phone, bool)> {
    let p = st.phone.card.phone.as_ref()?;
    Some((p, p.near && utc(st) - st.phone.at < OLD))
}
/// how full its battery is, and the colour of that
pub fn charge(st: &State, c: &Palette) -> (f32, Color) {
    let Some((p, near)) = phone(st) else { return (0.0, c.track) };
    let col = match p.battery.unwrap_or(0) {
        _ if !near => c.faint,
        _ if p.charging => c.good,
        0..=10 => c.bad,
        11..=20 => c.warn,
        _ => c.accent,
    };
    (p.battery.unwrap_or(0) as f32 / 100.0, col)
}
/// All of that in words. Nobody's messages are among them: this is what the island says on the bar
pub fn detail(st: &State) -> String {
    let Some((p, near)) = phone(st) else { return String::new() };
    let ties = ties(st, p, near).into_iter().map(|t| t.words);
    let all = [p.name.clone()].into_iter().chain(ties).chain(p.battery.map(percent)).chain(since(st));
    all.filter(|s| !s.is_empty()).collect::<Vec<_>>().join(comma())
}
/// Whether Windows is connected to it by Bluetooth. The card only says whether Bluetooth is on
fn paired(st: &State, p: &Phone) -> bool {
    let phones = || st.net.devices.iter().filter(|d| d.kind == DeviceKind::Phone);
    // If none is called like that it goes by another name there
    let named = phones().any(|d| d.name == p.name);
    phones().any(|d| d.connected && (!named || d.name == p.name))
}
/// a connection as a sign
struct Tie {
    glyph: char,
    /// how far it reaches to each side of its middle
    half: f32,
    up: bool,
    /// it is what connects the phone with this computer
    used: bool,
    words: String,
    to: Option<String>,
}
fn ties(st: &State, p: &Phone, near: bool) -> Vec<Tie> {
    let paired = paired(st, p);
    let tie = |l: &Link| {
        let used = if l.over == Over::Bluetooth { paired } else { l.up && near };
        let (glyph, half) = match l.over {
            Over::Bluetooth => (g::BLUETOOTH, 4.5),
            _ if !l.up => (g::OFFLINE, 8.0),
            Over::Network => (g::LINKED, 8.0),
            Over::Wifi(glyph) | Over::Mobile(glyph) => (glyph, 8.0),
        };
        let words = if used && paired && l.over == Over::Bluetooth { format!("Bluetooth · {}", tr("Connected")) } else { words(l).into() };
        Tie { glyph, half, up: l.up && near || used, used, words, to: l.to.clone() }
    };
    let known = p.links.iter().any(|l| l.over == Over::Bluetooth);
    let own = Link { over: Over::Bluetooth, ..Default::default() };
    // The card may not tell about Bluetooth
    p.links.iter().chain((paired && !known).then_some(&own)).map(tie).collect()
}
/// the battery with as many of its ten cells full, and a bolt or a leaf beside them
fn cells(p: &Phone, percent: u32) -> char {
    let empty = match p {
        _ if p.charging => 0xEBAB,
        _ if p.saving => 0xEBB6,
        _ => 0xEBA0,
    };
    char::from_u32(empty + (percent + 5) / 10).unwrap_or_default()
}
fn words(l: &Link) -> &str {
    match l.words.as_str() {
        "" if l.up => tr("Connected"),
        "" => tr("Not connected"),
        w => w,
    }
}
/// when Phone Link has said so, if that was a while ago
fn since(st: &State) -> Option<String> {
    let (at, now) = (st.phone.at, utc(st));
    let ([at, today], late) = ([at, now].map(to_local), now - at > WHILE);
    late.then(|| {
        let time = st.clock(minutes(at));
        tr("as of {}").replace("{}", &if Date::of(at) == Date::of(today) { time } else { format!("{} {time}", short_date(Date::of(at))) })
    })
}

fn row(r: &Recent) -> f32 {
    if r.lines.len() > 1 {
        62.0
    } else {
        48.0
    }
}
/// as much of what has happened as there is room for
fn fitting(p: &Phone, room: f32) -> impl Iterator<Item = &Recent> {
    let mut left = room;
    p.recent.iter().take(MOST).take_while(move |r| {
        left -= row(r);
        left >= 0.0
    })
}
fn ways_height(p: &Phone) -> f32 {
    p.ways.len().div_ceil(2) as f32 * (WAY + GAP)
}
/// `max`: as high as that at most
pub fn size(st: &State, max: f32) -> (f32, f32) {
    let Some((p, _)) = phone(st) else { return (360.0, 200.0) };
    let h = PAD * 2.0 + HEAD + 14.0 + ways_height(p) + FOOT + GAP;
    let list = match p.recent.is_empty() {
        true if p.nothing.is_empty() => 0.0,
        true => HEADING + 26.0,
        false => HEADING + fitting(p, max - h - HEADING).map(row).sum::<f32>(),
    };
    (380.0, (h + list).min(max))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut foot = a.cut_bottom(FOOT);
    let open = tr("Open {}").replace("{}", link_name(st));
    let Some((p, near)) = phone(st) else {
        let begin = &st.phone.card.begin;
        if st.phone.here == Some(false) {
            ui.empty(a, g::PHONE, &tr("{} is not on this computer").replace("{}", link_name(st)), "");
            ui.button(foot, None, "Microsoft Store", Kind::Normal, Act::Url(STORE.into()));
        } else if begin.is_empty() {
            ui.empty(a, g::PHONE, tr("Nothing to show yet"), "");
            ui.button(foot, None, &open, Kind::Normal, Act::Url(OPEN.into()));
        } else {
            ui.empty(a, g::PHONE, tr("No phone is linked yet"), if begin.len() > 1 { tr("Choose what kind yours is") } else { "" });
            for (r, w) in foot.columns(begin.len(), GAP).into_iter().zip(begin) {
                ui.button(r, None, &w.name, Kind::Normal, Act::Url(w.to.clone()));
            }
        }
        return;
    };
    head(ui, a.cut_top(HEAD), p, near);
    a.cut_top(14.0);
    let all = a.cut_top(ways_height(p));
    for (i, w) in p.ways.iter().enumerate() {
        let half = (all.w - GAP) / 2.0;
        // The last one of an odd number has the whole row
        let wide = if i % 2 == 0 && i + 1 == p.ways.len() { all.w } else { half };
        let r = rect(all.x + (i % 2) as f32 * (half + GAP), all.y + (i / 2) as f32 * (WAY + GAP), wide, WAY);
        ui.p.fill(r, 13.0, c.card);
        let mut q = r.inset(13.0, 0.0);
        sign(ui, w.sign, q.cut_left(20.0).center(20.0, 20.0), g::PHONE);
        q.cut_left(11.0);
        if w.new {
            let dot = q.cut_right(7.0);
            ui.p.circle(dot.cx(), dot.cy(), 3.5, c.accent);
            q.cut_right(6.0);
        }
        ui.text(&w.name, q, 13.0, 600, c.text);
        let s = ui.spot(r, &w.name, 13.0, Act::Url(w.to.clone()));
        s.detail = if w.new { tr("Something new").into() } else { String::new() };
    }
    let to = p.to.clone().unwrap_or(OPEN.into());
    ui.button(foot.cut_bottom(FOOT), None, &open, Kind::Normal, Act::Url(to));
    a.cut_bottom(GAP);
    if p.recent.is_empty() && p.nothing.is_empty() {
        return;
    }
    ui.text(&p.heading, a.cut_top(HEADING), 12.5, 600, c.dim);
    if p.recent.is_empty() {
        ui.text(&p.nothing, a.cut_top(26.0), 12.5, 400, c.faint);
    }
    // Whole pixels may be a little less than what was asked for
    for x in fitting(p, a.h + 1.0) {
        let mut r = a.cut_top(row(x));
        let hit = r.inset(-8.0, 1.0);
        let label = aloud(&x.title, &x.lines.join(", "));
        match &x.to {
            Some(to) => drop(ui.spot(hit, &label, 12.0, Act::Url(to.clone()))),
            None => ui.reading(hit, &label),
        }
        let face = r.cut_left(32.0).center(32.0, 32.0);
        match (x.person, picture(ui, x.sign)) {
            (true, Some(b)) => ui.p.image(&b, face, 16.0, 1.0),
            _ => sign(ui, x.sign, face, g::BELL),
        }
        r.cut_left(12.0);
        let lines = x.lines.len().min(2) as f32;
        let mut q = r.center(r.w, 19.0 + lines * 16.0);
        ui.text(&x.title, q.cut_top(19.0), 13.0, 600, c.text);
        for l in x.lines.iter().take(2) {
            ui.text(l, q.cut_top(16.0), 12.0, 400, c.dim);
        }
    }
}
/// the phone with its wallpaper, how it is connected, and its battery
fn head(ui: &mut Ui, mut h: Rect, p: &Phone, near: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.reading(h, &detail(st));
    let body = h.cut_left(34.0);
    match p.face.and_then(|n| st.phone.picture(n)) {
        Some(b) => {
            ui.p.image(&b, body.inset(2.6, 2.6), 5.6, if near { 1.0 } else { 0.5 });
            ui.p.stroke(body, 8.0, 1.6, c.dim);
        }
        None => {
            ui.p.fill(body, 8.0, c.card);
            ui.p.icon(g::PHONE, body, 18.0, c.dim);
        }
    }
    h.cut_left(14.0);
    let (mut ties, since) = (ties(st, p, near), since(st));
    ties.sort_by_key(|t| t.glyph != g::BLUETOOTH);
    let row = if ties.is_empty() && p.battery.is_none() { 0.0 } else { SIGNS };
    let mut q = h.center(h.w, 21.0 + row + since.iter().len() as f32 * 16.0);
    ui.text(if p.name.is_empty() { tr("Phone") } else { &p.name }, q.cut_top(21.0), 15.0, 600, c.text);
    let mut line = q.cut_top(row);
    // That nothing connects the phone is worth a few words
    let lost = !p.near && ties.iter().all(|t| !t.up);
    for (i, t) in ties.iter().enumerate() {
        let col = match t {
            _ if t.up => c.text,
            Tie { to: Some(_), .. } => c.accent,
            _ => c.faint,
        };
        let from = line;
        let r = line.cut_left(2.0 * t.half + if t.used { 9.0 } else { 0.0 });
        ui.p.icon(t.glyph, r, SIGN, col);
        if t.used {
            for x in [r.x + 1.25, r.right() - 1.25] {
                ui.p.circle(x, r.cy(), 1.25, col);
            }
        }
        if lost && i + 1 == ties.len() {
            line.cut_left(7.0);
            let wide = ui.p.measure(&t.words, 12.5, 400) + 1.0;
            ui.text(&t.words, line.cut_left(wide.min(line.w - 70.0)), 12.5, 400, col);
        }
        let r = rect(from.x, from.y, line.x - from.x, from.h).inset(-4.0, 0.0);
        match &t.to {
            Some(to) => drop(ui.spot(r, &t.words, 8.0, Act::Url(to.clone()))),
            None => ui.reading(r, &t.words),
        }
        ui.out.spots.last_mut().unwrap().tip = Some(t.words.clone());
        line.cut_left(9.0);
    }
    if let Some(n) = p.battery {
        let col = match charge(st, &c).1 {
            col if col == c.accent => c.text,
            col => col,
        };
        ui.p.icon(cells(p, n), line.cut_left(SIGN + 1.0), SIGN + 1.0, col);
        line.cut_left(6.0);
        ui.text(&percent(n), line, 13.0, 400, if near { c.text } else { c.dim });
    }
    if let Some(s) = since {
        ui.text(&s, q, 12.0, 400, c.faint);
    }
}

fn picture(ui: &Ui, s: Sign) -> Option<std::rc::Rc<smooth_compose::Bitmap>> {
    let Sign::Picture(light, dark) = s else { return None };
    ui.st.phone.picture(if ui.c.dark { dark } else { light })
}
/// what the card shows for something, or else a glyph of ours
fn sign(ui: &Ui, s: Sign, r: Rect, otherwise: char) {
    match (picture(ui, s), s) {
        (Some(b), _) => ui.p.image_fit(&b, r, 1.0),
        (None, Sign::Glyph(glyph)) => ui.p.icon(glyph, r, 18.0, ui.c.text),
        _ => ui.p.icon(otherwise, r, 18.0, ui.c.dim),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::bar;
    use smooth_core::bluetooth::Bluetooth;
    use smooth_core::config::Island;
    use smooth_core::phone::{Card, Way};

    const CTX: Ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
    /// a phone on which so many things have happened
    fn state(recent: usize) -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let to = |place: String| format!("{OPEN}{place}");
        let way = |name: &str| Way { name: name.into(), sign: Sign::None, to: to(name.into()), new: true };
        let happened = |i| Recent { title: format!("Ola {i}"), lines: vec!["now".into(), "Where is the boat?".into()], sign: Sign::None, person: true, to: Some(to(format!("chat{i}"))) };
        let phone = Phone {
            name: "Ada's phone".into(),
            battery: Some(85),
            near: true,
            links: [("", Over::Network, true), ("Bluetooth is off for the moment", Over::Bluetooth, false)]
                .map(|(words, over, up)| Link { words: words.into(), over, up, to: Some(to(format!("up={up}"))) })
                .into(),
            ways: ["Messages", "Calls", "Photos"].map(way).into(),
            heading: "Recent".into(),
            nothing: "Quiet".into(),
            recent: (0..recent).map(happened).collect(),
            ..Default::default()
        };
        st.phone = PhoneLink { here: Some(true), card: Card { phone: Some(phone), ..Default::default() }, at: utc(&st), ..Default::default() };
        st
    }
    fn drawn(gfx: &smooth_compose::Gfx, st: &State, (w, h): (f32, f32), view: impl Fn(&mut Ui)) -> Vec<Spot> {
        let mut spots = vec![];
        let page = |p: &mut smooth_compose::Painter| {
            let mut ui = Ui::new(p, st, CTX);
            view(&mut ui);
            spots = std::mem::take(&mut ui.out.spots);
        };
        gfx.offscreen(w as u32, h as u32, 1.0, |p| p.inner(rect(0.0, 0.0, w, h), page)).unwrap();
        spots
    }
    fn url(s: &Spot) -> &str {
        match &s.act {
            Act::Url(to) => to,
            _ => "",
        }
    }

    #[test]
    fn nobody_reads_messages_on_the_bar() {
        let (_queue, gfx) = crate::views::paper();
        let st = state(3);
        let size = |st: &State| bar::size(st, &gfx.shared, CTX, Island::Phone);
        assert_eq!(size(&st), size(&state(0)));
        for s in drawn(&gfx, &st, size(&st), |ui| bar::draw(ui, Island::Phone)) {
            assert_eq!((s.label.as_str(), s.detail.as_str(), s.tip), ("Phone", "Ada's phone, Connected, Bluetooth is off for the moment, 85%", None));
        }
    }

    #[test]
    fn an_old_card_says_so() {
        let mut st = state(0);
        let c = st.pal;
        let mut after = |s: i64| {
            st.phone.at = utc(&st) - s;
            (phone(&st).unwrap().1, charge(&st, &c).1 == c.faint, detail(&st).contains("as of "))
        };
        assert_eq!(after(WHILE - 60), (true, false, false));
        assert_eq!(after(WHILE + 60), (true, false, true));
        assert_eq!(after(OLD + 60), (false, true, true));
    }

    #[test]
    fn two_dots_are_beside_what_connects_it() {
        let mut st = state(0);
        let dots = |st: &State| {
            let (p, near) = phone(st).unwrap();
            ties(st, p, near).into_iter().map(|t| (t.glyph, t.used, t.words)).collect::<Vec<_>>()
        };
        let over = |used| (g::LINKED, used, "Connected".to_string());
        assert_eq!(dots(&st), [over(true), (g::BLUETOOTH, false, "Bluetooth is off for the moment".into())]);
        let device = |name: &str, kind| Bluetooth { name: name.into(), connected: true, kind, ..Default::default() };
        let mut with = |devices: Vec<Bluetooth>| {
            st.net.devices = devices;
            dots(&st)[1].1
        };
        assert!(!with(vec![device("Ada's phone", DeviceKind::Headphones)]));
        assert!(with(vec![device("Another name", DeviceKind::Phone)]));
        // Of two phones it is the one that is called like that
        let away = Bluetooth { connected: false, ..device("Ada's phone", DeviceKind::Phone) };
        assert!(!with(vec![device("Ola's phone", DeviceKind::Phone), away]));
        assert!(with(vec![device("Ada's phone", DeviceKind::Phone)]));
        // Windows knows that at any time, and Phone Link may not tell about Bluetooth at all
        st.phone.at -= OLD + 60;
        let connected = (g::BLUETOOTH, true, "Bluetooth · Connected".to_string());
        assert_eq!(dots(&st), [over(false), connected.clone()]);
        st.phone.card.phone.as_mut().unwrap().links.clear();
        assert_eq!(dots(&st), [connected]);
        st.net.devices.clear();
        assert!(dots(&st).is_empty());
    }

    #[test]
    fn a_battery_looks_as_full_as_it_is() {
        let of = |charging, saving, percent| cells(&Phone { charging, saving, ..Default::default() }, percent);
        assert_eq!([0, 4, 5, 85, 100].map(|n| of(false, false, n)), ['\u{eba0}', '\u{eba0}', '\u{eba1}', '\u{eba9}', '\u{ebaa}']);
        assert_eq!((of(false, true, 54), of(true, true, 48), of(true, false, 100)), ('\u{ebbb}', '\u{ebb0}', '\u{ebb5}'));
    }

    #[test]
    fn every_place_on_the_card_can_be_clicked() {
        let (_queue, gfx) = crate::views::paper();
        for (happened, most) in [(0, 900.0), (3, 900.0), (3, 330.0), (9, 900.0), (9, 400.0)] {
            let st = state(happened);
            let (w, h) = size(&st, most);
            assert!(h <= most);
            let spots = drawn(&gfx, &st, (w, h), draw);
            let on_top = |x: f32, y: f32| spots.iter().rfind(|s| s.r.contains(x, y)).map(url);
            for s in spots.iter().filter(|s| !url(s).is_empty()) {
                assert!(s.r.x >= 0.0 && s.r.y >= 0.0 && s.r.right() <= w && s.r.bottom() <= h, "{} is outside", s.label);
                assert_eq!(on_top(s.r.cx(), s.r.cy()), Some(url(s)), "something lies on {}", s.label);
            }
            // Two connections, three ways and the button are always there
            let chats = spots.iter().filter(|s| url(s).contains("chat")).count();
            assert_eq!(spots.iter().filter(|s| !url(s).is_empty()).count(), 6 + chats);
            assert!(if most > 800.0 { chats == happened.min(MOST) } else { chats < happened }, "{chats} of {happened} in {most}");
        }
    }

    #[test]
    fn a_card_nobody_understands_still_leads_to_phone_link() {
        let (_queue, gfx) = crate::views::paper();
        let mut st = state(0);
        let mut opens = |here, phone: Option<Phone>| {
            st.phone.here = here;
            st.phone.card.phone = phone;
            let spots = drawn(&gfx, &st, bar::size(&st, &gfx.shared, CTX, Island::Phone), |ui| bar::draw(ui, Island::Phone));
            let at_once = url(&spots[0]) == OPEN;
            let panel = drawn(&gfx, &st, size(&st, 900.0), draw);
            (at_once, panel.iter().any(|s| url(s) == OPEN), panel.iter().any(|s| url(s) == STORE))
        };
        assert_eq!(opens(Some(true), None), (true, true, false));
        assert_eq!(opens(Some(true), Some(Phone::default())), (false, true, false));
        assert_eq!(opens(Some(false), None), (false, false, true));
    }
}
