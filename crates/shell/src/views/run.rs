//! The Run box: the line next to the bar, and beyond it what that line may be going to say
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color};
use smooth_core::config::Edge;
use smooth_core::i18n::tr;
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
    ui.p.fill(b, 9.0, c.track);
    ui.p.stroke(b, 9.0, 1.0, c.line);
    let mut q = b.inset(15.0, 0.0);
    ui.p.icon(g::ENTER, q.cut_right(16.0), 16.0, c.text);
    ui.text(label, q, 13.0, 400, c.text);
    ui.spot(b, label, 9.0, Act::Submit(Field::Run)).tip = Some(format!("{}: Ctrl+Shift+Enter", tr("Run as administrator")));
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
    for (i, l) in st.run.rows.iter().enumerate() {
        let r = cut(st, &mut a, ROW);
        let q = rect(r.x, r.y + 1.5, r.w, r.h - 3.0);
        if i == 0 && st.run.chosen.is_none() {
            ui.out.open = Some(r);
        }
        if st.run.chosen == Some(i) {
            ui.out.ring = Some((q, 12.0));
        } else if st.run.on() == Some(i) {
            ui.p.fill(q, 12.0, c.glow);
        }
        ui.spot(q, &l.text, 12.0, Act::Line(i)).role = Role::Radio(st.run.on() == Some(i));
        if !ui.p.sees(q) {
            continue;
        }
        let mut q = q.inset(15.0, 0.0);
        ui.picture(&l.icon, q.cut_left(PICTURE).center(PICTURE, PICTURE));
        q.cut_left(14.0);
        if l.origin == Origin::Before {
            ui.p.icon(g::HISTORY, q.cut_right(16.0), 16.0, c.dim);
            q.cut_right(12.0);
        }
        // The folder is in the line already
        let name = l.text.rsplit(['\\', '/']).next().filter(|_| matches!(l.origin, Origin::Inside(_)));
        ui.text(name.unwrap_or(&l.text), q, 14.0, 400, c.text);
    }
}
