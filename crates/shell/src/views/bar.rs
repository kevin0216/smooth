//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::bubble::About;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, Edge, Island};
use smooth_core::date::{countdown, minutes, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, short_date, span, tr};
use smooth_core::mobile::Mobile;
use smooth_core::{rect, Rect};
use smooth_platform::power::Battery;

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
pub const SLOT: f32 = 42.0;
/// by how much an island grows to tell something
pub const NOTICE: f32 = 52.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);
/// the battery with its contact, as tall as the digits beside it
pub const BATTERY: (f32, f32) = (20.5, 9.2);
/// sign for mains power, in a box of 1 by 1
const BOLT: [(f32, f32); 6] = [(0.64, 0.0), (0.06, 0.57), (0.46, 0.57), (0.36, 1.0), (0.94, 0.43), (0.54, 0.43)];
/// size of that box, which reaches over the outline
const BOLT_SIZE: (f32, f32) = (9.0, 13.4);
/// battery that is being saved (for a text on a light ground it would be too bright, unlike `warn`)
const SAVING: Color = smooth_core::color::rgb(0xfac80a);
/// the bolt of a slow charger
fn slow(c: &Palette) -> Color {
    if c.dark {
        SAVING
    } else {
        smooth_core::color::rgb(0xe0a000)
    }
}

/// how much processor, memory and disk say about themselves
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Full,
    /// a ring and the number that counts
    Number,
    /// the ring with its sign in it
    Ring,
}
pub fn shrinks(i: Island) -> bool {
    matches!(i, Island::Cpu | Island::Memory | Island::Disk)
}

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
    /// sign in the middle of the space the widest one of its kind takes
    fn sign(&mut self, s: &str, kind: &[String], weight: u16, col: Color) {
        let width = |s: &str| self.sh.measure(s, 13.0, weight, None).0;
        let w = kind.iter().map(|k| width(k)).fold(width(s), f32::max).ceil() + 1.0;
        self.add(w, |ui, r| ui.center(s, r, 13.0, weight, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let w = width(st, sh, ctx, i, Form::Full);
    (st.notice(i).map_or(w, |n| w.max(notice_width(sh, n))), height(st, i))
}
pub fn height(st: &State, i: Island) -> f32 {
    match i {
        Island::Pill => pill_height(st),
        _ if st.notice(i).is_some() => H + NOTICE,
        _ => H,
    }
}
/// how high the row is with everything that is being told
pub fn reach(st: &State) -> f32 {
    // An island ends as far above the edge of the pill as it is lower than that
    let told = st.notices.iter().map(|n| (PILL_H - H) / 2.0 + height(st, n.island));
    told.fold(pill_height(st), f32::max)
}
/// width of what an island always shows
pub fn width(st: &State, sh: &Shared, ctx: Ctx, i: Island, form: Form) -> f32 {
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: if i == Island::Pill { pill_height(st) } else { H } };
    island(&mut f, st, ctx, i, form);
    f.x.ceil()
}
/// what an island says in the space it was given
pub fn form(st: &State, sh: &Shared, ctx: Ctx, i: Island, w: f32) -> Form {
    if !shrinks(i) {
        return Form::Full;
    }
    // Whole pixels may be a little less than what was asked for
    [Form::Full, Form::Number].into_iter().find(|f| width(st, sh, ctx, i, *f) <= w + 1.0).unwrap_or(Form::Ring)
}
pub fn pill_height(st: &State) -> f32 {
    match st.pill() {
        Pill::Toast => 62.0,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, a) = (ui.st, ui.ctx, ui.p.area());
    if st.notice(i).is_none() {
        return usual(ui, i, 0.0);
    }
    // It stays where it was: at the edge of the screen, and in the middle if the island is wider now
    let (more, bottom) = (a.h - H, st.cfg.bar.edge == Edge::Bottom);
    let x = ui.p.snap(rect((a.w - width(st, ui.p.shared(), ctx, i, Form::Full)).max(0.0) / 2.0, 0.0, 1.0, 1.0)).x;
    let y = if bottom { more } else { 0.0 };
    let mut out = Out::default();
    ui.p.inner(rect(0.0, y, a.w, H), |p| {
        let mut ui = Ui::new(p, st, ctx);
        usual(&mut ui, i, x);
        out = ui.out;
    });
    out.shift(0.0, y);
    out.body = Some((rect(0.0, if bottom { 0.0 } else { H }, a.w, more), more));
    ui.out = out;
}
/// what an island always shows, beginning at `x`
fn usual(ui: &mut Ui, i: Island, x: f32) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let (sh, a) = (ui.p.shared(), ui.p.area());
    let form = form(st, sh, ctx, i, a.w);
    if let Some(whole) = whole(st, i) {
        let s = ui.spot(a, &whole.0, a.h / 2.0, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = match i {
            Island::Ai if st.cfg.ai.detail == Detail::Rings => Some(s.detail.clone()),
            _ if form == Form::Ring => Some(s.detail.clone()),
            Island::ShowDesktop => Some(s.label.clone()),
            _ => None,
        };
    }
    island(&mut Flow { ui: Some(ui), sh, c, x, h }, st, ctx, i, form);
}

fn sign(s: Subject, c: &Palette) -> (char, Color) {
    match s {
        Subject::Charger => (g::BOLT, slow(c)),
        Subject::Commit => (g::CHECK, c.accent),
        Subject::Push => (g::UPLOAD, c.accent),
        Subject::Pull => (g::MERGE, c.accent),
        Subject::News => (g::BELL, c.accent),
    }
}
/// room for the words of a notice, which are cut off if they are very long
fn notice_width(sh: &Shared, n: &Notice) -> f32 {
    let w = sh.measure(&n.title, 13.5, 600, None).0.max(sh.measure(&n.text, 12.5, 400, None).0);
    w.clamp(150.0, 330.0).ceil() + 2.0 + 105.0
}
/// what an island tells
pub fn notice(ui: &mut Ui, i: Island) {
    let (st, c, mut a) = (ui.st, ui.c, ui.p.area());
    let Some(n) = st.notice(i) else { return };
    ui.spot(a.inset(6.0, 5.0), &aloud(&n.title, &n.text), 18.0, Act::Notice(i));
    a.cut_left(13.0);
    let (glyph, col) = sign(n.about, &c);
    let tile = a.cut_left(34.0).center(34.0, 34.0);
    ui.p.fill(tile, 11.0, col.alpha(0.2));
    ui.p.icon(glyph, tile, 17.0, col);
    a.cut_left(12.0);
    a.cut_right(10.0);
    ui.icon_button(a.cut_right(28.0).center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoticeDismiss(i));
    a.cut_right(8.0);
    ui.text(&n.title, rect(a.x, a.cy() - 19.0, a.w, 20.0), 13.5, 600, c.text);
    ui.text(&n.text, rect(a.x, a.cy() + 1.0, a.w, 18.0), 12.5, 400, c.dim);
}

/// how busy or full it is, and the sign for it
fn load(st: &State, i: Island) -> (f32, char) {
    let s = &st.stats;
    let part = |used: u64, all: u64| if all > 0 { used as f32 / all as f32 } else { 0.0 };
    match (i, s.disks.first()) {
        (Island::Memory, _) => (part(s.mem_used, s.mem_total), g::MEMORY),
        (Island::Disk, Some(d)) if st.cfg.bar.disk == DiskShows::Activity => (d.busy, g::DISK),
        (Island::Disk, d) => (d.map_or(0.0, |d| part(d.total.saturating_sub(d.free), d.total)), g::DISK),
        _ => (s.cpu, g::CPU),
    }
}
/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {}", d.letter, tr("{} free").replace("{}", &bytes(d.free))),
            DiskShows::Activity => format!("{}: {}", d.letter, tr("{} active").replace("{}", &percent(d.busy))),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        _ => String::new(),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                (
                    format!("{}: {}", t.note.app, aloud(&t.note.title, &t.note.body)),
                    match &t.to {
                        To::Sender | To::Link(_) => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::Panel(w) => Act::Open(w.clone()),
                    },
                )
            }
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            },
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home)),
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::ShowDesktop => Some((super::settings::island_name(i).into(), Act::ShowDesktop)),
        Island::Status | Island::Apps | Island::Tray => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == smooth_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    smooth_core::i18n::percent((v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}{}", bytes(v as u64), tr("/s"))
}

fn gauge(f: &mut Flow, v: f32, glyph: char, round: f32) {
    let c = f.c;
    f.add(round * 2.0 + 2.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), round, 2.4, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, round - 1.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
/// name of the connection in use
pub fn net_name(st: &State) -> &str {
    match &st.net.mobile {
        _ if !st.net.name.is_empty() => &st.net.name,
        // Not every provider says who it is
        Some(m) if m.used => tr("Mobile data"),
        _ if st.net.airplane == Some(true) => tr("Airplane mode"),
        _ => tr("Not connected"),
    }
}
pub fn signal_glyph(m: &Mobile) -> char {
    g::SIGNAL[match m {
        // The sign for no signal is hardly more than a dot
        Mobile { on: false, .. } => 5,
        Mobile { registered: true, .. } => m.bars.clamp(1, 5) as usize,
        _ => 0,
    }]
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        if n.airplane == Some(true) {
            g::AIRPLANE
        } else {
            g::OFFLINE
        }
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
/// battery filled as far as it is charged
pub fn battery(ui: &mut Ui, b: &Battery, r: Rect) {
    let (p, c, st) = (&ui.p, ui.c, ui.st);
    let (line, level) = match b {
        _ if b.percent <= 10 && !b.plugged => (c.bad, c.bad),
        _ if b.saver => (c.dim, SAVING),
        _ if b.plugged => (c.dim, c.good),
        _ => (c.dim, c.text),
    };
    let (one, gap) = (p.whole(1.1), p.whole(0.8));
    // On the line of the text, which lies a little below the middle
    let mut body = p.snap(r.center(BATTERY.0, BATTERY.1).offset(0.0, 0.75));
    let contact = body.cut_right(p.whole(2.0));
    body.cut_right(gap);
    let inside = body.inset(one + gap, one + gap);
    let full = p.snap(rect(inside.x, inside.y, (inside.w * b.percent as f32 / 100.0).max(p.whole(2.0)), inside.h));
    let draw = || {
        // Of a level that ends beside the bolt only crumbs are left, so the whole battery has its colour
        if b.saver || b.plugged {
            p.fill(body, 3.2, if b.saver { SAVING.alpha(0.5) } else { c.good.alpha(0.4) });
        }
        p.fill(contact.inset(0.0, p.whole(body.h * 0.3)), contact.w / 2.0, line);
        p.stroke(body, 3.2, one, line);
        p.fill(full, 1.3, level);
    };
    if b.plugged {
        let at = body.center(BOLT_SIZE.0, BOLT_SIZE.1);
        let bolt = BOLT.map(|(x, y)| (at.x + x * at.w, at.y + y * at.h));
        p.around(r.inset(-1.0, -1.0), &bolt, 1.0, draw);
        match st.drip.slow {
            true if st.look.animations => {
                let r = p.snap(at.inset(-1.0, -1.0));
                ui.out.flash = Some(Flash { r, shape: bolt.iter().map(|(x, y)| (x - r.x, y - r.y)).collect(), col: slow(&c) });
            }
            dripping => p.shape(&bolt, if dripping { slow(&c) } else { c.text }),
        }
    } else {
        draw();
    }
}
/// the battery and its number, where that is wanted
fn charge(f: &mut Flow, st: &State, b: &Battery) {
    let (c, number) = (f.c, smooth_core::i18n::percent(b.percent));
    if st.cfg.bar.battery_percent && st.cfg.bar.battery_percent_below {
        let w = ["88%", &number].iter().map(|s| f.sh.measure(s, 10.0, 600, None).0).fold(BATTERY.0, f32::max).ceil();
        return f.add(w, |ui, r| {
            // Both together stand in the middle, with room for the bolt between them
            battery(ui, b, r.offset(0.0, -5.2));
            ui.center(&number, r.offset(0.0, 6.4), 10.0, 600, c.dim);
        });
    }
    f.add(BATTERY.0, |ui, r| battery(ui, b, r));
    if st.cfg.bar.battery_percent {
        f.gap(5.0);
        f.sized(&number, "88%", 12.5, 400, c.dim);
    }
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island, form: Form) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st, ctx),
        Island::ShowDesktop => return f.add(H, |ui, r| ui.p.icon(g::SCREEN, r, 18.0, c.text)),
        Island::Status => {
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)| part(f, [9.0; 2], label, detail, act, draw);
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            if st.input.matters() {
                let (language, mode) = st.input.signs();
                let mode = mode.zip(st.input.modes());
                // Two signs are a pair: 5 apart, and a click counts for the nearer one
                let between = if language.is_some() && mode.is_some() { 2.5 } else { 9.0 };
                if language.is_some() || mode.is_none() {
                    let name = st.input.method().map_or(String::new(), |m| m.name.clone());
                    part(f, [9.0, between], tr("Input method"), name, Act::Toggle(What::Quick(Quick::Input)), &mut |f| match &language {
                        Some(l) => {
                            let all: Vec<_> = st.input.methods.iter().map(|m| smooth_core::ime::language(m.id.lang, &m.tag)).collect();
                            f.sign(l, &all, if mode.is_some() { 400 } else { 600 }, if mode.is_some() { c.dim } else { c.text });
                        }
                        None => f.icon(g::KEYBOARD, 15.0, c.dim),
                    });
                }
                if let Some((sign, both)) = mode {
                    let native = both[0].1;
                    part(f, [between, 9.0], tr("Input mode"), sign.into(), Act::Native(!native), &mut |f| f.sign(sign, &both.map(|b| b.0.into()), 600, c.text));
                    if let Some(s) = f.ui.as_mut().and_then(|ui| ui.out.spots.last_mut()) {
                        s.role = Role::Toggle(native);
                    }
                }
            }
            let now = format!("{}, {}", net_name(st), percent(st.sound.volume));
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                let online = if st.net.online { c.text } else { c.dim };
                let mobile = st.net.mobile.as_ref().filter(|m| m.registered);
                if let Some(m) = mobile {
                    // Beside another connection it only stands by
                    f.icon(signal_glyph(m), 15.0, if m.used { online } else { c.dim });
                    if m.used && !m.kind.is_empty() {
                        f.gap(3.0);
                        f.text(m.kind, 11.0, 600, c.dim);
                    }
                    f.gap(8.0);
                }
                if !mobile.is_some_and(|m| m.used) {
                    f.icon(net_glyph(st), 15.0, online);
                    f.gap(8.0);
                }
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    charge(f, st, b);
                }
            });
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            chunk(f, tr("Home"), now, Act::Toggle(What::Home), &mut |f| {
                let (time, date) = (st.clock(minutes(st.now)), short_date(day));
                // No time is longer than midnight or noon, so the island does not twitch
                let longest = [0, 12 * 60].map(|m| f.sh.measure(&st.clock(m), 13.0, 600, None).0);
                let w = longest.into_iter().fold(f.sh.measure(&date, 11.0, 400, None).0, f32::max).ceil() + 1.0;
                f.add(w, |ui, r| {
                    ui.center(&time, r.offset(0.0, -6.5), 13.0, 600, c.text);
                    ui.center(&date, r.offset(0.0, 6.5), 11.0, 400, c.dim);
                });
            });
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    let (v, glyph) = load(st, i);
    if form == Form::Ring {
        // As the sign says it all, both are larger
        f.gap(6.0);
        gauge(f, v, glyph, 13.0);
        return f.gap(6.0);
    }
    f.gap(10.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            gauge(f, v, glyph, 11.0);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            if form == Form::Full {
                f.gap(6.0);
                f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
            }
        }
        Island::Cpu if form == Form::Number => {
            gauge(f, v, glyph, 11.0);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
        }
        Island::Cpu => {
            f.icon(glyph, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Disk => {
            gauge(f, v, glyph, 11.0);
            f.gap(8.0);
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    f.text(&bytes(st.stats.disks.first().map_or(0, |d| d.free)), 13.0, 600, c.text);
                    if form == Form::Full {
                        f.gap(5.0);
                        f.text(tr("free"), 12.5, 400, c.dim);
                    }
                }
                DiskShows::Activity => f.sized(&percent(v), "88%", 13.0, 600, c.text),
            }
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", 13.0, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(14.0);
}

/// one of the things to click on an island, with this much room on its left and right
fn part(f: &mut Flow, [left, right]: [f32; 2], label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)) {
    let from = f.x;
    // The clickable area goes under what is drawn, so reserve it first.
    f.gap(left);
    draw(f);
    f.gap(right);
    let r = rect(from, 4.0, f.x - from, f.h - 8.0);
    if let Some(ui) = &mut f.ui {
        let s = ui.spot(r, label, 16.0, act);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = detail;
        if left != right {
            // The light goes around what is drawn, as that is not in the middle
            s.lit = rect(from + left - 5.0, r.y, r.w - left - right + 10.0, r.h);
        }
    }
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size;
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, badge: None, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::System));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows")) };
            let s = ui.spot(r.center(38.0, 34.0), &format!("{name}{open}"), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let icon = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - 1.0, icon, icon);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, badge: st.badge(t), magnify: true });
            if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4), draw: Drawn::Dot(col), badge: None, magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn pill(f: &mut Flow, st: &State) {
    let c = f.c;
    match st.pill() {
        Pill::Idle if !st.cfg.bar.greeting => {
            // As wide as it is high: a circle, and still something to click.
            f.add(PILL_H, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
        }
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.p.icon(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you"),
                _ => plural(n, "agent at work", "agents at work"),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            f.gap(10.0);
            let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
            let shown = w.clamp(60.0, 210.0);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, 6.0, r.w, 18.0), Some(rect(r.x, 23.0, r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(14.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
            f.gap(16.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Bubble(About::Airplane) => {
            let on = st.net.airplane == Some(true);
            f.gap(17.0);
            f.icon(g::AIRPLANE, 16.0, if on { c.accent } else { c.dim });
            f.gap(10.0);
            f.text(tr("Airplane mode"), 13.0, 600, c.text);
            f.gap(8.0);
            f.text(if on { tr("On") } else { tr("Off") }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
        Pill::Bubble(what) => {
            let (glyph, v) = match what {
                About::Volume => (volume_glyph(st), if st.sound.muted { 0.0 } else { st.sound.volume }),
                _ => (g::SUN, st.light.unwrap_or_default()),
            };
            f.gap(16.0);
            f.icon(glyph, 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(start, title) => {
            let min = (start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { tr("in {}").replace("{}", &format!("{min} {}", tr("min"))) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&tr("Code from {}").replace("{}", &k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn show_desktop_is_a_button_without_a_panel() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let st = State::new(Default::default(), look);
        assert!(matches!(whole(&st, Island::ShowDesktop), Some((_, Act::ShowDesktop))));
    }

    /// Only the greeting goes: whatever there is to tell still has its room.
    #[test]
    fn without_a_greeting_a_quiet_pill_is_a_circle() {
        use super::*;
        let fonts = smooth_compose::Gfx::fonts().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let width = |st: &State| size(st, &fonts, Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 }, Island::Pill).0;
        assert!(width(&st) > PILL_H * 2.0);
        st.cfg.bar.greeting = false;
        assert_eq!(width(&st), PILL_H);
        st.bubble = Some((About::Volume, std::time::Instant::now() + std::time::Duration::from_secs(60)));
        assert!(width(&st) > PILL_H * 2.0);
    }

    #[test]
    fn the_signs_of_language_and_mode_stand_close_together() {
        use super::*;
        use smooth_core::ime::{language, Id, Input, Method, Mode};
        let fonts = smooth_compose::Gfx::fonts().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let width = |st: &State| size(st, &fonts, Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 }, Island::Status).0;
        let japanese = Method { id: Id { lang: 0x411, ..Default::default() }, tag: "ja-JP".into(), ..Default::default() };
        // A method alone has only the sign of its mode
        st.input = Input { methods: vec![japanese.clone()], current: Some(0), mode: Some(Mode { open: true, conversion: 9 }) };
        let alone = width(&st);
        st.input.methods.push(japanese);
        let sign = fonts.measure(&language(0x411, "ja-JP"), 13.0, 400, None).0.ceil() + 1.0;
        assert_eq!(width(&st), alone + sign + 5.0);
    }

    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
