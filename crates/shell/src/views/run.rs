//! The Run box: the line next to the bar, and beyond it what that line may be going to say
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color};
use smooth_core::config::Edge;
use smooth_core::i18n::{pair, tr};
use smooth_core::run::Origin;
use smooth_core::{rect, Rect};

const W: f32 = 480.0;
const LINE: f32 = 62.0;
const ROW: f32 = 44.0;
const PAD: f32 = 9.0;
/// how many rows there are to be seen, the others are scrolled to
const ROWS: usize = 6;
/// from the edge of the box to its rows
const SIDE: f32 = 8.0;
const PICTURE: f32 = 22.0;
/// how wide the button for an administrator is without its text, how much of that comes after the shield, and how round it is
const SHIELD: f32 = 32.0;
const END: f32 = 8.0;
const ROUND: f32 = 9.0;
pub const RADIUS: f32 = 20.0;

fn beyond(st: &State) -> f32 {
    match st.run.rows.len().min(ROWS) + st.run.trouble.is_some() as usize {
        0 => 0.0,
        n => 2.0 * PAD + n as f32 * ROW,
    }
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W.min(ctx.w - 24.0), (LINE + beyond(st)).min(ctx.h - 24.0))
}
/// cut off the side that is next to the bar
fn cut(st: &State, a: &mut Rect, h: f32) -> Rect {
    if st.cfg.bar.edge == Edge::Bottom {
        a.cut_bottom(h)
    } else {
        a.cut_top(h)
    }
}
/// everything but the line, and as much around it as the box may still have to shrink
pub fn lighter(st: &State, mut a: Rect) -> Rect {
    let line = cut(st, &mut a, LINE);
    let far = 2.0 * PAD + (ROWS + 1) as f32 * ROW;
    let y = if line.y > a.y { a.y - far } else { a.y };
    rect(a.x - far, y, a.w + 2.0 * far, a.h + far)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let below = cut(st, &mut a, LINE);
    if a.h > 0.0 {
        let y = if below.y > a.y { below.y } else { below.bottom() - 1.0 };
        ui.p.fill(rect(a.x, y, a.w, 1.0), 0.0, c.line);
    }
    line(ui, below);
    let mut a = a.inset(SIDE, PAD);
    if let Some(t) = &st.run.trouble {
        let mut r = cut(st, &mut a, ROW).inset(15.0, 0.0);
        ui.p.icon(g::INFO, r.cut_left(PICTURE), 18.0, c.dim);
        r.cut_left(14.0);
        ui.text(t, r, 14.0, 400, c.text);
    }
    if !st.run.rows.is_empty() {
        ui.out.body = Some((a, st.run.rows.len() as f32 * ROW));
        ui.out.upwards = st.cfg.bar.edge == Edge::Bottom;
    }
}
fn line(ui: &mut Ui, r: Rect) {
    let c = ui.c;
    let hint = tr("Program, folder, document or address");
    // All of it is the field, but the button lies on top
    let s = ui.spot(r, hint, 0.0, Act::Field(Field::Run));
    (s.role, s.glow) = (Role::Field, None);
    let mut a = rect(r.x + 21.0, r.y, r.w - 38.0, r.h);
    sign(ui, a.cut_left(24.0));
    a.cut_left(16.0);
    // The sign at its end comes from the font of icons
    let label = tr("Run ↵").trim_end_matches(['↵', ' ']);
    let w = ui.p.measure(label, 13.0, 400) + 55.0;
    let b = a.cut_right(w).center(w, 30.0);
    a.cut_right(12.0);
    ui.edit(a, Field::Run, hint, 14.0);
    ui.plate(b, 9.0, c.track);
    ui.p.stroke(b, 9.0, 1.0, c.line);
    let mut q = b.inset(15.0, 0.0);
    ui.p.icon(g::ENTER, q.cut_right(16.0), 16.0, c.text);
    ui.text(label, q, 13.0, 400, c.text);
    ui.spot(b, label, 9.0, Act::Submit(Field::Run)).tip = Some(as_admin());
}
/// what Shift+Enter does, for a bubble
fn as_admin() -> String {
    pair(tr("Run as administrator"), "Shift+Enter")
}
/// a leaning window with something small in it, as Windows shows for its own box
fn sign(ui: &Ui, r: Rect) {
    const BLUE: Color = rgb(0x1b44b1);
    let a = r.center(20.0, 18.4);
    let ends = [(0.0, BLUE), (0.72, BLUE), (0.92, rgb(0x7141d7))];
    ui.p.leaning(0.22, a.cy(), || {
        let glass = [(0.0, rgb(0x059df5)), (0.8, rgb(0x0eadfe)), (1.0, rgb(0x4ed0ff))];
        ui.p.fill_gradient(rect(a.x, a.y + 2.0, a.w, a.h - 2.0), 2.0, &glass, false);
        ui.p.fill_gradient(rect(a.x, a.y, a.w, 4.4), 1.8, &ends, true);
        let small = rect(a.cx() - 5.6, a.y + 7.2, 11.2, 6.0);
        ui.p.fill_gradient(small, 1.0, &ends, true);
        ui.p.fill_gradient(rect(small.x + 1.3, small.y + 1.2, 8.6, 2.9), 0.6, &[(0.0, Color::WHITE), (1.0, rgb(0xe1e1e1))], false);
    });
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let mut keys = vec![];
    for (i, l) in st.run.rows.iter().enumerate() {
        let r = cut(st, &mut a, ROW);
        let q = rect(r.x, r.y + 1.5, r.w, r.h - 3.0);
        let on = st.run.on() == Some(i);
        if i == 0 && st.run.chosen.is_none() {
            ui.out.open = Some(r);
        }
        if st.run.chosen == Some(i) {
            ui.out.ring = Some((q, 12.0));
        } else if on {
            ui.plate(q, 12.0, c.glow);
        }
        ui.spot(q, &l.text, 12.0, Act::Line(i, false)).role = Role::Radio(on);
        // The folder is in the line already
        let name = l.text.rsplit(['\\', '/']).next().filter(|_| matches!(l.origin, Origin::Inside(_))).unwrap_or(&l.text);
        let mut text = q.inset(15.0, 0.0);
        let picture = text.cut_left(PICTURE).center(PICTURE, PICTURE);
        text.cut_left(14.0);
        let mut key = None;
        // Out of sight as well: a long list is painted in strips, and what the last one says goes for all of it
        if on || st.run.pointed == Some(i) {
            // The line comes first: beside a long one there is only the shield
            let (end, full) = (q.right() - 9.0, ui.p.measure(tr("Run as administrator"), 13.0, 400) + 45.0);
            let w = if ui.p.measure(name, 14.0, 400) + full <= end - text.x - 12.0 { full } else { SHIELD };
            let (b, any) = (rect(end - w, q.cy() - 14.0, w, 28.0), crate::run::program(l));
            if on {
                ui.out.rider = Some(Rider { r: b, round: ROUND, full, end: END, on: any, draw: button });
            }
            key = any.then_some(b);
            keys.extend(key.map(|b| (b, i)));
        }
        if !ui.p.sees(q) {
            continue;
        }
        ui.picture(&l.icon, picture);
        let mut q = text;
        if let Some(b) = key {
            // The one on the chosen row is a picture of its own
            if !on {
                button(ui, b);
            }
            q.w = b.x - 12.0 - q.x;
        } else if l.origin == Origin::Before {
            ui.p.icon(g::HISTORY, q.cut_right(16.0), 16.0, c.dim);
            q.cut_right(12.0);
        }
        ui.text(name, q, 14.0, 400, c.text);
    }
    // Behind all rows, or these would have other places as soon as one is pointed at
    for (b, i) in keys {
        let tip = if st.run.on() == Some(i) { as_admin() } else { tr("Run as administrator").into() };
        ui.spot(b, tr("Run as administrator"), ROUND, Act::Line(i, true)).tip = Some(tip);
    }
}

/// the button for an administrator, with its text if there is room for that
fn button(ui: &Ui, b: Rect) {
    let c = ui.c;
    ui.plate(b, ROUND, c.track);
    ui.p.stroke(b, ROUND, 1.0, c.line);
    let mut a = b.inset(8.0, 0.0);
    ui.p.icon(g::SHIELD, a.cut_left(16.0), 15.0, c.text);
    if b.w > SHIELD {
        a.cut_left(8.0);
        ui.text(tr("Run as administrator"), a, 13.0, 400, c.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    #[test]
    fn a_program_can_be_run_as_administrator() {
        let easel = Easel::new();
        let mut st = state();
        let offer = |text: &str, icon| Offer { text: text.into(), icon, origin: Origin::Before };
        let program = |name: &str| IconRef::App(format!(r"C:\{name}.exe"));
        let long = format!("cmd /k {}", "a long line ".repeat(9));
        st.run.rows = vec![
            offer("cmd", program("cmd")),
            offer(r"C:\Users", IconRef::File(r"C:\Users".into())),
            offer("only Windows knows", IconRef::Glyph(g::WINDOW)),
            offer(&long, program("cmd")),
            offer("example.com", IconRef::Glyph(g::GLOBE)),
        ];
        // The rows with a button, and how wide it is
        let mut keys = |likely, chosen, pointed| {
            (st.run.likely, st.run.chosen, st.run.pointed) = (likely, chosen, pointed);
            let out = easel.draw(&st, screen(1080.0), (W - 2.0 * SIDE, 5.0 * ROW), body);
            let (rows, keys) = out.spots.split_at(5);
            let on = keys.iter().find(|s| matches!(s.act, Act::Line(i, _) if st.run.on() == Some(i))).map(|s| s.r);
            assert_eq!((out.rider.is_some(), out.rider.filter(|b| b.on).map(|b| b.r)), (st.run.on().is_some(), on), "it goes along with what is chosen");
            assert!(rows.iter().enumerate().all(|(i, s)| matches!(s.act, Act::Line(x, false) if x == i)), "the rows keep their places");
            let key = |s: &Spot| match s.act {
                Act::Line(i, true) => {
                    assert!(rows[i].r.contains(s.r.x, s.r.y) && rows[i].r.contains(s.r.right(), s.r.bottom()), "{i}: {:?}", s.r);
                    (i, s.r.w > 100.0, s.tip.as_ref().is_some_and(|t| t.ends_with("Shift+Enter")))
                }
                _ => panic!("{}", s.label),
            };
            keys.iter().map(key).collect::<Vec<_>>()
        };
        assert_eq!(keys(Some(0), None, None), [(0, true, true)]);
        assert_eq!(keys(Some(0), Some(2), None), [(2, true, true)], "what Windows knows may be a program");
        assert_eq!(keys(Some(0), Some(3), None), [(3, false, true)], "a long line leaves room for the shield");
        assert_eq!(keys(Some(0), None, Some(2)), [(0, true, true), (2, true, false)], "the keys take the one that is chosen");
        assert_eq!(keys(Some(0), None, Some(0)).len(), 1);
        for i in [1, 4] {
            assert_eq!(keys(None, Some(i), Some(i)), [], "nobody is asked for that");
        }
        assert_eq!(keys(None, None, None), []);
    }
}
