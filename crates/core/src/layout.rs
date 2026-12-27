//! Where the islands go: side by side, the whole row in the middle of the screen.

use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item<K> {
    pub kind: K,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<K> {
    pub kind: K,
    pub x: f32,
    pub w: f32,
}

/// A row of islands, centred as a whole.
pub fn row<K: Copy>(items: &[Item<K>], width: f32, gap: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind, x, w: i.w });
        x += i.w + gap;
    }
    out
}

/// One island of a row takes a different width and the others make room for it. `hold` says which
/// point of it stays where it was: 0 is the left edge, 1 the right one. Who no longer fits is left out.
pub fn grow<K: Copy + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let (old, last) = (row[at], (width - margin - w).max(margin));
    let new = Placed { x: (old.x + (old.w - w) * hold).round().clamp(margin, last), w, ..old };
    let mut out = vec![new];
    let mut x = new.x;
    for p in row[..at].iter().rev() {
        x -= gap + p.w;
        if x < margin {
            break;
        }
        out.insert(0, Placed { x, ..*p });
    }
    let mut x = new.x + new.w + gap;
    for p in &row[at + 1..] {
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { x, ..*p });
        x += p.w + gap;
    }
    out
}

/// what to hold (see `grow`) so that the neighbours worth most stay, as near to `hold` as it gets
pub fn hold_for<K: Copy + PartialEq>(row: &[Placed<K>], who: Item<K>, hold: f32, worth: impl Fn(K) -> u32, width: f32, gap: f32, margin: f32) -> f32 {
    let Some(at) = row.iter().position(|p| p.kind == who.kind) else { return hold };
    let (old, more) = (row[at].x, row[at].w - who.w);
    if more.abs() < 1.0 {
        return hold;
    }
    // Room for the nearest of one side, from none to all, and their worth
    let side = |all: &mut dyn Iterator<Item = &Placed<K>>| {
        let mut out = vec![(0.0, 0)];
        out.extend(all.scan((0.0, 0), |s, p| {
            *s = (s.0 + p.w + gap, s.1 + worth(p.kind));
            Some(*s)
        }));
        out
    };
    let (left, right) = (side(&mut row[..at].iter().rev()), side(&mut row[at + 1..].iter()));
    let want = old + more * hold;
    let mut best = (0, f32::MAX, hold);
    for (l, a) in &left {
        for (r, b) in &right {
            // It still covers the place it came from
            let first = (margin + l).ceil().max(old + more.min(0.0));
            let last = (width - margin - r - who.w).floor().min(old + more.max(0.0));
            if first > last {
                continue;
            }
            let x = want.clamp(first, last);
            let off = (x - want).abs();
            if a + b > best.0 || a + b == best.0 && off < best.1 {
                best = (a + b, off, ((x - old) / more).clamp(0.0, 1.0));
            }
        }
    }
    best.2
}

/// How many apps fit. With overflow one slot goes to the "more" button.
pub fn fit_apps(count: usize, slot: f32, pad: f32, room: f32) -> usize {
    let slots = ((room - pad) / slot).floor().max(1.0) as usize;
    if count <= slots {
        count
    } else {
        slots.saturating_sub(1)
    }
}

/// Where a dragged thing belongs, given the centres of all things in order (its own included).
/// A neighbour gives way only once the pointer passes its centre.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    let mut i = from;
    while i + 1 < centres.len() && x > centres[i + 1] {
        i += 1;
    }
    while i > 0 && x < centres[i - 1] {
        i -= 1;
    }
    i
}

pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from != to && from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Where a window of that size goes when it is dropped at a point: around it, but never over the
/// edges of `work`, and no larger than that.
pub fn land(size: (f32, f32), at: (f32, f32), work: Rect) -> Rect {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let within = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a)).round();
    rect(within(at.0 - w / 2.0, work.x, work.right() - w), within(at.1 - h / 2.0, work.y, work.bottom() - h), w, h)
}

/// where an arrow key goes from `here`: to the nearest of `places` that way
pub fn toward<P>(here: Rect, places: impl Iterator<Item = (P, Rect)>, dx: f32, dy: f32) -> Option<P> {
    // Left and right are up and down on a page that lies on its side
    let turned = |r: Rect| if dx != 0.0 { rect(r.y, r.x, r.h, r.w) } else { r };
    let a = turned(here);
    let far = |b: Rect| {
        let along = (b.cy() - a.cy()) * (dx + dy);
        let (gap, off) = (along - (a.h + b.h) / 2.0, (b.cx() - a.cx()).abs());
        // The next row of tiles may be a shorter one
        let row = dy != 0.0 && gap < b.h && (a.w - b.w).abs() < 1.0 && (a.h - b.h).abs() < 1.0;
        let aside = if row { 0.0 } else { (off - (a.w + b.w) / 2.0).max(0.0) };
        (gap > -4.0 && along > 1.0).then(|| gap.max(0.0) + aside * 3.0 + off * 0.2)
    };
    places.filter_map(|(p, r)| Some((p, far(turned(r))?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0)
}

/// Tight bounding box `(x, y, w, h)` covering `boxes`, clamped to `0..w` and `0..h`.
/// Empty input yields `(0, 0, 1, 1)` so an input window stays tiny and never spans the screen.
pub fn input_bounds(boxes: &[(i32, i32, i32, i32, i32)], w: i32, h: i32) -> (i32, i32, i32, i32) {
    let (mw, mh) = (w.max(0), h.max(0));
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(l, t, r, b, _) in boxes {
        let (l, t, r, b) = (l.clamp(0, mw), t.clamp(0, mh), r.clamp(0, mw), b.clamp(0, mh));
        if r > l && b > t {
            min_x = min_x.min(l);
            min_y = min_y.min(t);
            max_x = max_x.max(r);
            max_y = max_y.max(b);
        }
    }
    if min_x < max_x && min_y < max_y {
        (min_x, min_y, max_x - min_x, max_y - min_y)
    } else {
        (0, 0, 1, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_dropped_window_stays_on_its_screen() {
        let work = rect(-1920.0, 360.0, 1920.0, 1040.0);
        assert_eq!(land((800.0, 600.0), (-960.0, 880.0), work), rect(-1360.0, 580.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1919.0, 361.0), work), rect(-1920.0, 360.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1.0, 1399.0), work), rect(-800.0, 800.0, 800.0, 600.0));
        assert_eq!(land((2560.0, 1400.0), (-5.0, 900.0), work), work);
    }
    #[test]
    fn the_arrow_keys_pass_over_no_row_of_a_grid() {
        // Letters with eight tiles, one and six below them
        let (letter, tile) = (|y| rect(4.0, y, 92.0, 30.0), |i: usize, y| rect(i as f32 * 100.0 + 4.0, y, 92.0, 86.0));
        let mut all = vec![letter(0.0)];
        all.extend((0..6).map(|i| tile(i, 34.0)).chain((0..2).map(|i| tile(i, 126.0))));
        all.extend([letter(216.0), tile(0, 250.0), letter(340.0)].into_iter().chain((0..6).map(|i| tile(i, 374.0))));
        let go = |from: usize, dx, dy| toward(all[from], all.iter().copied().enumerate(), dx, dy);
        let way = |mut at: usize, dy| std::iter::from_fn(|| go(at, 0.0, dy).inspect(|n| at = *n)).collect::<Vec<_>>();
        assert_eq!(way(0, 1.0), [1, 7, 9, 10, 11, 12], "the first column has the letters");
        assert_eq!(way(12, -1.0), [11, 10, 9, 7, 1, 0]);
        assert_eq!((way(6, 1.0), way(17, -1.0)), (vec![8, 9, 10, 11, 12], vec![10, 9, 7, 1, 0]), "a short row is entered at its end");
        assert_eq!((go(3, 1.0, 0.0), go(3, -1.0, 0.0), go(1, -1.0, 0.0)), (Some(4), Some(2), None));
    }
    fn it(k: char, w: f32) -> Item<char> {
        Item { kind: k, w }
    }
    fn even(p: &[Placed<char>]) -> bool {
        p.windows(2).all(|w| (w[1].x - w[0].x - w[0].w - 8.0).abs() < 1e-3)
    }
    #[test]
    fn the_row_is_centred_whatever_is_in_it() {
        for items in [vec![it('p', 230.0)], vec![it('s', 232.0), it('p', 230.0), it('a', 346.0), it('i', 96.0)], vec![it('p', 200.0), it('a', 300.0)]] {
            let p = row(&items, 1920.0, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    #[test]
    fn what_grows_gives_way_as_long_as_it_covers_its_place() {
        let r = row(&[it('c', 100.0), it('p', 200.0), it('a', 300.0), it('s', 200.0)], 1200.0, 8.0);
        let open = |w: f32, hold: f32, dear: char| {
            let hold = hold_for(&r, it('a', w), hold, |k| if k == dear { 10 } else { 1 }, 1200.0, 8.0, 8.0);
            let p = grow(&r, 'a', w, hold, 1200.0, 8.0, 8.0);
            assert!(even(&p) && p[0].x >= 8.0 && p.last().unwrap().x + p.last().unwrap().w <= 1192.0, "{p:?}");
            let a = p.iter().find(|p| p.kind == 'a').unwrap();
            assert!(a.x <= r[2].x && a.x + a.w >= r[2].x + r[2].w, "{a:?} over {:?}", r[2]);
            (p.iter().map(|p| p.kind).collect::<String>(), a.x)
        };
        assert_eq!(open(400.0, 0.0, 's'), ("cpas".into(), r[2].x), "there is room, so it stays");
        assert_eq!(open(640.0, 0.0, 's'), ("cpas".into(), 1192.0 - 208.0 - 640.0), "no further than it has to");
        assert_eq!(open(640.0, 1.0, 's'), ("cpas".into(), 8.0 + 316.0), "the other way round");
        // Too much for all of them
        assert_eq!((open(740.0, 0.0, 's').0, open(740.0, 0.0, 'c').0), ("pas".into(), "cpa".into()));
    }
    #[test]
    fn overflow_keeps_room_for_more() {
        assert_eq!(fit_apps(5, 40.0, 10.0, 210.0), 5);
        assert_eq!(fit_apps(6, 40.0, 10.0, 210.0), 4);
        assert_eq!(fit_apps(3, 40.0, 10.0, 0.0), 0);
    }
    #[test]
    fn neighbours_wait_for_the_pointer() {
        let c = [20.0, 60.0, 100.0, 140.0];
        assert_eq!(drop_index(&c, 1, 95.0), 1);
        assert_eq!(drop_index(&c, 1, 101.0), 2);
        assert_eq!(drop_index(&c, 1, 500.0), 3);
        assert_eq!(drop_index(&c, 3, 19.0), 0);
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2);
        assert_eq!(v, [2, 3, 1, 4]);
    }
    #[test]
    fn input_bounds_tightly_wraps_active_regions() {
        assert_eq!(input_bounds(&[], 1920, 1080), (0, 0, 1, 1));
        assert_eq!(input_bounds(&[(500, 500, 500, 520, 0), (-50, -50, -10, -10, 0)], 1920, 1080), (0, 0, 1, 1));
        let bar_and_panel = [(400, 1020, 1520, 1080, 20), (760, 420, 1160, 1020, 24)];
        let b = input_bounds(&bar_and_panel, 1920, 1080);
        assert_eq!(b, (400, 420, 1120, 660));
        assert!(b.2 < 1920 && b.3 < 1080);
        assert_eq!(input_bounds(&[(-40, 1030, 2000, 1120, 18)], 1920, 1080), (0, 1030, 1920, 50));
    }
}
