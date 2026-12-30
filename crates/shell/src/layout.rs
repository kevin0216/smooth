//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar::{self, Form};
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, hold_for, row, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::{Ordering, Reverse};

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// an island that has turned into a panel
#[derive(Clone, Copy, Debug)]
pub struct Grown {
    pub island: Island,
    pub size: (f32, f32),
    /// as close to the middle of the screen as it gets while it still covers its island
    pub middle: bool,
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: what the others make room for.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<Grown>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    let far = |i: Island| order.iter().position(|o| *o == i).unwrap_or(mid).abs_diff(mid);
    // Who can say it in less space, step by step, those furthest from the pill first
    let mut gauges: Vec<_> = order.iter().copied().filter(|i| bar::shrinks(*i)).collect();
    gauges.sort_by_key(|i| Reverse(far(*i)));
    let mut steps = [Form::Number, Form::Ring].into_iter().flat_map(|f| gauges.iter().map(move |i| (*i, f)));
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n && room >= least {
            break;
        }
        if let Some((i, form)) = steps.next() {
            items.iter_mut().filter(|x| x.kind == i).for_each(|x| x.w = bar::width(st, sh, *ctx, i, form));
            continue;
        }
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i.kind)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. The rest stays in the middle.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (ctx.w - MARGIN - i.w).floor(), w: i.w });
    let mut placed = row(&items, ctx.w, GAP);
    let corner = corner.filter(|c| {
        let room = placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
        if !room {
            items.push(Item { kind: c.kind, w: c.w });
            placed = row(&items, ctx.w, GAP);
        }
        room
    });
    if let Some(g) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == g.island).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        let old = placed.iter().find(|p| g.middle && p.kind == g.island && p.w < g.size.0);
        let hold = old.map_or(hold, |p| ((p.x - (ctx.w - g.size.0) / 2.0) / (g.size.0 - p.w)).clamp(0.0, 1.0));
        let worth = |i: Island| if i.fixed() { 100 } else { 1 };
        let open = |row: &[Placed<Island>]| {
            let who = Item { kind: g.island, w: g.size.0 };
            let hold = if g.middle { hold } else { hold_for(row, who, hold, worth, ctx.w, GAP, MARGIN) };
            let all = grow(row, g.island, g.size.0, hold, ctx.w, GAP, MARGIN);
            (all.iter().map(|p| worth(p.kind)).sum::<u32>(), all)
        };
        // The gauges make room before anybody has to go
        let mut best = open(&placed);
        for (i, form) in steps.filter(|s| s.0 != g.island) {
            if best.1.len() == placed.len() {
                break;
            }
            placed.iter_mut().filter(|p| p.kind == i).for_each(|p| p.w = bar::width(st, sh, *ctx, i, form));
            let next = open(&placed);
            if next.0 > best.0 {
                best = next;
            }
        }
        placed = best.1;
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some(g) if g.island == p.kind => g.size.1,
            _ => bar::height(st, p.kind),
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// Keep the whole row clear, even when a notification makes a part of it taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::reach(st) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = around(ctx, from.cx(), w);
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// Next to the bar, or at the edge where that is not there, in the middle of the screen
pub fn hanging(st: &State, ctx: Ctx, s: (f32, f32), bar: bool) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { GAP };
    let inset = if bar { MARGIN + bar::reach(st) + gap } else { MARGIN };
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - s.1 } else { inset };
    rect(((ctx.w - s.0) / 2.0).round(), y, s.0, s.1)
}

/// where something of the width `w` begins that has its middle at `x`, or as close to that as the screen allows
pub fn around(ctx: Ctx, x: f32, w: f32) -> f32 {
    (x - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN))
}
/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = around(ctx, from.cx(), s.0);
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    use smooth_core::config::Clock;
    use smooth_core::date::Date;
    use smooth_core::tasks::Task;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    fn grown(island: Island, size: (f32, f32)) -> Grown {
        Grown { island, size, middle: false }
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn the_battery_takes_less_space_without_its_number() {
        let sh = shared();
        let (ctx, mut st) = screen(1920.0, 1080.0);
        let width = |st: &State| bar::size(st, &sh, ctx, Island::Status).0;
        let none = width(&st);
        st.battery = Some(smooth_platform::power::Battery { percent: 100, charging: false, plugged: false, saver: false, minutes: None });
        let full = width(&st);
        st.cfg.bar.battery_percent_below = true;
        let below = width(&st);
        assert!(below < full, "no space beside the icon");
        st.cfg.bar.battery_percent = false;
        assert!(none < width(&st) && width(&st) <= below, "the icon stays, its number goes");
    }

    #[test]
    fn the_clock_takes_the_same_space_all_day() {
        let sh = shared();
        let (ctx, mut st) = screen(1920.0, 1080.0);
        for clock in [Clock::H24, Clock::H12] {
            st.cfg.general.clock = clock;
            let all = [0, 9 * 60 + 5, 12 * 60, 20 * 60, 23 * 60 + 59].map(|m| {
                st.now = Date::new(2026, 12, 27).at(m);
                bar::size(&st, &sh, ctx, Island::Status).0
            });
            assert_eq!(all, [all[0]; 5]);
        }
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some(grown(Island::Pill, (456.0, 700.0))), Some(grown(Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some(g) = grown {
                    let r = v.iter().find(|x| x.0 == g.island).unwrap().1;
                    assert_eq!((r.w, r.h), g.size);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn an_island_that_tells_something_grows_away_from_the_edge() {
        use crate::state::{Subject, To};
        let sh = shared();
        for edge in [Edge::Bottom, Edge::Top] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.edge = edge;
            let before = islands(&st, &sh, &mut ctx, None);
            st.tell(Island::Status, Subject::Charger, "Slow charger", "", To::Sender, std::time::Duration::from_secs(60));
            for ((i, was), (_, is)) in before.iter().zip(islands(&st, &sh, &mut ctx, None)) {
                let more = if *i == Island::Status { bar::NOTICE } else { 0.0 };
                assert_eq!((is.w >= was.w, is.h), (true, was.h + more), "{i:?}");
                assert_eq!(if edge == Edge::Bottom { (is.bottom(), was.bottom()) } else { (is.y, was.y) }, if edge == Edge::Bottom { (was.bottom(), was.bottom()) } else { (was.y, was.y) });
            }
        }
    }
    #[test]
    fn a_panel_for_the_middle_still_covers_its_island() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1454.0, 970.0);
        let i = Island::Pill;
        for (at, edge) in [(0, Edge::Bottom), (1, Edge::Top), (st.cfg.bar.order.len(), Edge::Bottom)] {
            st.cfg.bar.edge = edge;
            st.cfg.bar.order.retain(|o| *o != i);
            st.cfg.bar.order.insert(at.min(st.cfg.bar.order.len()), i);
            let find = |v: Vec<(Island, Rect)>| v.into_iter().find(|x| x.0 == i).unwrap().1;
            let pill = find(islands(&st, &sh, &mut ctx, None));
            for w in [566.0, 830.0, 1098.0, 1366.0] {
                let r = find(islands(&st, &sh, &mut ctx, Some(Grown { island: i, size: (w, 281.0), middle: true })));
                assert_eq!((r.w, r.h), (w, 281.0));
                assert!(r.x <= pill.x + 0.5 && r.right() >= pill.right() - 0.5, "{r:?} over {pill:?}");
                // It is there, or as near as it can be
                let off = r.cx() - ctx.w / 2.0;
                assert!(off.abs() <= 1.0 || off < 0.0 && (r.x - pill.x).abs() <= 0.5 || off > 0.0 && (r.right() - pill.right()).abs() <= 0.5, "{r:?} over {pill:?}");
                assert_eq!(if edge == Edge::Bottom { r.bottom() - pill.bottom() } else { r.y - pill.y }, 0.0);
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        use crate::state::{Subject, To};
        let sh = shared();
        for (w, h, tells) in [(1920.0, 1080.0, false), (1366.0, 768.0, false), (800.0, 600.0, false), (540.0, 960.0, false), (1920.0, 1080.0, true), (1366.0, 768.0, true)] {
            let (mut ctx, mut st) = screen(w, h);
            if tells {
                st.tell(Island::Status, Subject::Charger, "Slow charger", "", To::Sender, std::time::Duration::from_secs(60));
            }
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn the_switcher_hangs_from_the_bar() {
        let (ctx, mut st) = screen(1454.0, 970.0);
        for (edge, magnify) in [(Edge::Top, false), (Edge::Top, true), (Edge::Bottom, false), (Edge::Bottom, true)] {
            (st.cfg.bar.edge, st.cfg.bar.magnify) = (edge, magnify);
            let free = |bar: bool| {
                let r = hanging(&st, ctx, (1366.0, 281.0), bar);
                assert_eq!((r.x, r.w, r.h), (44.0, 1366.0, 281.0));
                if edge == Edge::Top {
                    r.y
                } else {
                    ctx.h - r.bottom()
                }
            };
            // Where the bar is hidden it comes out of the edge
            assert_eq!(free(false), MARGIN);
            assert_eq!(free(true), MARGIN + bar::pill_height(&st) + if magnify { 16.0 } else { GAP });
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some(grown(Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn the_gauges_make_room_for_the_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        let gauges = [Island::Disk, Island::Memory, Island::Cpu];
        st.cfg.bar.order = gauges.into_iter().chain([Island::Pill, Island::Apps, Island::Status]).collect();
        st.tasks = (0..12).map(|i| Task { id: i.to_string(), windows: vec![], pinned: true }).collect();
        let mut seen = vec![];
        for w in (1000..2400).rev() {
            let mut ctx = screen(w as f32, 970.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            assert_eq!(v.len(), 6, "nobody goes on {w}");
            let (first, last) = (v[0].1, v[5].1);
            assert!(first.x >= MARGIN && last.right() <= ctx.w - MARGIN, "{first:?} {last:?} on {w}");
            let forms = [0, 1, 2].map(|i| bar::form(&st, &sh, ctx, gauges[i], v[i].1.w));
            assert!(ctx.apps == 12 || forms == [Form::Ring; 3], "{forms:?} on {w}");
            if seen.last() != Some(&forms) {
                seen.push(forms);
            }
        }
        // One after the other, and the one furthest from the pill begins
        use Form::{Full as F, Number as N, Ring as R};
        assert_eq!(seen, [[F, F, F], [N, F, F], [N, N, F], [N, N, N], [R, N, N], [R, R, N], [R, R, R]]);
        assert_eq!(bar::width(&st, &sh, screen(1000.0, 970.0).0, Island::Cpu, Form::Ring), bar::H, "a circle");
    }
    #[test]
    fn the_gauges_make_room_next_to_a_panel() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = vec![Island::Cpu, Island::Pill, Island::Apps, Island::Status, Island::Memory, Island::Disk];
        for (who, size) in [(Island::Pill, 456.0), (Island::Apps, 640.0), (Island::Status, 384.0), (Island::Disk, 340.0)] {
            let (mut gone, mut short) = (0, 0);
            for w in (600..2000).step_by(10) {
                let mut ctx = screen(w as f32, 900.0).0;
                let rest = islands(&st, &sh, &mut ctx, None);
                let open = islands(&st, &sh, &mut ctx, Some(grown(who, (size, 500.0))));
                let find = |i| open.iter().find(|x| x.0 == i).map(|x| x.1);
                let (from, to) = (rest.iter().find(|x| x.0 == who).unwrap().1, find(who).unwrap());
                assert!(to.x <= from.x + 1.0 && to.right() >= from.right() - 1.0, "it covers its place: {to:?} over {from:?}");
                // It has given way as far as it can, or there is no room for all of them
                let end = to.right() <= from.right() + 1.0 || who == Island::Pill && to.x >= from.x - 1.0;
                let fits = |some: &[(Island, Rect)], small: bool| {
                    let width = |i: Island, r: Rect| match i {
                        _ if i == who => size,
                        _ if small && bar::shrinks(i) => bar::H,
                        _ => r.w,
                    };
                    some.iter().map(|(i, r)| width(*i, *r) + GAP).sum::<f32>() - GAP <= ctx.w - 2.0 * MARGIN - 1.0
                };
                if open.len() < rest.len() {
                    assert!(end || !fits(&rest, true), "{who:?} on {w}: there was room for all");
                    let at = |i| rest.iter().position(|x| x.0 == i).unwrap();
                    let (a, b) = (at(who).min(at(Island::Status)), at(who).max(at(Island::Status)));
                    let pill = who != Island::Pill && find(Island::Pill).is_some();
                    assert!(find(Island::Status).is_some() || pill || end || !fits(&rest[a..=b], true), "{who:?} on {w}: a ring stays, but not the clock");
                    gone += 1;
                } else if rest.iter().any(|(i, r)| *i != who && find(*i).unwrap().w < r.w) {
                    assert!(end || !fits(&rest, false), "{who:?} on {w}: nobody had to shrink");
                    short += 1;
                }
            }
            assert!(gone > 0 && short > 0, "{who:?}: {gone} {short}");
        }
    }
    #[test]
    fn system_menu_fits_small_screens() {
        use crate::state::{Menu, What};
        let sh = shared();
        let (mut ctx, mut st) = screen(800.0, 600.0);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let apps = islands(&st, &sh, &mut ctx, None).into_iter().find(|i| i.0 == Island::Apps).unwrap().1;
            let size = crate::views::size(&st, &sh, ctx, &What::Menu(Menu::System));
            let menu = at(&st, ctx, apps.x + bar::SLOT / 2.0, apps.cy(), size);
            assert!(menu.x >= MARGIN && menu.right() <= ctx.w - MARGIN && menu.y >= MARGIN && menu.bottom() <= ctx.h - MARGIN);
            assert!(menu.y >= apps.bottom() || menu.bottom() <= apps.y);
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
