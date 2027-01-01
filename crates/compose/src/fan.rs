//! A list in which some rows wait behind others. They come out from behind theirs and go back there, and what is below them
//! makes room.
//!
//! Nothing is painted for that. There is a picture of the list before and one of it after, and the rows are cut out of these.
//! How much room the rows behind another one have is a number in one property set, on a spring, and everything else is an
//! expression of those numbers, so no part can lag behind another.
use crate::gfx::{Gfx, Layer};
use crate::glass::drive;
use crate::parts::{all_but, formula, Edges};
use smooth_motion::{Animated, Spring};
use smooth_shapes::Rect;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// how large a row is while it is behind the other one, and how much of it is to be seen
const NARROW: f32 = 0.92;
const PALE: f32 = 0.5;
/// how far out of the view things are pushed, as a part of its soft edge
const BEYOND: f32 = 1.25;
/// how much room there is behind each of the rows that open or close at the same time
const ROOMS: [&HSTRING; 4] = [h!("a"), h!("b"), h!("c"), h!("d")];

/// a row, and the one it waits behind, which for most is itself
pub type Row = (u32, u32);

fn place(rows: &[Row], id: u32) -> f32 {
    rows.iter().position(|r| r.0 == id).unwrap_or_default() as f32
}

/// from one list to the next: the row whose others come out, and the one whose others go back
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    pub opens: Option<u32>,
    pub closes: Option<u32>,
}

impl Shift {
    /// `None` if more than that has changed
    pub fn between(was: &[Row], now: &[Row]) -> Option<Shift> {
        let front = |r: &&Row| r.0 == r.1;
        let open = |rows: &[Row]| rows.iter().find(|r| r.0 != r.1).map(|r| r.1);
        let t = Shift { opens: open(now), closes: open(was) };
        (t.opens != t.closes && was.iter().filter(front).eq(now.iter().filter(front))).then_some(t)
    }
    /// which row of a list somebody has pressed
    pub fn top(&self, rows: &[Row]) -> f32 {
        self.opens.or(self.closes).map_or(0.0, |id| place(rows, id))
    }
    /// How far the list is scrolled afterwards. The row somebody has pressed stays where it is, unless nothing of what comes
    /// out from behind it could be seen there
    pub fn scroll(&self, was: &[Row], now: &[Row], (high, view, edge): (f32, f32, f32), scroll: f32) -> f32 {
        let Some(id) = self.opens.or(self.closes) else { return scroll };
        let top = place(now, id) * high;
        let some = now.iter().filter(|r| r.1 == id).count().min(3) as f32 * high;
        (scroll + top - place(was, id) * high).max(top + some + edge - view).min((top - edge).max(0.0))
    }
}

/// a list as it is painted and shown
pub struct Sheet<'a> {
    pub rows: &'a [Row],
    /// its strips, and where on it they begin
    pub strips: Vec<(f32, &'a Layer)>,
    pub scroll: f32,
    /// how much of it can be seen at once
    pub view: f32,
}

impl Sheet<'_> {
    /// what can be seen of the rows behind `front`: how much, and how much there is above that
    fn seen(&self, front: u32, high: f32, soft: f32) -> Option<(f32, f32)> {
        let all = self.rows.iter().filter(|r| r.1 == front && r.0 != front).count() as f32 * high;
        let top = (place(self.rows, front) + 1.0) * high - self.scroll;
        let (low, beyond) = (top + all, soft * BEYOND);
        if top >= 0.0 {
            Some((all.min((self.view - top).max(0.0) + beyond), 0.0))
        } else if low <= self.view {
            // The one in front is out of sight as well, and comes from there
            let some = (low + high + beyond).clamp(0.0, all);
            Some((some, all - some))
        } else {
            None
        }
    }
}

/// the rows behind another one
#[derive(Clone, Copy)]
struct Stack {
    front: u32,
    /// how much room they have
    room: Animated,
    /// and in the end, which is no more than can be seen
    full: f32,
    /// how much of them is above that
    skip: f32,
}

/// where all of it happens, in pixels
pub struct Stage<'a> {
    pub gfx: &'a Gfx,
    pub scroller: &'a ContainerVisual,
    /// the view on what that scrolls
    pub clip: &'a ContainerVisual,
    pub wide: f32,
    /// how high a row is
    pub high: f32,
    /// how soft the edges of the view are. There is no need for that if it shows all of the list
    pub soft: Option<f32>,
    /// what lies below rows that belong together, and how much smaller than them it is at each end
    pub card: (&'a CompositionBrush, f32),
    /// where on a row its arrow is, which turns round
    pub arrow: Rect,
}

/// the rows while some come out from behind another one, or go back there
pub struct Fan {
    pub visual: ContainerVisual,
    props: CompositionPropertySet,
    stacks: Vec<Stack>,
    /// all the room above the row somebody has pressed
    above: String,
}

impl Fan {
    /// All of it goes from where it is on `was` to where it is on `now`, or on from where it had got to `before`. Also says how
    /// much lower than on `was` the list begins here. `None` if there is nothing to be seen of that
    pub fn new(s: &Stage, was: &Sheet, now: &Sheet, shift: Shift, before: Option<&Fan>, on: Spring) -> Result<Option<(Fan, f32)>> {
        let (c, time, soft) = (&s.gfx.compositor, Instant::now(), s.soft.unwrap_or_default());
        let mut stacks = before.map(|f| f.stacks.clone()).unwrap_or_default();
        stacks.retain(|b| [shift.opens, shift.closes].contains(&Some(b.front)) || !b.room.settled(time));
        let mut lower = 0.0;
        if let Some(id) = shift.closes.filter(|id| stacks.iter().all(|b| b.front != *id)) {
            let Some((full, skip)) = was.seen(id, s.high, soft) else { return Ok(None) };
            stacks.push(Stack { front: id, room: Animated::new(full), full, skip });
            lower = skip;
        }
        if let Some(id) = shift.opens {
            let Some((full, skip)) = now.seen(id, s.high, soft) else { return Ok(None) };
            match stacks.iter_mut().find(|b| b.front == id) {
                Some(b) => (b.full, b.skip) = (full, skip),
                None => stacks.push(Stack { front: id, room: Animated::new(0.0), full, skip }),
            }
        }
        // Of the others only the rows in front count: these are there all the time
        let fronts: Vec<Row> = now.rows.iter().filter(|r| r.0 == r.1).copied().collect();
        let at = |id: u32| place(&fronts, id) as usize;
        let mut ends: Vec<usize> = stacks.iter().map(|b| at(b.front) + 1).chain([fronts.len()]).collect();
        ends.sort_unstable();
        // One that is quite out of sight does not move anything
        stacks.retain(|b| b.full >= 1.0);
        stacks.sort_by_key(|b| at(b.front));
        stacks.truncate(ROOMS.len());

        let props = c.CreatePropertySet()?;
        for (n, b) in ROOMS.iter().zip(&mut stacks) {
            props.InsertScalar(n, b.room.value(time))?;
            let to = if shift.opens == Some(b.front) { b.full } else { 0.0 };
            drive(c, &props, n, &mut b.room, to, Some(on), time)?;
        }
        // How far down a row is, with all the room above it
        let above = |i: usize| -> String { stacks.iter().zip(ROOMS).filter(|(b, _)| at(b.front) < i).map(|(_, n)| format!(" + d.{n}")).collect() };
        let down = |i: usize| format!("{}{}", i as f32 * s.high, above(i));
        let names = [(h!("s"), s.scroller.cast()?), (h!("c"), s.clip.cast()?), (h!("d"), props.cast()?)];
        let edges = s.soft.map(|soft| Edges { names: names.to_vec(), view: "c.Size.Y".into(), total: down(fronts.len()), most: was.view.max(now.view), soft });
        let tie = |v: &Visual, n: &HSTRING, e: &str| v.StartAnimation(n, &formula(c, e, &names)?);
        let visual = c.CreateContainerVisual()?;
        let kids = visual.Children()?;

        let mut from = 0;
        for to in ends {
            if to > from {
                let (host, y) = (c.CreateContainerVisual()?, down(from));
                tie(&host.cast()?, h!("Offset.Y"), &y)?;
                // What can be seen in the end is on the new picture, exactly where it belongs
                let sheets = [now, was].map(|p| (p, place(p.rows, fronts[from].0) * s.high));
                cut(s.gfx, &host, edges.as_ref(), &y, (to - from) as f32 * s.high, &sheets)?;
                if stacks.iter().any(|b| at(b.front) + 1 == to) {
                    let (o, hole) = (s.arrow, (to - from - 1) as f32 * s.high);
                    let disc = D2D1_ELLIPSE { point: Vector2 { X: o.cx(), Y: hole + o.cy() }, radiusX: o.w / 2.0, radiusY: o.h / 2.0 };
                    host.SetClip(&c.CreateGeometricClipWithGeometry(&all_but(s.gfx, unsafe { s.gfx.factory.CreateEllipseGeometry(&disc)?.cast()? })?)?)?;
                }
                kids.InsertAtTop(&host)?;
            }
            from = to;
        }
        for (b, n) in stacks.iter().zip(ROOMS) {
            let (y, part) = (down(at(b.front)), format!("d.{n} / {}", b.full));
            let (brush, less) = s.card;
            let (card, top) = (c.CreateSpriteVisual()?, format!("{y} + {less}"));
            let v: Visual = card.cast()?;
            v.SetSize(Vector2 { X: s.wide, Y: s.high })?;
            match &edges {
                Some(e) => card.SetBrush(&e.soften(s.gfx, brush, &top)?)?,
                None => card.SetBrush(brush)?,
            }
            tie(&v, h!("Offset.Y"), &top)?;
            tie(&v, h!("Size.Y"), &format!("{} + d.{n}", s.high - 2.0 * less))?;
            tie(&v, h!("Opacity"), &format!("Clamp(3 * {part}, 0, 1)"))?;
            kids.InsertAtBottom(&v)?;

            // The arrow is cut out of the new picture as well, and gets there from upside down. It turns back the way it came
            let (disc, o) = (c.CreateContainerVisual()?, s.arrow);
            disc.SetSize(Vector2 { X: o.w, Y: o.h })?;
            disc.SetOffset(Vector3 { X: o.x, Y: 0.0, Z: 0.0 })?;
            disc.SetCenterPoint(Vector3 { X: o.w / 2.0, Y: o.h / 2.0, Z: 0.0 })?;
            let round = c.CreateEllipseGeometry()?;
            round.SetCenter(Vector2 { X: o.w / 2.0, Y: o.h / 2.0 })?;
            round.SetRadius(Vector2 { X: o.w / 2.0, Y: o.h / 2.0 })?;
            disc.SetClip(&c.CreateGeometricClipWithGeometry(&round)?)?;
            tie(&disc.cast()?, h!("Offset.Y"), &format!("{y} + {}", o.y))?;
            let turned = if shift.opens == Some(b.front) { format!("1 - {part}") } else { format!("0 - {part}") };
            tie(&disc.cast()?, h!("RotationAngleInDegrees"), &format!("180 * ({turned})"))?;
            let face = c.CreateContainerVisual()?;
            face.SetOffset(Vector3 { X: -o.x, Y: -o.y, Z: 0.0 })?;
            cut(s.gfx, &face, edges.as_ref(), &y, s.high, &[now, was].map(|p| (p, place(p.rows, b.front) * s.high)))?;
            disc.Children()?.InsertAtTop(&face)?;
            kids.InsertAtTop(&disc)?;

            let sheet = match Some(b.front) {
                f if f == shift.opens => now,
                f if f == shift.closes => was,
                // It was closing already, and nobody has a picture of it any more
                _ => continue,
            };
            let window = c.CreateContainerVisual()?;
            window.SetSize(Vector2 { X: s.wide, Y: 0.0 })?;
            window.SetClip(&c.CreateInsetClip()?)?;
            tie(&window.cast()?, h!("Offset.Y"), &format!("{y} + {}", s.high))?;
            tie(&window.cast()?, h!("Size.Y"), &format!("Max(d.{n}, 0)"))?;
            let size = format!("({NARROW} + {} * {part})", 1.0 - NARROW);
            for (i, row) in sheet.rows.iter().filter(|r| r.1 == b.front && r.0 != b.front).enumerate() {
                let rest = i as f32 * s.high - b.skip;
                if rest + s.high <= 0.0 || rest >= b.full {
                    continue;
                }
                // The first of them begins right behind the one in front, and all others as far from it as in the end
                let (host, up) = (c.CreateContainerVisual()?, format!("{rest} - {} * (1 - {part})", s.high));
                host.SetSize(Vector2 { X: s.wide, Y: s.high })?;
                host.SetCenterPoint(Vector3 { X: s.wide / 2.0, Y: s.high / 2.0, Z: 0.0 })?;
                let v: Visual = host.cast()?;
                tie(&v, h!("Offset.Y"), &up)?;
                tie(&v, h!("Scale"), &format!("Vector3({size}, {size}, 1)"))?;
                tie(&v, h!("Opacity"), &format!("{PALE} + {} * {part}", 1.0 - PALE))?;
                cut(s.gfx, &host, edges.as_ref(), &format!("{y} + {} + ({up})", s.high), s.high, &[(sheet, place(sheet.rows, row.0) * s.high)])?;
                window.Children()?.InsertAtTop(&host)?;
            }
            kids.InsertAtTop(&window)?;
        }
        let above = above(shift.opens.or(shift.closes).map_or(0, at));
        Ok(Some((Fan { visual, props, stacks, above }, lower)))
    }
    /// let something on the row somebody has pressed go along with it. In the end it is at `y`
    pub fn take(&self, v: &impl Interface, y: f32) -> Result<()> {
        let v: Visual = v.cast()?;
        v.StartAnimation(h!("Offset.Y"), &formula(&v.Compositor()?, &format!("{y}{}", self.above), &[(h!("d"), self.props.cast()?)])?)
    }
}

/// Put into `host` what there is of a stretch of rows on some sheets, each with where that begins on it. What the first one
/// shows is not taken from the next. `y`: where the host is among all rows
fn cut(gfx: &Gfx, host: &ContainerVisual, edges: Option<&Edges>, y: &str, len: f32, sheets: &[(&Sheet, f32)]) -> Result<()> {
    let c = &gfx.compositor;
    let mut rest = vec![(0.0_f32, len)];
    for (sheet, begins) in sheets {
        for (at, l) in &sheet.strips {
            let (top, size) = (at - begins, l.visual.Size()?);
            let low = top + size.Y;
            for (a, b) in std::mem::take(&mut rest) {
                let (from, to) = (a.max(top), b.min(low));
                if from >= to {
                    rest.push((a, b));
                    continue;
                }
                let v = c.CreateSpriteVisual()?;
                v.SetSize(size)?;
                v.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                let clip = c.CreateInsetClip()?;
                clip.SetTopInset(from - top)?;
                clip.SetBottomInset(low - to)?;
                v.SetClip(&clip)?;
                match edges {
                    Some(e) => v.SetBrush(&e.soften(gfx, l.brush(), &format!("{y} + ({top})"))?)?,
                    None => v.SetBrush(l.brush())?,
                }
                host.Children()?.InsertAtTop(&v)?;
                // Less than half a pixel is nothing
                rest.extend([(a, from), (to, b)].into_iter().filter(|r| r.1 - r.0 > 0.5));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use windows::Win32::System::WinRT::*;

    /// three senders: behind 10 there are three others, behind 20 two and behind 30 none
    fn rows(open: Option<u32>) -> Vec<Row> {
        let behind = |id, n| (0..=if open == Some(id) { n } else { 0 }).map(move |i| (id + i, id));
        behind(10, 3).chain(behind(20, 2)).chain(behind(30, 0)).collect()
    }

    #[test]
    fn it_knows_what_has_opened_and_closed() {
        let (shut, a, b) = (rows(None), rows(Some(10)), rows(Some(20)));
        let shift = |opens, closes| Some(Shift { opens, closes });
        assert_eq!(Shift::between(&shut, &a), shift(Some(10), None));
        assert_eq!(Shift::between(&a, &shut), shift(None, Some(10)));
        assert_eq!(Shift::between(&a, &b), shift(Some(20), Some(10)));
        // One of them has gone or there is a new one, and that is not what this is for
        assert_eq!(Shift::between(&shut, &shut), None);
        assert_eq!(Shift::between(&a, &[&a[..2], &a[3..]].concat()), None);
        assert_eq!(Shift::between(&shut, &a[..5]), None);
        assert_eq!(Shift::between(&shut, &[&[(40, 40)], &a[..]].concat()), None);
    }

    #[test]
    fn the_row_somebody_has_pressed_stays_where_it_is() {
        let (shut, a, b) = (rows(None), rows(Some(10)), rows(Some(20)));
        let size = |view| (62.0, view, 24.0);
        let scroll = |was: &[Row], now: &[Row], view, at| Shift::between(was, now).unwrap().scroll(was, now, size(view), at);
        assert_eq!(scroll(&shut, &a, 372.0, 0.0), 0.0);
        // Four rows above it become one
        assert_eq!(scroll(&a, &b, 186.0, 200.0), 38.0, "no further than to its own edge");
        assert_eq!(scroll(&a, &b, 372.0, 220.0), 34.0);
        let many = |open: bool| (0..12).flat_map(|i| [Some((i, i)), (open && i == 5).then_some((99, i))]).flatten().collect::<Vec<Row>>();
        assert_eq!(scroll(&many(false), &many(true), 372.0, 200.0), 200.0);
        // At the lower end nobody would see what comes out
        assert_eq!(scroll(&many(false), &many(true), 372.0, 0.0), 310.0 + 2.0 * 62.0 + 24.0 - 372.0);
        assert_eq!(scroll(&many(false), &many(true), 120.0, 250.0), 310.0 - 24.0, "and the row itself matters more");
    }

    #[test]
    fn only_what_can_be_seen_needs_room() {
        let sheet = |rows, scroll| Sheet { rows, strips: vec![], scroll, view: 372.0 };
        let (a, soft) = (rows(Some(10)), 26.0);
        assert_eq!(sheet(&a, 0.0).seen(10, 62.0, soft), Some((186.0, 0.0)));
        assert_eq!(sheet(&a, 0.0).seen(30, 62.0, soft), Some((0.0, 0.0)), "nothing is behind that one");
        let long: Vec<Row> = (0..40).map(|i| (i, 0)).collect();
        assert_eq!(sheet(&long, 0.0).seen(0, 62.0, soft), Some((372.0 - 62.0 + 32.5, 0.0)));
        // The end of it is at the upper edge, and most of it is above that
        assert_eq!(sheet(&long, 2400.0).seen(0, 62.0, soft), Some((80.0 + 62.0 + 32.5, 39.0 * 62.0 - 174.5)));
        assert_eq!(sheet(&long, 900.0).seen(0, 62.0, soft), None, "there is nothing else in sight");
    }

    /// a list painted in strips of 200, with its rows 62 high
    fn painted(gfx: &Rc<Gfx>, n: usize) -> Vec<(f32, Layer)> {
        let high = n as f32 * 62.0;
        let strips = (0..).map(|i| i as f32 * 200.0).take_while(|y| *y < high);
        strips
            .map(|y| {
                let l = gfx.layer().unwrap();
                l.paint(300.0, (high - y).min(200.0), 1.0, |_| {}).unwrap();
                (y, l)
            })
            .collect()
    }
    fn sheet<'a>(rows: &'a [Row], strips: &'a [(f32, Layer)]) -> Sheet<'a> {
        Sheet { rows, strips: strips.iter().map(|(y, l)| (*y, l)).collect(), scroll: 0.0, view: 372.0 }
    }

    #[test]
    fn rows_are_whole_and_turn_around_where_they_have_got_to() {
        // The compositor wants one on its thread
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let (gfx, on) = (Gfx::new().unwrap(), Spring::new(19.0, 1.0));
        let c = &gfx.compositor;
        let [few, many] = [3, 6].map(|n| painted(&gfx, n));
        let (shut, open) = (rows(None), rows(Some(10)));

        // Every pixel of a stretch is there once: first what the new picture has, then the rest of it
        for (begins, len) in [(0.0, 62.0), (62.0, 310.0), (180.0, 40.0), (124.0, 248.0)] {
            let host = c.CreateContainerVisual().unwrap();
            cut(&gfx, &host, None, "0", len, &[(&sheet(&shut, &few), begins), (&sheet(&open, &many), begins)]).unwrap();
            let mut parts: Vec<(f32, f32)> = host
                .Children()
                .unwrap()
                .into_iter()
                .map(|v| {
                    let (y, h, clip) = (v.Offset().unwrap().Y, v.Size().unwrap().Y, v.Clip().unwrap().cast::<InsetClip>().unwrap());
                    (y + clip.TopInset().unwrap(), y + h - clip.BottomInset().unwrap())
                })
                .collect();
            parts.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert!(parts.windows(2).all(|p| p[0].1 == p[1].0), "{parts:?}");
            assert_eq!((parts[0].0, parts.last().unwrap().1), (0.0, len), "{parts:?}");
        }

        let [scroller, clip] = [(); 2].map(|_| c.CreateContainerVisual().unwrap());
        let brush: CompositionBrush = c.CreateColorBrush().unwrap().cast().unwrap();
        let stage = |soft| Stage { gfx: &gfx, scroller: &scroller, clip: &clip, wide: 300.0, high: 62.0, soft, card: (&brush, 1.0), arrow: Rect { x: 250.0, y: 33.0, w: 14.0, h: 14.0 } };
        let go = |was: &Sheet, now: &Sheet, before: Option<&Fan>, soft| Fan::new(&stage(soft), was, now, Shift::between(was.rows, now.rows).unwrap(), before, on).unwrap().unwrap();
        for soft in [None, Some(26.0)] {
            let (a, lower) = go(&sheet(&shut, &few), &sheet(&open, &many), None, soft);
            let room = a.stacks[0].room;
            assert_eq!((a.stacks.len(), a.stacks[0].front, room.target(), lower), (1, 10, 186.0, 0.0));
            std::thread::sleep(std::time::Duration::from_millis(60));
            let before = Instant::now();
            let (b, _) = go(&sheet(&open, &many), &sheet(&shut, &few), Some(&a), soft);
            let (back, now) = (b.stacks[0].room, Instant::now());
            assert_eq!((b.stacks.len(), back.target()), (1, 0.0));
            let [early, from, late] = [room.value(before), back.value(before), room.value(now)];
            assert!(early > 5.0 && early <= from && from <= late, "{early} {from} {late}");
        }
        // Another one opens while this one closes, and in the end everything is where that leaves it
        let (b, all) = (rows(Some(20)), painted(&gfx, 5));
        let (f, _) = go(&sheet(&open, &many), &sheet(&b, &all), None, None);
        assert_eq!(f.stacks.iter().map(|s| (s.front, s.room.target())).collect::<Vec<_>>(), [(10, 0.0), (20, 124.0)]);
        assert_eq!(f.above, " + d.a", "what somebody has pressed goes up with the row it is on");
    }
}
