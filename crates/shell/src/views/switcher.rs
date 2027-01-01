//! Alt+Tab: live pictures of all windows side by side, numbered, found by typing
use crate::layout::strip;
use crate::state::*;
use crate::ui::*;
use smooth_compose::deck::{self, Card, Hand, DIM};
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Painter};
use smooth_core::color::Color;
use smooth_core::config::SwitcherAt;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

/// from the edge of the panel to the cards, from card to card, and from the edge of a card to its picture
const PAD: f32 = 15.0;
const GAP: f32 = 4.0;
const INSET: f32 = 6.0;
/// what is below a picture, and below the cards
const NAMES: f32 = 52.5;
const LINE: f32 = 50.0;
/// no card is wider than this, and as long as none is narrower than that they stay in one row
const WIDE: f32 = 264.0;
const NARROW: f32 = 200.0;
/// how much of the screen they may take
const SHARE: (f32, f32) = (0.94, 0.8);
/// corners of a card; those of its picture and of the panel run alongside
const ROUND: f32 = 19.0;
pub const RADIUS: f32 = ROUND + PAD;
/// ends of the line below the cards: where its text begins, and what is free on the right
const TEXT: f32 = 50.0;
const END: f32 = 26.0;
/// between the keys there
const NEXT: f32 = 6.0;

/// place of the picture on a card of this width
fn shot(w: f32) -> Rect {
    rect(INSET, INSET, w - 2.0 * INSET, (w - 2.0 * INSET) / 1.6)
}
/// place of the button that closes the window
fn button(w: f32) -> Rect {
    rect(w - 38.0, 12.0, 26.0, 26.0)
}
fn height(w: f32) -> f32 {
    shot(w).bottom() + NAMES
}

/// the screen without an upright bar, if they are next to that
fn beside(st: &State, ctx: Ctx) -> Ctx {
    let bar = st.cfg.bar.edge.upright() && st.cfg.switcher.place == SwitcherAt::Bar;
    Ctx { w: ctx.w - if bar { strip(st) + 16.0 } else { 0.0 }, ..ctx }
}
/// Columns for `n` windows on this screen, and how wide their cards are: one row while there is something to see on them,
/// then as few rows as possible
fn grid(n: usize, ctx: Ctx) -> (usize, f32) {
    let n = n.max(1);
    let room = (ctx.w * SHARE.0 - 2.0 * PAD + GAP, ctx.h * SHARE.1 - PAD - LINE + GAP);
    let card = |cols: usize| {
        let high = room.1 / n.div_ceil(cols) as f32 - GAP;
        (room.0 / cols as f32 - GAP).min((high - INSET - NAMES) * 1.6 + 2.0 * INSET).min(WIDE)
    };
    let few = (1..=n).map(|rows| n.div_ceil(rows)).find(|c| card(*c) >= NARROW);
    // Too many for that: as large as they can be
    let cols = few.or_else(|| (1..=n).max_by(|a, b| card(*a).total_cmp(&card(*b)))).unwrap_or(1);
    (cols, card(cols))
}

/// Column and row of the `i`th of `n` windows. A last row that is not full stands in the middle.
fn cell(i: usize, n: usize, cols: usize) -> (f32, f32) {
    let row = i / cols;
    let free = cols - (n - row * cols).min(cols);
    ((i % cols) as f32 + free as f32 / 2.0, row as f32)
}

/// Keys and what they do, a key with `true`
fn keys() -> [(bool, &'static str); 10] {
    let (key, word) = (true, false);
    [(key, "Tab"), (word, tr("next")), (key, "1"), (word, "–"), (key, "9"), (word, tr("jump")), (key, tr("Del")), (word, tr("close")), (key, tr("Esc")), (word, tr("cancel"))]
}
/// How wide one of them is
fn width(sh: &Shared, (key, s): (bool, &str)) -> f32 {
    if key {
        sh.measure(s, 12.0, 600, None).0 + 13.0
    } else {
        sh.measure(s, 12.5, 400, None).0
    }
}
fn widths(sh: &Shared) -> f32 {
    keys().map(|k| width(sh, k) + NEXT).iter().sum::<f32>() - NEXT
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let (n, ctx) = (st.switch.len().max(1), beside(st, ctx));
    let (cols, w) = grid(n, ctx);
    let row = |cols: usize, w: f32| cols as f32 * (w + GAP) - GAP + 2.0 * PAD;
    // The line below stays readable, however few windows there are
    let line = TEXT + sh.measure(tr("Type to find a window"), 13.0, 400, None).0 + 28.0 + widths(sh) + END;
    let least = row(2, WIDE).max(line).min(ctx.w * SHARE.0);
    (row(cols, w).max(least), PAD + n.div_ceil(cols) as f32 * (height(w) + GAP) - GAP + LINE)
}

/// what a card says about its window
#[derive(Hash)]
struct Face<'a> {
    number: usize,
    title: &'a str,
    app: String,
    id: &'a str,
    minimized: bool,
    /// its button is pointed at
    hot: bool,
    /// a click would hit it, although pointing at it does not choose it
    pointed: bool,
    dark: bool,
    contrast: bool,
}

impl Face<'_> {
    fn of(st: &State, i: usize) -> Option<Face<'_>> {
        let hwnd = st.switch.get(i)?;
        let w = st.wins.iter().find(|w| w.hwnd == *hwnd)?;
        let id = st.owner.get(hwnd).map_or("", |o| o.as_str());
        let (app, pointed) = (st.app_name(id), st.cfg.switcher.by_click && st.pointed == Some(*hwnd));
        Some(Face { number: i + 1, title: &w.title, app, id, minimized: w.minimized, hot: st.hot == Some(*hwnd), pointed, dark: st.pal.dark, contrast: st.pal.edge.is_some() })
    }
    /// Another one whenever the card looks different
    fn mark(&self, st: &State) -> u64 {
        let mut h = DefaultHasher::new();
        self.hash(&mut h);
        st.app_icon(self.id).map(|b| Rc::as_ptr(&b) as usize).hash(&mut h);
        h.finish()
    }
}

/// Paint what card `i` has besides the live picture, which some windows do not have. `k`: how bright
pub fn face(p: &mut Painter, st: &State, i: usize, pictured: bool, k: f32) {
    let Some(f) = Face::of(st, i) else { return };
    p.mirror(st.rtl);
    let (p, a, mut c) = (&*p, p.area(), st.pal);
    for col in [&mut c.text, &mut c.dim, &mut c.track] {
        col.a *= k;
    }
    let icon = |r: Rect| match st.app_icon(f.id) {
        Some(b) => p.image_fit(&b, r, k),
        None => letter(p, &c, &f.app, r),
    };
    let shot = shot(a.w);
    if !pictured {
        let s = (shot.h * 0.4).min(60.0);
        icon(shot.center(s, s));
    }
    if f.pointed {
        // The light that is under everything else would be behind the picture
        match c.edge {
            Some(e) => p.stroke(a, ROUND, 1.0, e),
            None => p.fill(a, ROUND, c.glow),
        }
    }
    // On a picture of any colour, so not in those of the theme
    if f.number < 10 {
        let r = rect(shot.x + 5.5, shot.y + 5.5, 22.0, 22.0);
        p.fill(r, 7.0, Color::BLACK.alpha(0.65 * k));
        p.text(&f.number.to_string(), r, Ui::style(12.0, 600, Color::WHITE.alpha(k), Align::Center));
    }
    let (bg, fg) = if f.hot { (Color::WHITE.alpha(0.92 * k), Color::BLACK) } else { (Color::BLACK.alpha(0.7 * k), Color::WHITE) };
    let r = button(a.w);
    p.fill(r, r.h / 2.0, bg);
    p.icon(g::CLOSE, r, 10.0, fg.alpha(0.9 * k));

    let y = shot.bottom();
    icon(rect(9.0, y + 12.0, 24.0, 24.0));
    let row = |y: f32| rect(42.0, y - 10.0, a.w - 51.0, 20.0);
    p.text(if f.title.is_empty() { &f.app } else { f.title }, row(y + 16.0), Ui::style(13.0, 600, c.text, Align::Left));
    let app = if f.minimized { format!("{} · {}", f.app, tr("minimised")) } else { f.app.clone() };
    p.text(&app, row(y + 33.5), Ui::style(12.5, 400, c.dim, Align::Left));
}

/// What has been typed, and which keys there are
fn line(ui: &Ui, r: Rect) {
    let (sh, c, typed) = (ui.p.shared(), ui.c, ui.st.query(Field::Filter));
    let (s, weight, tone) = if typed.is_empty() { (tr("Type to find a window"), 400, c.faint) } else { (&*typed, 600, c.text) };
    let row = |x: f32, w: f32| rect(x, r.y + 9.5, w, 20.0);
    ui.p.icon(g::SEARCH, row(r.x + 23.5, 20.0), 13.0, tone);
    let (from, to) = (r.x + TEXT, r.right() - END);
    let mut x = to - widths(sh);
    // The keys make way for a long text
    let both = from + sh.measure(s, 13.0, weight, None).0 + 16.0 < x;
    ui.text(s, row(from, if both { x - from } else { to - from }), 13.0, weight, tone);
    for (key, s) in keys().into_iter().filter(|_| both) {
        let w = width(sh, (key, s));
        if key {
            ui.plate(row(x, w).inset(0.0, 0.5), 6.0, c.well);
            ui.center(s, row(x, w), 12.0, 600, c.dim);
        } else {
            ui.text(s, row(x, w + 1.0), 12.5, 400, c.faint);
        }
        x += w + NEXT;
    }
}

/// The cards of all windows, at their places on the page
pub fn hand(st: &State, ctx: Ctx) -> Hand {
    let n = st.switch.len();
    let (cols, w) = grid(n, beside(st, ctx));
    let card = |(i, hwnd): (usize, &isize)| {
        let (x, y) = cell(i, n, cols);
        let at = rect(PAD + x * (w + GAP), PAD + y * (height(w) + GAP), w, height(w));
        Card { win: *hwnd, at, shot: shot(w), face: Face::of(st, i).map_or(0, |f| f.mark(st)), chosen: i == st.selected }
    };
    let cards: Vec<Card> = st.switch.iter().enumerate().map(card).collect();
    let ring = cards.iter().find(|c| c.chosen).map(|c| (c.at, ROUND));
    Hand { cards, round: ROUND - INSET, ring }
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    line(ui, a.cut_bottom(LINE));
    if st.switch.is_empty() {
        return ui.empty(a, g::WINDOW, tr("No windows"), if st.query(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let hand = hand(st, ui.ctx);
    for (i, c) in hand.cards.iter().enumerate() {
        let s = ui.spot(c.at, Face::of(st, i).map_or("", |f| f.title), ROUND, Act::Window(c.win));
        (s.role, s.glow) = (Role::Radio(c.chosen), None);
    }
    // After all cards, whose places in the list count
    for (i, c) in hand.cards.iter().enumerate() {
        let label = format!("{} {}", tr("Close"), ui.out.spots[i].label);
        ui.spot(button(c.at.w).offset(c.at.x, c.at.y), &label, ROUND, Act::CloseWindow(c.win)).glow = None;
    }
    if deck::works() {
        ui.out.hand = Some(hand);
        return;
    }
    for (i, c) in hand.cards.iter().enumerate() {
        ui.p.inner(c.at, |p| face(p, st, i, false, if c.chosen { 1.0 } else { DIM }));
        // Nothing of ours is above such a picture, so it leaves number and button free
        let mut r = c.shot.offset(c.at.x, c.at.y);
        r.cut_top(34.0);
        ui.out.thumbs.push((c.win, r));
    }
    ui.out.ring = hand.ring;
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Edge;
    use smooth_platform::wins::Win;

    fn state(n: isize) -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for hwnd in 1..=n {
            st.wins.push(Win { hwnd, title: format!("Window {hwnd}"), aumid: String::new(), exe: String::new(), pid: 1, minimized: hwnd % 2 == 0, monitor: 0 });
            st.switch.push(hwnd);
        }
        st
    }
    fn screen(w: f32, h: f32) -> Ctx {
        Ctx { apps: 0, monitor: 0, w, h }
    }
    fn drawn(st: &State, ctx: Ctx) -> Out {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        crate::ui::tests::Easel::new().draw(st, ctx, size(st, &sh, ctx), draw)
    }

    #[test]
    fn minimized_windows_have_a_picture_too() {
        let out = drawn(&state(2), screen(1920.0, 1080.0));
        assert_eq!(out.hand.unwrap().cards.iter().map(|c| c.win).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn cards_made_ahead_are_those_of_the_page() {
        let (sh, ctx) = (smooth_compose::Gfx::fonts().unwrap(), screen(1920.0, 1080.0));
        for (n, rtl) in [(1, false), (3, true), (13, false), (40, true)] {
            let mut st = state(n);
            (st.rtl, st.selected) = (rtl, n as usize / 2);
            let ahead = hand(&st, ctx);
            assert!(ahead.cards.iter().all(|c| c.face != 0) && ahead.ring.is_some());
            let w = size(&st, &sh, ctx).0;
            assert_eq!(drawn(&st, ctx).hand.unwrap(), if rtl { ahead.mirrored(w) } else { ahead }, "{n}");
        }
    }

    #[test]
    fn the_window_under_the_pointer_can_be_closed() {
        let mut st = state(2);
        st.pointed = Some(1);
        let is = drawn(&st, screen(1920.0, 1080.0)).spots.into_iter().map(|s| s.act).collect::<Vec<_>>();
        assert!(matches!(is[..], [Act::Window(1), Act::Window(2), Act::CloseWindow(1), Act::CloseWindow(2)]), "the windows keep their places");
    }
    #[test]
    fn a_chosen_icon_is_shown_here_too() {
        let mut st = state(2);
        st.cfg.bar.icons.insert("a".into(), r"C:\a.png".into());
        st.owner.extend([(1, "a".into()), (2, "b".into())]);
        drawn(&st, screen(1920.0, 1080.0));
        let mut asked: Vec<String> = st.wanted.borrow_mut().drain().collect();
        asked.sort();
        assert_eq!(asked, [r"C:\a.png", "a", "b"], "its own one as well, until the chosen one is there");
    }

    #[test]
    fn buttons_to_close_come_after_all_cards() {
        let out = drawn(&state(3), screen(1920.0, 1080.0));
        let windows: Vec<_> = out.spots.iter().map(|s| matches!(s.act, Act::Window(_))).collect();
        assert_eq!(windows, [true, true, true, false, false, false]);
        // Pointing at the button is pointing at its card
        assert!((0..3).all(|i| out.spots[i].r.contains(out.spots[i + 3].r.cx(), out.spots[i + 3].r.cy())));
        assert_eq!(out.spots[4].label, "Close Window 2");
    }

    #[test]
    fn any_number_of_windows_fits_the_screen() {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0), (1454.0, 970.0)] {
            for n in 1..60 {
                let (cols, card) = grid(n, screen(w, h));
                let s = size(&state(n as isize), &sh, screen(w, h));
                assert!(s.0 <= w * 0.941 && s.1 <= h * 0.801, "{n} on {w}x{h}: {s:?}");
                // Number and button are still next to each other
                assert!(card > 80.0 && cols <= n, "{n} on {w}x{h}: {cols} of {card}");
            }
        }
    }

    #[test]
    fn the_cards_leave_the_bar_its_place_on_every_edge() {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for (edge, n) in Edge::ALL.iter().flat_map(|e| [(*e, 2), (*e, 30)]) {
                let (ctx, mut st) = (screen(w, h), state(n));
                st.cfg.bar.edge = edge;
                let r = crate::layout::hanging(&st, ctx, size(&st, &sh, ctx), true);
                assert!(edge.seat((w, h), r).off > strip(&st) && r.x > 0.0 && r.right() < w && r.y > 0.0 && r.bottom() < h, "{edge:?} {n} on {w}x{h}: {r:?}");
            }
        }
    }

    #[test]
    fn a_short_last_row_stands_in_the_middle() {
        let cells = |n, cols| (0..n).map(|i| cell(i, n, cols)).collect::<Vec<_>>();
        assert_eq!(cells(5, 3), [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (0.5, 1.0), (1.5, 1.0)]);
        assert_eq!(cells(4, 2), [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
        assert_eq!(cells(1, 1), [(0.0, 0.0)]);
    }

    #[test]
    fn one_row_while_there_is_something_to_see() {
        let cols = |n| grid(n, screen(1920.0, 1080.0)).0;
        assert_eq!([1, 2, 5, 6, 8].map(cols), [1, 2, 5, 6, 8]);
        assert_eq!([9, 10, 12, 16, 17].map(cols), [5, 5, 6, 8, 6]);
        assert_eq!(grid(5, screen(1920.0, 1080.0)).1, WIDE);
    }

    #[test]
    fn few_windows_leave_room_for_the_keys() {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let wide = |n| size(&state(n), &sh, screen(1920.0, 1080.0)).0;
        assert_eq!((wide(0), wide(1)), (wide(2), wide(2)));
        assert!(wide(3) > wide(2));
        // And the panel keeps its height when nothing is left
        assert_eq!(size(&state(0), &sh, screen(1920.0, 1080.0)).1, size(&state(5), &sh, screen(1920.0, 1080.0)).1);
    }

    #[test]
    fn a_card_is_painted_again_when_it_looks_different() {
        let mut st = state(2);
        let mark = |st: &State| Face::of(st, 1).unwrap().mark(st);
        let first = mark(&st);
        assert_eq!(first, mark(&st));
        st.selected = 1;
        assert_eq!(first, mark(&st), "being chosen is up to the window manager");
        st.hot = Some(1);
        assert_eq!(first, mark(&st), "that is the other one");
        st.hot = Some(2);
        assert_ne!(first, mark(&st));
        (st.hot, st.pointed) = (None, Some(2));
        assert_eq!(first, mark(&st), "it is the chosen one then");
        st.cfg.switcher.by_click = true;
        assert_ne!(first, mark(&st), "a click would hit it");
        st.pointed = Some(1);
        assert_eq!(first, mark(&st));
        st.wins[1].title.push('!');
        assert_ne!(first, mark(&st));
    }
}
