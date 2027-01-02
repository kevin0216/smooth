//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Act, Field, State, What};
use crate::ui::{draw_sprite, Ctx, Drawn, Out, Spot, Sprite, Stacks, Ui};
use crate::views::{self, stays};
use smooth_compose::fan::{Fan, Sheet, Shift, Stage};
use smooth_compose::glass::{fade, put, remove, ui_color};
use smooth_compose::parts::{plate, soft_edges, Caret, Flash, Frame, Lens, Marquee, Rider, Verse, Wave};
use smooth_compose::play;
use smooth_compose::reading::reads_rtl;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Pose, Shape};
use smooth_core::color::Color;
use smooth_core::config::Edge;
use smooth_core::date::Date;
use smooth_core::qr::Code;
use smooth_core::start::{Target, Tile, Zone};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// What painting needs to know.
pub struct Cx<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub st: &'a State,
    pub motion: Motion,
    pub ctx: Ctx,
    pub scale: f32,
    pub lens: &'a Lens,
}

const TILE: f32 = 480.0;
/// Where strip `i` begins and how high it is. It ends on a whole pixel, or two strips would share one,
/// and what is translucent would show a line there.
fn strip(i: i32, total: f32, k: f32) -> (f32, f32) {
    let tile = tile(k);
    let y = i as f32 * tile;
    // A hair less than whole pixels, as layers round up.
    (y, (tile - 0.01 / k).min(total - y).max(1.0))
}
fn tile(k: f32) -> f32 {
    (TILE * k).round() / k
}
/// The edges of the scrolled part, where everything fades.
const EDGE: f32 = 24.0;
/// how far into the view they fade
const SOFT: f32 = 26.0;
/// How long a list goes on after a finger has pushed it, in seconds: by then it has lost two thirds of its speed.
const PUSHED: f32 = 0.3;
/// How wide the edge is that a list can be dragged by.
const GRIP: f32 = 8.0;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
    /// In the list of the day.
    Day(usize),
}

/// Leave four units around the icon for the folder's shadow.
const DRAG_SIZE: f32 = views::start::ICON_SIZE + 8.0;

/// One small layer follows the pointer without repainting the grid. Losing capture drops it too.
pub struct DragIcon {
    host: ContainerVisual,
    layer: Layer,
}

impl DragIcon {
    pub fn grouping(&self, on: bool, motion: Motion) {
        let _ = fade(&self.layer.visual, None, if on { 0.0 } else { 0.85 }, motion.content_in(), Duration::ZERO);
    }

    pub fn move_to(&self, x: f32, y: f32, scale: f32) {
        let half = DRAG_SIZE / 2.0;
        let _ = self.layer.visual.SetOffset(Vector3 { X: ((x - half) * scale).round(), Y: ((y - half - 10.0) * scale).round(), Z: 0.0 });
    }
}

impl Drop for DragIcon {
    fn drop(&mut self) {
        let _ = self.host.Children().and_then(|c| c.Remove(&self.layer.visual));
    }
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    /// How far the scroller has got.
    way: Pose,
    /// what is painted, in strips
    rows: ContainerVisual,
    strips: BTreeMap<i32, Layer>,
    /// what lies below those that belong together, and from where to where
    card: Option<((f32, f32), SpriteVisual)>,
    /// the rows on their way while a stack of them opens or closes, and when they are there
    fan: Option<(Fan, Instant)>,
    /// where the light under the pointer goes then
    later: Option<(Rect, f32, Duration)>,
    /// Only during a drag. The tile and its label travel together in the scroller.
    pins: HashMap<Tile, (Layer, Pose, Rect, bool)>,
    hover: Frame,
    ring: Option<Frame>,
    rider: Option<Rider>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    /// The mark that shows how far down the list is.
    thumb: SpriteVisual,
    /// Where the thumb is.
    spot: Pose,
    /// The pointer is at it, so it stays in sight and can be dragged.
    held: bool,
    area: Rect,
    total: f32,
    scroll: f32,
    /// What was brought into the middle last.
    centre: Option<Rect>,
    /// A finger has pushed it: when, from where, how fast, and how it comes to rest.
    pushed: Option<(Instant, f32, f32, Spring)>,
    /// Whose list it is, if it is the list of a day.
    day: Option<Date>,
    /// Read from right to left, so its mark is on the left.
    rtl: bool,
    out: Out,
}

/// What shows where the pointer is: a light, or a frame in a contrast theme.
fn hover(cx: &Cx, area: (f32, f32)) -> Result<Frame> {
    let (line, col) = light(cx, false);
    Frame::new(cx.gfx, area, line, col)
}
/// its line and its colour
fn light(cx: &Cx, outlined: bool) -> (f32, Color) {
    let pal = &cx.st.pal;
    match pal.edge {
        Some(_) => ((2.0 * cx.scale).round(), pal.accent),
        None if outlined => ((1.5 * cx.scale).round(), pal.text),
        None => (0.0, pal.glow),
    }
}

/// what lies below rows that belong together
fn card(cx: &Cx) -> Result<CompositionBrush> {
    plate(cx.gfx, views::home::CARD, cx.scale, |p| {
        let ui = Ui::new(p, cx.st, cx.ctx);
        views::home::card(&ui, ui.p.area())
    })
}
/// when whatever sets out now is where it goes, to a fraction of a pixel
fn there(on: Spring) -> Instant {
    Instant::now() + Duration::from_secs_f32(on.settle(2e-5))
}

impl Body {
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32, day: Option<Date>) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let (scroller, rows) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        clip.Children()?.InsertAtTop(&scroller)?;
        scroller.Children()?.InsertAtTop(&rows)?;
        let hover = hover(cx, (a.w, total * k))?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(ui_color(cx.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        let (way, spot) = (Pose::of(&scroller)?, Pose::of(&thumb)?);
        Ok(Body {
            clip,
            scroller,
            way,
            rows,
            strips: BTreeMap::new(),
            card: None,
            fan: None,
            later: None,
            pins: HashMap::new(),
            hover,
            ring: None,
            rider: None,
            focus: None,
            caret: None,
            thumb,
            spot,
            held: false,
            area,
            total,
            scroll: 0.0,
            centre: None,
            pushed: None,
            day,
            rtl: cx.st.rtl,
            out: Out::default(),
        })
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let tile = tile(k);
        let last = ((self.total / tile).ceil() as i32 - 1).max(0);
        // All that comes past on the way.
        let (top, end) = self.pushed.filter(|p| p.0.elapsed().as_secs() < 2).map_or((self.scroll, self.scroll), |p| (p.1.min(self.scroll), p.1.max(self.scroll)));
        let from = (((top - tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let to = (((end + self.area.h + tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let (kids, rows) = (self.scroller.Children()?, self.rows.Children()?);
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = rows.Remove(&l.visual);
            }
            keep
        });
        for i in from..=to {
            if self.strips.contains_key(&i) && !again {
                continue;
            }
            let (y, h) = strip(i, self.total, k);
            let fresh = !self.strips.contains_key(&i);
            if fresh {
                self.strips.insert(i, cx.gfx.layer()?);
            }
            let l = &self.strips[&i];
            let out = &mut self.out;
            l.paint(self.area.w, h, k, |p| {
                p.inner(rect(0.0, -y, self.area.w, self.total), |p| {
                    let mut ui = Ui::new(p, cx.st, cx.ctx);
                    if self.day.is_some() {
                        views::day(&mut ui);
                    } else {
                        views::body(&mut ui, w);
                    }
                    *out = ui.done();
                })
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    l.visual.SetBrush(&soft_edges(cx.gfx, l.brush(), &self.way.visual, top, self.area.h * k, self.total * k, SOFT * k)?)?;
                }
                rows.InsertAtBottom(&l.visual)?;
            }
        }
        if !self.pins.is_empty() || !self.out.pin_cells.is_empty() && cx.st.pin_drag.is_some() {
            self.moving_pins(cx, w)?;
        }
        let led = self.ring.is_some();
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, (self.area.w * k, self.total * k), (2.0 * k).round(), cx.st.pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    kids.Remove(&f.visual)?;
                }
            }
        }
        match self.out.rider {
            Some(b) => {
                let new = self.rider.is_none();
                if new {
                    let r = Rider::new(cx.gfx, cx.st.rtl)?;
                    kids.InsertBelow(&r.visual, &self.hover.visual)?;
                    self.rider = Some(r);
                }
                let r = self.rider.as_ref().unwrap();
                if new || again {
                    r.paint(cx.gfx, (b.full, b.r.h), (b.round, b.end), k, |p| {
                        let ui = Ui::new(p, cx.st, cx.ctx);
                        (b.draw)(&ui, ui.p.area())
                    })?;
                }
                // Where the frame is all of a sudden, so is this
                let on = cx.motion.follow().filter(|_| led && self.ring.is_some());
                let time = if b.on { cx.motion.content_in() } else { cx.motion.content_out() };
                r.go(px(b.r, k), b.on, on, on.map_or(Duration::ZERO, |_| time))?;
                // Without a frame there may be light on the row, and that goes on below it
                let rest: CompositionClip = r.rest.cast()?;
                self.rows.SetClip(self.ring.as_ref().map(|_| &rest))?;
            }
            None => {
                if let Some(r) = self.rider.take() {
                    self.rows.SetClip(None)?;
                    kids.Remove(&r.visual)?;
                }
            }
        }
        match (self.out.caret, &self.caret) {
            (Some(r), Some(c)) => c.place(px(r, k))?,
            (Some(r), None) => {
                let c = Caret::new(cx.gfx, cx.st.pal.accent)?;
                kids.InsertAtTop(&c.visual)?;
                c.place(px(r, k))?;
                self.caret = Some(c);
            }
            (None, _) => {
                if let Some(c) = self.caret.take() {
                    kids.Remove(&c.visual)?;
                }
            }
        }
        Ok(())
    }
    /// Lay a card below the rows `from`..`to`, which belong together
    fn lay_card(&mut self, cx: &Cx, at: Option<(f32, f32)>) -> Result<()> {
        if self.card.as_ref().map(|c| c.0) == at {
            return Ok(());
        }
        let kids = self.scroller.Children()?;
        if let Some((_, v)) = self.card.take() {
            kids.Remove(&v)?;
        }
        let Some((from, to)) = at else { return Ok(()) };
        let (k, brush, v) = (cx.scale, card(cx)?, cx.gfx.compositor.CreateSpriteVisual()?);
        let r = px(rect(0.0, from, self.area.w, to - from), k);
        v.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        v.SetSize(Vector2 { X: r.w, Y: r.h })?;
        if self.limit() > 0.0 {
            v.SetBrush(&soft_edges(cx.gfx, &brush, &self.way.visual, r.y, self.area.h * k, self.total * k, SOFT * k)?)?;
        } else {
            v.SetBrush(&brush)?;
        }
        v.SetIsVisible(self.fan.is_none())?;
        kids.InsertAtBottom(&v)?;
        self.card = Some(((from, to), v));
        Ok(())
    }
    /// Let all rows go from where they are on `was` to where they are here
    fn deal(&mut self, cx: &Cx, was: &Body, (shift, before, now): &(Shift, Stacks, Stacks)) -> Result<()> {
        let Some(on) = cx.motion.fan() else { return Ok(()) };
        let (k, brush) = (cx.scale, card(cx)?);
        let stage = Stage {
            gfx: cx.gfx,
            scroller: &self.scroller,
            clip: &self.clip,
            wide: (self.area.w * k).ceil(),
            high: now.high * k,
            soft: (self.limit() > 0.0 || was.limit() > 0.0).then_some(SOFT * k),
            card: (&brush, k),
            arrow: px(now.arrow, k),
        };
        let fan = Fan::new(&stage, &was.sheet(before, k), &self.sheet(now, k), *shift, was.fan.as_ref().map(|f| &f.0), on)?;
        let Some((fan, lower)) = fan else { return Ok(()) };
        self.way.relay(&was.way, lower);
        self.way.glide(0.0, -(self.scroll * k).round(), Some(on))?;
        self.scroller.Children()?.InsertAbove(&fan.visual, &self.rows)?;
        self.rows.SetIsVisible(false)?;
        if let Some((_, v)) = &self.card {
            v.SetIsVisible(false)?;
        }
        // The light stays on what has been pressed
        let from = |s: &Spot| if let Act::Unfold(from) = &s.act { Some(from.clone()) } else { None };
        let lit = was.out.spots.iter().find(|s| was.hover.at() == Some(px(s.lit, k))).and_then(from);
        if let Some((r, q)) = self.out.spots.iter().find(|s| lit.is_some() && from(s) == lit).and_then(|s| Some((s.lit, s.glow?))) {
            self.hover.go(px(r, k), q * k, None, Duration::ZERO)?;
        }
        fan.take(&self.hover.visual, 0.0)?;
        self.fan = Some((fan, there(on)));
        Ok(())
    }
    /// what is painted of these rows
    fn sheet<'a>(&'a self, rows: &'a Stacks, k: f32) -> Sheet<'a> {
        let strips = self.strips.iter().map(|(i, l)| ((strip(*i, self.total, k).0 * k).round(), l)).collect();
        Sheet { rows: &rows.rows, strips, scroll: self.scroll * k, view: self.area.h * k }
    }
    /// All rows are where they belong, so the list itself can be seen again
    fn rest(&mut self) -> Result<()> {
        let Some((fan, _)) = self.fan.take() else { return Ok(()) };
        self.rows.SetIsVisible(true)?;
        if let Some((_, v)) = &self.card {
            v.SetIsVisible(true)?;
        }
        for f in std::iter::once(&self.hover).chain(&self.focus) {
            put(&f.visual, h!("Offset.Y"), 0.0)?;
        }
        if let Some((r, q, time)) = self.later.take() {
            self.hover.go(r, q, None, time)?;
        }
        self.scroller.Children()?.Remove(&fan.visual)
    }
    /// Keep in the middle what belongs there. A list that has only just come begins with it.
    fn middle(&mut self, cx: &Cx, w: &What) -> Result<()> {
        let before = std::mem::replace(&mut self.centre, self.out.centre);
        let Some(r) = self.centre.filter(|_| before != self.centre) else { return Ok(()) };
        let to = (r.cy() - self.area.h / 2.0).clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        let spring = cx.motion.follow().filter(|_| before.is_some()).map(|s| Spring::new(s.omega * 0.6, 1.0));
        self.way.glide(0.0, -(to * cx.scale).round(), spring)?;
        self.mark(cx.scale, spring)
    }
    fn moving_pins(&mut self, cx: &Cx, w: &What) -> Result<()> {
        let kids = self.scroller.Children()?;
        let mut old = std::mem::take(&mut self.pins);
        if let Some(d) = cx.st.pin_drag.as_ref().filter(|d| d.folder.is_some() == matches!(w, What::StartFolder(_))) {
            for (i, tile) in d.tiles.iter().enumerate() {
                if i == d.from {
                    continue;
                }
                let Some(&cell) = self.out.pin_cells.get(d.position(i)) else { continue };
                if cell.bottom() < self.scroll - cell.h || cell.y > self.scroll + self.area.h + cell.h {
                    continue;
                }
                let r = px(cell, cx.scale);
                let group = d.target == Target::Group(i);
                let previous = old.remove(tile);
                let fresh = previous.is_none();
                let (layer, pose, prev, was_group) = match previous {
                    Some(l) => l,
                    None => {
                        let l = cx.gfx.layer()?;
                        kids.InsertAtTop(&l.visual)?;
                        let (start, pose) = (px(self.out.pin_cells.get(i).copied().unwrap_or(cell), cx.scale), Pose::of(&l.visual)?);
                        pose.glide(start.x, start.y, None)?;
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: r.h / 2.0, Z: 0.0 })?;
                        (l, pose, start, false)
                    }
                };
                if fresh || was_group != group || layer.stale() || prev.w != r.w || prev.h != r.h {
                    layer.paint(cell.w, cell.h, cx.scale, |p| {
                        let ui = Ui::new(p, cx.st, cx.ctx);
                        views::start::paint_tile(&ui, ui.p.area(), tile, d.preview(i));
                    })?;
                }
                if prev != r {
                    pose.glide(r.x, r.y, cx.motion.follow())?;
                }
                if group && !was_group {
                    pose.scale(Some(0.62), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    fade(&layer.visual, Some(0.45), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                }
                self.pins.insert(tile.clone(), (layer, pose, r, group));
            }
        }
        for (layer, ..) in old.into_values() {
            kids.Remove(&layer.visual)?;
        }
        Ok(())
    }

    /// Scroll no further than it takes to see all of `r`.
    fn show(&mut self, cx: &Cx, w: &What, r: Rect) -> Result<()> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        // Of what is higher than the view its beginning counts
        let r = rect(r.x, r.y, r.w, r.h.min(self.area.h - 2.0 * EDGE));
        if r.y < 60.0 {
            // At the top the heading above it comes along.
            self.go(cx, w, 0.0, spring)
        } else if r.y - EDGE < self.scroll {
            self.go(cx, w, r.y - EDGE, spring)
        } else if r.bottom() + EDGE > self.scroll + self.area.h {
            self.go(cx, w, r.bottom() + EDGE - self.area.h, spring)
        } else {
            Ok(())
        }
    }
    fn limit(&self) -> f32 {
        (self.total - self.area.h).max(0.0)
    }
    /// Put the mark on the edge where lines end, as far down as the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let (y, h) = self.marked();
        let w = if self.held { 6.0 } else { 3.0 };
        self.thumb.SetSize(Vector2 { X: (w * k).round(), Y: h * k })?;
        let x = if self.rtl { 1.0 } else { self.area.w - w - 1.0 };
        self.spot.glide((x * k).round(), y * k, spring)
    }
    /// Where the mark is, and how long.
    fn marked(&self) -> (f32, f32) {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        ((self.area.h - h) * self.scroll / self.limit().max(1.0), h)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.rest()?;
        (self.scroll, self.pushed) = (to, None);
        self.paint(cx, w, false)?;
        self.way.glide(0.0, -(to * cx.scale).round(), spring)?;
        self.mark(cx.scale, spring)?;
        self.glimpse(cx)
    }
    /// Go on as fast as a finger has pushed it, slower and slower, and no further than there is.
    fn push(&mut self, cx: &Cx, w: &What, speed: f32) -> Result<()> {
        let (was, to) = (self.scroll, (self.scroll + speed * PUSHED).clamp(0.0, self.limit()));
        if (to - was).abs() < 1.0 || cx.motion.reduced {
            return Ok(());
        }
        // With this one it neither jerks when the finger lifts nor runs over the end.
        let spring = Spring::new(speed / (to - was), 1.0);
        self.rest()?;
        (self.scroll, self.pushed) = (to, Some((Instant::now(), was, speed, spring)));
        self.paint(cx, w, false)?;
        self.way.toss((0.0, -(to * cx.scale).round()), (0.0, -speed * cx.scale), Some(spring), Duration::ZERO)?;
        self.mark(cx.scale, Some(spring))?;
        self.glimpse(cx)
    }
    /// A finger has come down on it. If it is still on its way, it stays where it is.
    fn stop(&mut self, cx: &Cx, w: &What) -> Result<bool> {
        let Some((since, from, speed, spring)) = self.pushed else { return Ok(false) };
        let at = spring.sample(from, speed, self.scroll, since.elapsed().as_secs_f32()).0;
        let far = (at - self.scroll).abs() > 2.0;
        if far {
            self.go(cx, w, at, None)?;
        }
        self.pushed = None;
        Ok(far)
    }
    /// Show for a moment where we are.
    fn glimpse(&self, cx: &Cx) -> Result<()> {
        if self.held {
            return Ok(());
        }
        let a = cx.gfx.compositor.CreateScalarKeyFrameAnimation()?;
        for (t, v) in [(0.1, 1.0), (0.6, 1.0), (1.0, 0.0)] {
            a.InsertKeyFrame(t, v)?;
        }
        a.SetDuration(smooth_compose::glass::span(Duration::from_millis(900)))?;
        self.thumb.StartAnimation(h!("Opacity"), &a)
    }
    /// make do with the room the glass has for it while that changes its height (`high`: the page with all of this on it,
    /// `along`: it shrinks into that room, or grows with it)
    fn squeeze(&self, glass: &Glass, k: f32, high: f32, along: bool) -> Result<()> {
        let a = px(self.area, k);
        glass.make_room(&self.clip, high - a.h)?;
        if along {
            self.scroller.SetCenterPoint(Vector3 { X: a.w / 2.0, Y: (self.scroll * k).round(), Z: 0.0 })?;
            glass.shrink(&self.scroller, high - a.h, a.h)?;
        }
        Ok(())
    }
    /// Begin where the page before this one had got to.
    fn resume(&mut self, cx: &Cx, w: &What, at: f32) -> Result<()> {
        self.scroll = at.clamp(0.0, self.limit());
        self.paint(cx, w, false)?;
        self.way.glide(0.0, -(self.scroll * cx.scale).round(), None)?;
        self.mark(cx.scale, None)
    }
}

/// A picture has two parts: the outer one glides to its place and grows under the pointer, the picture
/// inside gives way and hops.
struct Pic {
    holder: Pose,
    layer: Layer,
    inner: Pose,
}
/// A sprite on screen.
struct Live {
    sprite: Sprite,
    pic: Option<Pic>,
    dot: Option<Frame>,
    /// On the picture, and a part of it, so it grows and hops along. Painted apart, for it reaches over the edge.
    badge: Option<Layer>,
}
impl Live {
    fn wear(&mut self, cx: &Cx, s: &Sprite) -> Result<()> {
        let Some(Pic { layer: l, .. }) = &self.pic else { return Ok(()) };
        let Some(b) = &s.badge else {
            return self.badge.take().map_or(Ok(()), |old| l.visual.Children()?.Remove(&old.visual));
        };
        let new = self.badge.is_none();
        if new {
            let v = cx.gfx.layer()?;
            l.visual.Children()?.InsertAtTop(&v.visual)?;
            self.badge = Some(v);
        }
        let Some(v) = &self.badge else { return Ok(()) };
        if new || self.sprite.badge != s.badge || self.sprite.r.w != s.r.w || v.stale() {
            let (k, at) = (cx.scale, b.place(s.r));
            v.paint(at.w, at.h, k * if s.magnify { 2.0 } else { 1.0 }, |p| b.draw(p, p.area()))?;
            v.stretch()?;
            v.visual.SetSize(Vector2 { X: at.w * k, Y: at.h * k })?;
            v.visual.SetOffset(Vector3 { X: ((at.x - s.r.x) * k).round(), Y: ((at.y - s.r.y) * k).round(), Z: 0.0 })?;
        }
        Ok(())
    }
}

/// What a finger does to a list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    /// It has come down.
    Stop,
    By(f32),
    /// Lifted while it was moving this fast.
    Push(f32),
}

/// What can happen to a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Poke {
    Down,
    Up,
    /// So many units high.
    Hop(f32),
    Dip,
}
/// How far a hop goes when something opens, and when it only comes to the front.
pub const LEAP: f32 = 15.0;
pub const STEP: f32 = 6.0;

/// One content of the glass. Another panel is a new page fading in; another list under the
/// same chrome keeps this page and cross-fades only the list.
pub struct Page {
    root: ContainerVisual,
    above: ContainerVisual,
    /// Where the two are along the edge, if that is not up to the glass.
    poses: [Pose; 2],
    chrome: Layer,
    /// the same picture again for what is below the fold of the view, if it has one
    foot: Option<SpriteVisual>,
    lighter: Option<SpriteVisual>,
    size: Rect,
    /// where along the edge it is or is heading, if that is not up to the glass
    x: Option<f32>,
    body: Option<Body>,
    /// The list of the day, which scrolls apart from the other one.
    day: Option<Body>,
    hover: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    flash: Option<(crate::ui::Flash, Flash)>,
    marquee: Option<(Rect, String, Marquee)>,
    /// the one that is to be seen
    code: Option<Rc<Code>>,
    verse: Option<(Rect, String, Verse)>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    /// so long the upper part keeps to the upper edge of the glass and the rest to the lower one, while a stack in the list
    /// between them makes the page higher or lower
    hung: Option<Instant>,
    pub out: Out,
}

/// how the scrolled parts of a page give way to others
#[derive(Default)]
struct Turn<'a> {
    /// another list, which begins at its top and fades in while the old one goes
    swap: bool,
    /// how far the page has moved since
    by: (f32, f32),
    /// the glass they grow and shrink with, and how high the page was and is
    fold: Option<(&'a Glass, f32, f32)>,
    /// a stack of rows opens or closes: which, and all rows before that and now
    stacks: Option<&'a (Shift, Stacks, Stacks)>,
}

/// Live window pictures are drawn above our visuals, so a gliding ring would pass behind them.
fn ring_spring(follow: Option<Spring>, has_thumbs: bool) -> Option<Spring> {
    follow.filter(|_| !has_thumbs)
}

impl Page {
    fn new(cx: &Cx, glass: &Glass) -> Result<Page> {
        let c = &cx.gfx.compositor;
        let (root, above) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let chrome = cx.gfx.layer()?;
        root.Children()?.InsertAtTop(&chrome.visual)?;
        let page = Page {
            poses: [Pose::of(&root)?, Pose::of(&above)?],
            root,
            above,
            chrome,
            foot: None,
            lighter: None,
            size: Rect::default(),
            x: None,
            body: None,
            day: None,
            hover: None,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            flash: None,
            marquee: None,
            code: None,
            verse: None,
            sprites: HashMap::new(),
            gone: vec![],
            turned: false,
            held: None,
            hung: None,
            out: Out::default(),
        };
        glass.content.Children()?.InsertAtTop(&page.root)?;
        glass.above.Children()?.InsertAtTop(&page.above)?;
        Ok(page)
    }

    /// Tie it to the glass
    fn pin(&self, glass: &Glass, w: &What, size: Rect) -> Result<()> {
        [&self.root, &self.above].into_iter().try_for_each(|v| match w {
            w if stays(w) => glass.pin_down(v, size.w, size.h),
            // Its headline can be read before there is room for the rest
            What::Contributions(_) => glass.pin(v, size.w, size.h).and_then(|_| glass.hang(v, size.w)),
            _ => glass.pin(v, size.w, size.h),
        })
    }
    /// The page of the switcher stays where it is while the glass opens over it. Once that is open, they go together
    fn slide(&mut self, w: &What, to: f32, on: Option<Spring>) -> Result<()> {
        if !stays(w) || self.x == Some(to) {
            return Ok(());
        }
        // Any other has just been painted anew, with everything where it was
        let on = on.filter(|_| self.x.is_some() && *w == What::Switcher);
        self.x = Some(to);
        self.poses.iter().try_for_each(|p| p.slide(None, to, on, Duration::ZERO))
    }

    fn drop_part(&self, v: &impl Interface) {
        if let Ok(v) = v.cast::<Visual>() {
            let _ = self.root.Children().and_then(|c| c.Remove(&v));
        }
    }

    /// The scrolled part a place is in.
    fn part(&self, p: Place) -> Option<&Body> {
        match p {
            Place::Chrome(_) => None,
            Place::Body(_) => self.body.as_ref(),
            Place::Day(_) => self.day.as_ref(),
        }
    }
    /// Put a scrolled part where the chrome has left room for it. It stays where it was scrolled to,
    /// unless it shows something else now.
    fn lay(&mut self, cx: &Cx, w: &What, was: Option<Body>, room: Option<(Rect, f32)>, day: Option<Date>, t: &Turn) -> Result<Option<Body>> {
        let Some((area, total)) = room else {
            match (was, t.fold.zip(cx.motion.panel())) {
                (Some(b), _) if t.swap => self.retire(cx, b, t.by)?,
                (Some(b), Some(((glass, high, _), s))) => {
                    b.squeeze(glass, cx.scale, high, true)?;
                    self.gone.push((self.root.clone(), b.clip.cast()?, Instant::now() + Duration::from_secs_f32(s.settle(0.01))));
                }
                (Some(b), None) => self.drop_part(&b.clip),
                (None, _) => {}
            }
            return Ok(None);
        };
        let mut before = None;
        let mut b = match was {
            Some(b) if !t.swap && t.stacks.is_none() && b.area == area && b.total == total && b.day == day => b,
            was => {
                let mut b = Body::new(cx, &self.root, area, total, day)?;
                if let Some((glass, _, high)) = t.fold {
                    b.squeeze(glass, cx.scale, high, was.is_none())?;
                }
                if t.swap {
                    fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    if let Some(old) = was {
                        self.retire(cx, old, t.by)?;
                    }
                } else if let Some(old) = was {
                    self.drop_part(&old.clip);
                    b.scroll = match t.stacks {
                        Some((s, was, now)) => s.scroll(&was.rows, &now.rows, (now.high, area.h, EDGE), old.scroll).clamp(0.0, b.limit()),
                        None if old.day == day => old.scroll.clamp(0.0, b.limit()),
                        None => 0.0,
                    };
                    before = Some(old);
                }
                if self.out.upwards && day.is_none() {
                    b.scroll = b.limit();
                }
                b.way.glide(0.0, -(b.scroll * cx.scale).round(), None)?;
                // It must be in its place before it is seen for the first time.
                b.mark(cx.scale, None)?;
                b
            }
        };
        b.paint(cx, w, true)?;
        b.lay_card(cx, self.out.stacks.as_ref().filter(|_| day.is_none()).and_then(|s| s.card))?;
        if let Some((old, s)) = before.zip(t.stacks) {
            b.deal(cx, &old, s)?;
            self.shine_on(&old, &b, s, cx.scale)?;
        }
        b.middle(cx, w)?;
        // Another list begins with what is open in it
        if let Some(r) = b.out.open.filter(|_| t.swap) {
            b.resume(cx, w, r.y - EDGE)?;
        }
        Ok(Some(b))
    }

    /// The light of a click on a row of the old list stays there until it has gone out
    fn shine_on(&mut self, was: &Body, b: &Body, (shift, before, now): &(Shift, Stacks, Stacks), k: f32) -> Result<()> {
        let Some((fan, _)) = &b.fan else { return Ok(()) };
        let by = (shift.top(&now.rows) - shift.top(&before.rows)) * now.high * k;
        for (host, v, _) in self.gone.iter_mut().filter(|g| g.0 == was.scroller) {
            host.Children()?.Remove(&*v)?;
            *host = b.scroller.clone();
            host.Children()?.InsertAbove(&*v, &b.hover.visual)?;
            fan.take(v, v.Offset()?.Y + by)?;
        }
        Ok(())
    }

    /// The list that was there fades out under the new one, then goes. `by`: how far the page has moved since
    fn retire(&mut self, cx: &Cx, old: Body, by: (f32, f32)) -> Result<()> {
        let (out, at) = (cx.motion.content_out(), px(old.area, cx.scale));
        old.clip.SetOffset(Vector3 { X: at.x - by.0, Y: at.y - by.1, Z: 0.0 })?;
        fade(&old.clip, None, 0.0, out, Duration::ZERO)?;
        self.gone.push((self.root.clone(), old.clip.cast()?, Instant::now() + out));
        Ok(())
    }

    /// `at`: the glass' target in units of the interface. `swap`: another list under the same
    /// chrome, so the list cross-fades and starts at its top, however alike the two lists are.
    fn paint(&mut self, cx: &Cx, glass: &Glass, w: &What, at: Rect, swap: bool) -> Result<()> {
        let k = cx.scale;
        let p = px(at, k);
        let (was, folded) = (self.size, self.out.fold.is_some());
        let before = (self.out.body, self.out.stacks.take());
        let sized = (p.w, p.h) != (was.w, was.h);
        if sized {
            self.size = p;
            if self.hung.take().is_some() {
                self.loosen()?;
            }
            self.pin(glass, w, p)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
            if let Some(f) = self.foot.take() {
                self.drop_part(&f);
            }
        }
        // What an island has shown and told leaves from where it was
        let by = match w {
            What::Island(_) => (glass.anchor().0 * (was.w - p.w), glass.anchor().1 * (was.h - p.h)),
            _ => (0.0, 0.0),
        };
        // An island a little different: the new picture is there before the old one goes, so what is in both does not move.
        let soft = (swap && matches!(w, What::Island(_)) && !cx.motion.content_in().is_zero()).then_some(by);
        if soft.is_some() {
            let new = cx.gfx.layer()?;
            self.root.Children()?.InsertAbove(&new.visual, &self.chrome.visual)?;
            let old = std::mem::replace(&mut self.chrome, new);
            fade(&self.chrome.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
            self.part_out(cx, old.visual.cast()?, soft)?;
        }
        let mut out = Out::default();
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            views::draw(&mut ui, w);
            out = ui.done();
        })?;
        self.out = out;
        let stacks = self.shift(before, (p.h - was.h) / k).filter(|_| !swap);
        if let Some(on) = cx.motion.fan().filter(|_| sized && stacks.is_some()) {
            self.hung = Some(there(on));
        }
        if self.hung.is_some() {
            self.out.fold = self.out.body.map(|b| b.0.bottom());
        }
        self.fold(cx, folded)?;
        // The glass has yet to become as high as this, and takes everything along
        let folds = self.hung.is_some() || folded && self.foot.is_some() && p.h != was.h && !cx.motion.reduced;
        if let Some(f) = self.foot.as_ref().filter(|_| folds) {
            glass.hang(&self.root, p.w)?;
            glass.stand(f, p.h, 0.0)?;
        }
        self.lighten(cx, w, at)?;
        self.parts(cx, soft)?;
        self.sprites(cx)?;
        let (body, day) = (self.body.take(), self.day.take());
        self.body = self.lay(cx, w, body, self.out.body, None, &Turn { swap, by, fold: folds.then_some((glass, was.h, p.h)), stacks: stacks.as_ref() })?;
        self.day = self.lay(cx, w, day, self.out.day, Some(cx.st.day), &Turn::default())?;
        if let Some(b) = self.day.as_ref().filter(|_| self.hung.is_some()) {
            glass.stand(&b.clip, p.h, px(b.area, k).y)?;
        }
        self.weave(cx)?;
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
    }

    /// whether a stack of rows has opened or closed since `was`, if that is all that has happened. `by`: how much higher the page is
    fn shift(&self, was: (Option<(Rect, f32)>, Option<Stacks>), by: f32) -> Option<(Shift, Stacks, Stacks)> {
        let (a, b, was, now) = (was.0?.0, self.out.body?.0, was.1?, self.out.stacks.clone()?);
        let same = (a.x, a.y, a.w, was.high) == (b.x, b.y, b.w, now.high) && (b.h - a.h - by).abs() < 2.0;
        Some((Shift::between(&was.rows, &now.rows).filter(|_| same)?, was, now))
    }
    /// The glass is as high as the page again, so that is whole and tied to it like any other
    fn let_down(&mut self, glass: &Glass, w: &What) -> Result<()> {
        (self.hung, self.out.fold) = (None, None);
        if let Some(f) = self.foot.take() {
            self.drop_part(&f);
        }
        self.chrome.visual.SetClip(None)?;
        self.pin(glass, w, self.size)?;
        self.loosen()
    }
    /// The lists no longer keep to the edges of the glass, but are where they were made
    fn loosen(&self) -> Result<()> {
        if let Some(b) = &self.body {
            put(&b.clip, h!("Size.Y"), b.clip.Size()?.Y)?;
        }
        match &self.day {
            Some(b) => put(&b.clip, h!("Offset.Y"), b.clip.Offset()?.Y),
            None => Ok(()),
        }
    }

    /// cut the picture in two where the view has its fold, so that each part can keep to its own edge (`folded`: it is cut already)
    fn fold(&mut self, cx: &Cx, folded: bool) -> Result<()> {
        let c = &cx.gfx.compositor;
        let Some(y) = self.out.fold.map(|y| (y * cx.scale).round()) else {
            if let Some(f) = self.foot.take() {
                self.drop_part(&f);
            }
            return if folded { self.chrome.visual.SetClip(None) } else { Ok(()) };
        };
        if self.foot.is_none() {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(self.chrome.brush())?;
            self.root.Children()?.InsertBelow(&v, &self.chrome.visual)?;
            self.foot = Some(v);
        }
        let (foot, size) = (self.foot.as_ref().unwrap(), self.chrome.visual.Size()?);
        let (upper, lower) = (c.CreateInsetClip()?, c.CreateInsetClip()?);
        upper.SetBottomInset(size.Y - y)?;
        lower.SetTopInset(y)?;
        foot.SetSize(size)?;
        foot.SetClip(&lower)?;
        self.chrome.visual.SetClip(&upper)
    }
    /// a code that is new comes out dot by dot, or out of the one that was there
    fn weave(&mut self, cx: &Cx) -> Result<()> {
        let now = self.body.as_ref().and_then(|b| b.out.code.clone());
        let was = std::mem::replace(&mut self.code, now.as_ref().map(|c| c.1.clone()));
        let (time, Some((r, code)), Some(b)) = (cx.motion.weave(), now, &self.body) else { return Ok(()) };
        if time.is_zero() || was.as_ref() == Some(&code) {
            return Ok(());
        }
        let r = px(r, cx.scale);
        // The first one comes along with what it is on, which has to be there before it
        let after = if was.is_none() { cx.motion.content_in() } else { Duration::ZERO };
        let cover = code.change(was.as_deref(), (r.w / (code.size + 2) as f32).round() as usize).into_iter().map(|(dark, when)| (if dark { Color::BLACK } else { Color::WHITE }, when));
        // Without a cover the code is simply there
        if let Ok(v) = play::dissolve(cx.gfx, r, cover, after, time) {
            b.scroller.Children()?.InsertBelow(&v, &b.hover.visual)?;
            self.gone.push((b.scroller.clone(), v.cast()?, Instant::now() + after + time));
        }
        Ok(())
    }

    /// The glass cuts it, so it is as large as that even while that moves
    fn lighten(&mut self, cx: &Cx, w: &What, at: Rect) -> Result<()> {
        let Some(r) = views::lighter(cx.st, w, rect(0.0, 0.0, at.w, at.h)) else { return Ok(()) };
        let (r, c) = (px(r, cx.scale), &cx.gfx.compositor);
        if self.lighter.is_none() {
            let v = c.CreateSpriteVisual()?;
            self.root.Children()?.InsertAtBottom(&v)?;
            self.lighter = Some(v);
        }
        let v = self.lighter.as_ref().unwrap();
        v.SetBrush(&c.CreateColorBrushWithColor(ui_color(cx.st.pal.card))?)?;
        v.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        v.SetSize(Vector2 { X: r.w, Y: r.h })
    }

    /// Take a part away. `soft`: while another one comes in its place, and how far the page has moved since.
    fn part_out(&mut self, cx: &Cx, v: Visual, soft: Option<(f32, f32)>) -> Result<()> {
        let Some(by) = soft else {
            self.drop_part(&v);
            return Ok(());
        };
        let (at, time) = (v.Offset()?, cx.motion.content_in());
        v.SetOffset(Vector3 { X: at.X - by.0, Y: at.Y - by.1, ..at })?;
        fade(&v, None, 0.0, time, time.mul_f32(0.5))?;
        self.gone.push((self.root.clone(), v, Instant::now() + time.mul_f32(1.5)));
        Ok(())
    }

    fn parts(&mut self, cx: &Cx, soft: Option<(f32, f32)>) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                let spring = ring_spring(cx.motion.follow(), !self.out.thumbs.is_empty());
                self.ring.as_ref().unwrap().go(px(r, k), q * k, spring, Duration::ZERO)?;
            }
            None => {
                if let Some(f) = self.ring.take() {
                    self.drop_part(&f.visual);
                }
            }
        }
        match self.out.wave {
            Some((r, c)) => {
                let r = px(r, k);
                match &mut self.wave {
                    Some((at, col, w)) if *at == r => {
                        if *col != c {
                            *col = c;
                            w.color(cx.gfx, c)?;
                        }
                    }
                    _ => {
                        if let Some(w) = self.wave.take() {
                            self.part_out(cx, w.2.visual.cast()?, soft)?;
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        if soft.is_some() {
                            fade(&w.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        }
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.part_out(cx, w.2.visual.cast()?, soft)?;
                }
            }
        }
        if self.out.flash.as_ref() != self.flash.as_ref().map(|f| &f.0) {
            if let Some(f) = self.flash.take() {
                self.drop_part(&f.1.visual);
            }
            if let Some(f) = self.out.flash.clone() {
                let v = Flash::new(cx.gfx, px(f.r, k), k, &f.shape, f.col)?;
                kids.InsertAtTop(&v.visual)?;
                self.flash = Some((f, v));
            }
        }
        match self.out.marquee.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.marquee.as_ref().is_none_or(|m| m.0 != r || m.1 != t) {
                    if let Some(m) = self.marquee.take() {
                        self.part_out(cx, m.2.visual.cast()?, soft)?;
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s, reads_rtl(&t))?;
                    if soft.is_some() {
                        fade(&m.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.part_out(cx, m.2.visual.cast()?, soft)?;
                }
            }
        }
        match self.out.verse.clone() {
            Some((r, t, s)) => {
                let r = px(r, k);
                if self.verse.as_ref().is_none_or(|v| v.0 != r) {
                    if let Some(v) = self.verse.take() {
                        self.part_out(cx, v.2.visual.cast()?, soft)?;
                    }
                    let v = Verse::new(cx.gfx, r)?;
                    if soft.is_some() {
                        fade(&v.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                    }
                    kids.InsertAtTop(&v.visual)?;
                    self.verse = Some((r, String::new(), v));
                }
                // Another theme writes the same words anew.
                let now = format!("{t}\n{:?}", s.color);
                if let Some(v) = self.verse.as_mut().filter(|v| v.1 != now) {
                    let (on, time) = cx.motion.verse();
                    v.2.show(cx.gfx, k, &t, s, cx.st.rtl, on, time)?;
                    v.1 = now;
                }
            }
            None => {
                if let Some(v) = self.verse.take() {
                    self.part_out(cx, v.2.visual.cast()?, soft)?;
                }
            }
        }
        match self.out.caret {
            Some(r) => {
                if self.caret.is_none() {
                    let c = Caret::new(cx.gfx, pal.accent)?;
                    kids.InsertAtTop(&c.visual)?;
                    self.caret = Some(c);
                }
                self.caret.as_ref().unwrap().place(px(r, k))?;
            }
            None => {
                if let Some(c) = self.caret.take() {
                    self.drop_part(&c.visual);
                }
            }
        }
        Ok(())
    }

    /// Match the sprites on screen with the ones the view declared: move, change, add, remove.
    fn sprites(&mut self, cx: &Cx) -> Result<()> {
        let k = cx.scale;
        let kids = self.above.Children()?;
        let edge = cx.st.cfg.bar.edge;
        let (long, deep) = edge.turn((self.size.w, self.size.h));
        let list = std::mem::take(&mut self.out.sprites);
        let first = self.sprites.is_empty();
        let mut old = std::mem::take(&mut self.sprites);
        for s in &list {
            let r = px(s.r, k);
            let was = old.remove(&s.key);
            let fresh = was.is_none();
            let mut live = was.unwrap_or(Live { sprite: s.clone(), pic: None, dot: None, badge: None });
            let q = r.h / 2.0;
            match &s.draw {
                Drawn::Dot(col) => {
                    if live.dot.is_none() {
                        let f = Frame::new(cx.gfx, edge.turn((long * 4.0, deep * 2.0)), 0.0, *col)?;
                        kids.InsertAtBottom(&f.visual)?;
                        live.dot = Some(f);
                    }
                    let d = live.dot.as_ref().unwrap();
                    if live.sprite.draw != s.draw {
                        d.color(cx.gfx, *col)?;
                    }
                    d.go(r, q, cx.motion.follow(), cx.motion.content_in())?;
                }
                _ => {
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w || live.sprite.r.h != s.r.h;
                    if live.pic.is_none() {
                        let (holder, layer) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                        holder.Children()?.InsertAtTop(&layer.visual)?;
                        kids.InsertAtTop(&holder)?;
                        live.pic = Some(Pic { holder: Pose::of(&holder)?, inner: Pose::of(&layer.visual)?, layer });
                    }
                    let Pic { holder, layer: l, inner } = live.pic.as_ref().unwrap();
                    if fresh || changed || l.stale() {
                        // Twice the pixels where the picture may grow.
                        let more = if s.magnify { 2.0 } else { 1.0 };
                        l.paint(s.r.w, s.r.h, k * more, |p| {
                            let a = p.area();
                            draw_sprite(p, &cx.st.pal, &s.draw, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    if fresh || changed {
                        // It stands on the edge of the screen; the mark turns around its middle. One can take the place of the other.
                        let ground = if s.draw.turns() { (0.5, 0.5) } else { edge.anchor() };
                        l.visual.SetCenterPoint(Vector3 { X: r.w * ground.0, Y: r.h * ground.1, Z: 0.0 })?;
                        // A picture that came while Start is open does not lie on its side.
                        let angle = if s.draw.turns() && self.turned { 90.0 } else { 0.0 };
                        inner.turn(angle, None)?;
                    }
                    if fresh && s.magnify {
                        let ground = edge.anchor();
                        holder.visual.SetCenterPoint(Vector3 { X: r.w * ground.0, Y: r.h * ground.1, Z: 0.0 })?;
                        if cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            cx.lens.attach(&holder.visual, 92.0 * k, cx.st.cfg.bar.grows(), edge.upright())?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        holder.glide(r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(&holder.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        if !matches!(s.draw, Drawn::Label(..)) {
                            inner.scale(Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                        }
                    }
                }
            }
            live.wear(cx, s)?;
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            let is_label = matches!(l.sprite.draw, Drawn::Label(..));
            let v: Visual = match (&l.pic, &l.dot) {
                (Some(p), _) => {
                    if !is_label {
                        p.inner.zoom(None, 0.4, out)?;
                    }
                    p.holder.visual.clone()
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        // New ones came in on top.
        self.raise_held()
    }
    fn raise_held(&self) -> Result<()> {
        if let Some(p) = self.held.as_ref().and_then(|k| self.sprites.get(k)?.pic.as_ref()) {
            let kids = self.above.Children()?;
            kids.Remove(&p.holder.visual)?;
            kids.InsertAtTop(&p.holder.visual)?;
        }
        Ok(())
    }
    /// Hold a sprite under the pointer, in front of the others. `at`: where along the bar its middle is.
    pub fn carry(&mut self, edge: Edge, key: &str, at: f32, k: f32) -> Result<()> {
        if self.held.as_deref() != Some(key) {
            self.held = Some(key.into());
            self.raise_held()?;
        }
        if let Some((p, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            let r = edge.slide(s.r, at - edge.turn((s.r.w, s.r.h)).0 / 2.0);
            p.holder.glide((r.x * k).round(), (r.y * k).round(), None)?;
        }
        Ok(())
    }

    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some(v) = self.sprites.get(key).and_then(|l| Some(&l.pic.as_ref()?.inner)) else { return Ok(()) };
        let up = |by: f32| cx.st.cfg.bar.edge.inward(by * cx.scale);
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => v.scale(None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => v.scale(None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => v.scale(None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(v, up(high), cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(v, up(-7.0), cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `at` is where along the page that is.
    pub fn emerge(&self, cx: &Cx, at: f32, after: Duration) -> Result<()> {
        let edge = cx.st.cfg.bar.edge;
        let (x, y) = edge.inward(-30.0 * cx.scale);
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some(p) = &l.pic else { continue };
            let far = (edge.turn(l.sprite.r.center_point()).0 - at).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            if edge.upright() {
                p.inner.slide(on.map(|_| x), 0.0, on, after)?;
            } else {
                p.inner.rise(on.map(|_| y), 0.0, on, after)?;
            }
            p.inner.scale(on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// Put the pictures and dots where they belong, for the reason `Glass::settle` gives. `k`: the scale of the screen.
    pub fn settle(&self, k: f32) -> Result<()> {
        for (key, l) in &self.sprites {
            if let Some(d) = &l.dot {
                d.settle()?;
            }
            let Some(p) = &l.pic else { continue };
            if self.held.as_ref() != Some(key) {
                let r = px(l.sprite.r, k);
                p.holder.glide(r.x, r.y, None)?;
            }
            p.inner.glide(0.0, 0.0, None)?;
            p.inner.scale(None, 1.0, None, Duration::ZERO)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw.turns()).and_then(|l| l.pic.as_ref()) {
            Some(p) => p.inner.turn(if on { 90.0 } else { 0.0 }, cx.motion.panel()),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            _ => self.part(p).map(|b| &b.hover),
        };
        if let Some(f) = frame {
            let (by, on) = if at.is_some() { (2.0 * k, cx.motion.feedback()) } else { (0.0, cx.motion.bounce()) };
            f.squeeze(by, on)?;
        }
        let time = cx.motion.bloom();
        let Some(((x, y), (r, q))) = at.zip(self.spot(p).and_then(|s| Some((s.lit, s.glow?)))).filter(|_| !time.is_zero()) else { return Ok(()) };
        let c = cx.st.pal.glow;
        let light = c.alpha((c.a * 3.2).min(0.5));
        // Above what is painted, below what moves.
        let (host, above, x, y): (_, Visual, _, _) = match self.part(p) {
            Some(b) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
    }

    pub fn drag_icon(&self, cx: &Cx, tile: &smooth_core::start::Tile) -> Result<DragIcon> {
        let layer = cx.gfx.layer()?;
        layer.paint(DRAG_SIZE, DRAG_SIZE, cx.scale, |p| views::start::drag_icon(&Ui::new(p, cx.st, cx.ctx), tile))?;
        layer.visual.SetOpacity(0.85)?;
        self.above.Children()?.InsertAtTop(&layer.visual)?;
        Ok(DragIcon { host: self.above.clone(), layer })
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        if let Some(w) = &self.wave {
            let _ = w.2.set(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.wave.is_some()
    }

    /// What is at a point of the page. Later spots lie on top of earlier ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<Place> {
        for (b, place) in [(&self.body, Place::Body as fn(usize) -> Place), (&self.day, Place::Day)] {
            if let Some(b) = b.as_ref().filter(|b| b.area.contains(x, y)) {
                let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
                return b.out.spots.iter().rposition(|s| !s.unseen && s.r.contains(bx, by)).map(place);
            }
        }
        self.out.spots.iter().rposition(|s| !s.unseen && s.r.contains(x, y)).map(Place::Chrome)
    }
    /// Grid position including the gutters, in the same coordinates as the painted cells.
    pub fn pin_cell(&self, x: f32, y: f32) -> Option<Zone> {
        let b = self.body.as_ref().filter(|b| b.area.contains(x, y))?;
        let (x, y) = (x - b.area.x, y - b.area.y + b.scroll);
        let (i, r) = b.out.pin_cells.iter().enumerate().find(|(_, r)| r.contains(x, y))?;
        let along = (x - r.x) / r.w;
        Some(Zone::at(i, if b.rtl { 1.0 - along } else { along }, (y - r.y) / r.h))
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) | Place::Day(i) => self.part(p)?.out.spots.get(i),
        }
    }
    /// where the button is that brings out the older notifications of this sender, or puts them back
    pub fn unfolds(&self, from: &str) -> Option<Place> {
        self.order().into_iter().find(|p| self.spot(*p).is_some_and(|s| matches!(&s.act, Act::Unfold(f) if f == from)))
    }
    /// where what has this key has gone, if it is not at `p` any more
    pub fn named(&self, name: &str, p: Place) -> Option<Place> {
        let same = |p: &Place| self.spot(*p).is_some_and(|s| s.key() == name);
        Some(p).filter(same).or_else(|| self.order().into_iter().find(same))
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(self.part(p).map_or(r, |b| r.offset(b.area.x, b.area.y - b.scroll)))
    }
    /// Whether a place can be seen, or has been scrolled away. `r` is where it is on the page.
    pub fn in_view(&self, p: Place, r: Rect) -> bool {
        self.part(p).is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above a scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let mut chrome: Vec<usize> = (0..self.out.spots.len()).collect();
        let mut all = vec![];
        for (b, place) in [(&self.body, Place::Body as fn(usize) -> Place), (&self.day, Place::Day)] {
            let Some(b) = b else { continue };
            let (top, bottom) = chrome.into_iter().partition(|i| self.out.spots[*i].r.y < b.area.y);
            chrome = bottom;
            all.extend(Vec::into_iter(top).map(Place::Chrome).chain((0..b.out.spots.len()).map(place)));
        }
        all.extend(chrome.into_iter().map(Place::Chrome));
        all
    }
    /// The place of a field's text on the page and the size of its letters.
    pub fn edit(&self, f: Field) -> Option<(Rect, f32)> {
        let find = |o: &Out| o.edits.iter().find(|e| e.0 == f).map(|e| (e.1, e.2));
        find(&self.out).or_else(|| {
            let b = self.body.as_ref()?;
            find(&b.out).map(|(r, s)| (r.offset(b.area.x, b.area.y - b.scroll), s))
        })
    }
    /// The caret on the page, for input methods.
    pub fn caret(&self) -> Option<Rect> {
        self.out.caret.or_else(|| {
            let b = self.body.as_ref()?;
            b.out.caret.map(|r| r.offset(b.area.x, b.area.y - b.scroll))
        })
    }

    pub fn hover(&mut self, cx: &Cx, p: Option<Place>) -> Result<()> {
        let k = cx.scale;
        let glow = p.and_then(|p| self.spot(p).and_then(|s| Some((p, s.lit, s.glow?))));
        let (line, col) = light(cx, p.and_then(|p| self.spot(p)).is_some_and(|s| s.outlined));
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| spring.filter(|_| f.seen().is_some_and(|a| hover_neighbors(a, r)));
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = hover(cx, (self.size.w, self.size.h))?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                let r = px(r, k);
                f.look(cx.gfx, line, col)?;
                f.go(r, q * k, near(f, r), time)?;
            }
            Some((p, r, q)) => {
                let r = px(r, k);
                if let Some(b) = self.body.as_mut().filter(|b| matches!(p, Place::Body(_)) && b.fan.is_some() && b.hover.at() != Some(r)) {
                    // The rows have yet to get there
                    b.later = Some((r, q * k, time));
                    b.hover.hide(time)?;
                } else if let Some(b) = self.part(p) {
                    b.hover.look(cx.gfx, line, col)?;
                    b.hover.go(r, q * k, near(&b.hover, r), time)?;
                }
            }
            None => {}
        }
        let on = glow.map(|g| g.0);
        // Over nothing it may only be on its way to the next one.
        let wait = if on.is_some() { Duration::ZERO } else { time.mul_f32(0.5) };
        if let Some(f) = self.hover.as_ref().filter(|_| !matches!(on, Some(Place::Chrome(_)))) {
            f.hide_after(time, wait)?;
        }
        if let Some(b) = self.body.as_mut().filter(|_| !matches!(on, Some(Place::Body(_)))) {
            b.later = None;
            b.hover.hide_after(time, wait)?;
        }
        if let Some(b) = self.day.as_ref().filter(|_| !matches!(on, Some(Place::Day(_)))) {
            b.hover.hide_after(time, wait)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        for f in [&self.body, &self.day].into_iter().flatten().filter_map(|b| b.focus.as_ref()) {
            f.hide(Duration::ZERO)?;
        }
        let Some((p, r, q)) = p.and_then(|p| self.spot(p).map(|s| (p, s.lit, s.glow.unwrap_or(10.0)))) else { return Ok(()) };
        let k = cx.scale;
        let make = |w: f32, h: f32| Frame::new(cx.gfx, (w, h), (2.0 * k).round(), cx.st.pal.text);
        match p {
            Place::Chrome(_) => {
                if self.focus.is_none() {
                    let f = make(self.size.w, self.size.h)?;
                    self.root.Children()?.InsertAtTop(&f.visual)?;
                    self.focus = Some(f);
                }
                self.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)
            }
            Place::Body(_) | Place::Day(_) => {
                let Some(b) = (if matches!(p, Place::Day(_)) { &mut self.day } else { &mut self.body }) else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                let f = b.focus.as_ref().unwrap();
                f.go(px(r, k), q * k, None, Duration::ZERO)?;
                if let Some((fan, _)) = &b.fan {
                    fan.take(&f.visual, 0.0)?;
                }
                b.show(cx, w, r)
            }
        }
    }

    /// whether that frame is where this place is now
    pub fn focused(&self, k: f32, p: Place) -> bool {
        let frame = match p {
            Place::Chrome(_) => self.focus.as_ref(),
            _ => self.part(p).and_then(|b| b.focus.as_ref()),
        };
        self.spot(p).is_some_and(|s| frame.and_then(|f| f.at()) == Some(px(s.lit, k)))
    }

    /// Bring what is selected or open in the scrolled part into view.
    pub fn reveal(&mut self, cx: &Cx, w: &What) -> Result<()> {
        match self.body.as_mut().and_then(|b| Some((b.out.ring.map(|r| r.0).or(b.out.open)?, b))) {
            Some((r, b)) => b.show(cx, w, r),
            None => Ok(()),
        }
    }
    /// Bring row `i` of the list of the day into view.
    pub fn reveal_event(&mut self, cx: &Cx, w: &What, i: usize) -> Result<()> {
        match &mut self.day {
            Some(b) => b.show(cx, w, views::day_row(b.area.w, i)),
            None => Ok(()),
        }
    }
    /// Returns whether there was anything to scroll. The list of the day scrolls when the pointer is on it,
    /// the other one from anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, at: Option<(f32, f32)>, turn: crate::win::Wheel) -> Result<bool> {
        // A touchpad brings its own momentum. With a spring on top the list would trail behind the fingers.
        let spring = cx.motion.follow().filter(|_| !turn.fine).map(|s| Spring::new(s.omega, 1.0));
        match self.list(at) {
            Some(b) => b.go(cx, w, b.scroll + turn.distance(crate::win::wheel_lines(), b.area.h), spring).map(|_| true),
            None => Ok(false),
        }
    }
    fn list(&mut self, at: Option<(f32, f32)>) -> Option<&mut Body> {
        let day = self.day.as_mut().filter(|b| b.limit() > 0.0 && at.is_some_and(|(x, y)| b.area.contains(x, y)));
        day.or(self.body.as_mut()).filter(|b| b.limit() > 0.0)
    }
    /// The same with a finger that came down at `at`.
    pub fn finger(&mut self, cx: &Cx, w: &What, at: Option<(f32, f32)>, does: Pull) -> Result<bool> {
        match (self.list(at), does) {
            (None, _) => Ok(false),
            (Some(b), Pull::Stop) => b.stop(cx, w),
            (Some(b), Pull::By(d)) => b.go(cx, w, b.scroll + d, None).map(|_| true),
            (Some(b), Pull::Push(speed)) => b.push(cx, w, speed).map(|_| true),
        }
    }
    /// The edge a list is dragged by, if that is where the point is: how far down the mark it is held.
    pub fn edge(&self, x: f32, y: f32) -> Option<f32> {
        let b = self.body.as_ref().filter(|b| b.limit() > 0.0)?;
        let ((top, h), down) = (b.marked(), y - b.area.y);
        let on = rect(if b.rtl { b.area.x } else { b.area.right() - GRIP }, b.area.y, GRIP, b.area.h).contains(x, y);
        on.then(|| if (top..=top + h).contains(&down) { down - top } else { h / 2.0 })
    }
    /// The pointer has come to that edge, or left it.
    pub fn hold(&mut self, cx: &Cx, on: bool) -> Result<()> {
        let Some(b) = &mut self.body else { return Ok(()) };
        b.held = on;
        b.mark(cx.scale, None)?;
        fade(&b.thumb, None, on as u8 as f32, cx.motion.content_in(), Duration::ZERO)
    }
    /// Scroll until the mark is at `top`.
    pub fn drag(&mut self, cx: &Cx, w: &What, top: f32) -> Result<()> {
        let Some(b) = &mut self.body else { return Ok(()) };
        let room = (b.area.h - b.marked().1).max(1.0);
        b.go(cx, w, (top - b.area.y) / room * b.limit(), None)
    }

    /// Let the glass start opening before revealing its contents.
    fn enter(&self, motion: Motion, w: &What, (ax, ay): (f32, f32)) -> Result<()> {
        let (out, into) = (motion.content_out(), motion.content_in());
        if into.is_zero() {
            return Ok(());
        }
        for p in &self.poses {
            if *w == What::Switcher {
                // Its cards, which it knows nothing of, are there as soon as the glass is
                fade(&p.visual, Some(0.0), 1.0, out, Duration::ZERO)?;
                continue;
            }
            fade(&p.visual, Some(0.0), 1.0, into, out / 2)?;
            // It opens up together with the glass.
            p.visual.SetCenterPoint(Vector3 { X: self.size.w * ax, Y: self.size.h * ay, Z: 0.0 })?;
            p.zoom(Some(0.95), 1.0, into * 3)?;
        }
        Ok(())
    }
    fn leave(&self, time: Duration) -> Result<()> {
        fade(&self.root, None, 0.0, time, Duration::ZERO)?;
        fade(&self.above, None, 0.0, time, Duration::ZERO)
    }
    fn tick(&mut self, now: Instant) -> Option<Instant> {
        // Touching the compositor without need would wake this thread again, forever.
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        if let Some(b) = self.body.as_mut().filter(|b| b.fan.as_ref().is_some_and(|f| now >= f.1)) {
            let _ = b.rest();
        }
        let fan = self.body.as_ref().and_then(|b| b.fan.as_ref()).map(|f| f.1);
        self.gone.iter().map(|g| g.2).chain(fan).chain(self.hung).min()
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        let _ = remove(&self.root);
        let _ = remove(&self.above);
    }
}

pub struct Surface {
    pub what: What,
    key: views::Key,
    /// The list under the chrome changed since anyone asked: places have new numbers.
    pub swapped: bool,
    pub glass: Glass,
    pub page: Page,
    old: Vec<(Page, Instant)>,
    /// Where it is or is heading, in units of the interface.
    pub rect: Rect,
    /// something of it could not be painted
    torn: bool,
}

impl Surface {
    /// `anchor`: the point that stays while the glass grows.
    pub fn new(cx: &Cx, style: &GlassStyle, overlay: (f32, f32), what: &What, r: Rect, anchor: (f32, f32)) -> Result<Surface> {
        let glass = Glass::new(cx.gfx, overlay)?;
        if matches!(what, What::Menu(_) | What::StartFolder(_)) {
            glass.over()?;
        }
        glass.style(style, &cx.st.pal)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, what, cx.ctx.monitor), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], rect: r, torn: false };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        s.page.slide(what, px(r, cx.scale).x, None)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(cx.st, &self.what, (r.w, r.h)) * cx.scale }
    }
    /// Find the icon on the current page, including its scroll offset and monitor scale.
    pub fn folder_icon(&self, id: u32, scale: f32) -> Option<Shape> {
        let body = self.page.body.as_ref()?;
        let index = body.out.spots.iter().position(|s| matches!(s.act, Act::StartTile(Tile::Folder(f)) if f == id))?;
        let at = Place::Body(index);
        let icon = views::start::tile_icon(self.page.place(at)?);
        self.page.in_view(at, icon).then(|| Shape { rect: px(icon.offset(self.rect.x, self.rect.y), scale), radius: views::start::FOLDER_RADIUS * scale })
    }
    pub fn unfold(&self, cx: &Cx, icon: Option<Shape>) -> Result<()> {
        if self.glass.leaving() {
            // Reverse both fades and the shape spring without jumping back to the icon.
            for v in [&self.page.root, &self.page.above] {
                fade(v, None, 1.0, cx.motion.content_in(), Duration::ZERO)?;
            }
        } else {
            if let Some(from) = icon.filter(|_| !cx.motion.reduced) {
                self.glass.move_to(from, None)?;
            }
            self.page.enter(cx.motion, &self.what, self.glass.anchor())?;
        }
        self.glass.move_to(self.shape(cx, self.rect), cx.motion.panel())?;
        self.glass.fade_in(cx.motion.content_in())
    }
    pub fn fold(&self, motion: Motion, icon: Option<Shape>) -> Result<()> {
        let out = motion.content_out();
        // When Start itself is going away, the icon is no longer there.
        let Some(to) = icon else { return self.glass.fade_out(out) };
        self.page.leave(out)?;
        self.glass.move_to(to, motion.retreat())?;
        self.glass.fade_out(self.glass.left(Instant::now()))
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let painted = self.repaint(cx, what, r, dirty);
        self.torn = painted.is_err();
        self.rect = r;
        // Rows that make room for others and the glass around them go together
        let spring = self.page.hung.and(cx.motion.fan()).or(spring);
        painted.and(self.page.slide(what, px(r, cx.scale).x, spring)).and(self.glass.move_to(self.shape(cx, r), spring))
    }
    fn repaint(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32) -> Result<()> {
        let key = views::key(cx.st, what, cx.ctx.monitor);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        // The words of a bubble that stays where it is simply change.
        let still = matches!(what, What::Tip(_)) && (self.rect.cx() - r.cx()).abs() < 1.0 && self.rect.y == r.y;
        if change == views::Change::InPlace && other && !still && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if let (What::Island(i), views::Change::InPlace, true) = (what, change, sized) {
            let form = |r: Rect| views::bar::form(cx.st, &cx.gfx.shared, cx.ctx, *i, cx.st.cfg.bar.edge.turn((r.w, r.h)).0);
            if form(self.rect) != form(r) {
                change = views::Change::Page;
            }
        }
        if self.torn {
            // Nobody knows what is on the page, so it takes a new one
            change = views::Change::Page;
        }
        if change == views::Change::Content {
            // The chrome is painted again where it stands; only the list cross-fades.
            self.key = key;
            self.swapped = true;
            self.page.paint(cx, &self.glass, what, r, true)?;
        } else if change == views::Change::Page {
            self.key = key;
            let ring = self.page.ring.as_ref().and_then(|f| f.at());
            let mut next = Page::new(cx, &self.glass)?;
            // The selection frame crosses over from the old page.
            if let Some(at) = ring {
                let f = Frame::new(cx.gfx, (px(r, cx.scale).w, px(r, cx.scale).h), (2.0 * cx.scale).round(), cx.st.pal.accent)?;
                f.go(at, 12.0 * cx.scale, None, Duration::ZERO)?;
                next.root.Children()?.InsertAtTop(&f.visual)?;
                next.size = px(r, cx.scale);
                next.pin(&self.glass, what, next.size)?;
                next.ring = Some(f);
            }
            next.paint(cx, &self.glass, what, r, false)?;
            let out = cx.motion.content_out();
            // The pages change places even if they do not move: one of them would stay for good.
            let entered = next.enter(cx.motion, what, self.glass.anchor());
            let was = std::mem::replace(&mut self.page, next);
            let left = was.leave(out);
            self.old.push((was, Instant::now() + out));
            entered.and(left)?;
        } else if sized || other || dirty & views::topics(what) != 0 {
            self.page.paint(cx, &self.glass, what, r, false)?;
        }
        Ok(())
    }
    /// Go back into the edge it came from; what is on it is gone before that
    pub fn roll_up(&self, motion: Motion) -> Result<()> {
        self.page.leave(motion.content_out())?;
        self.glass.roll_up(motion.unroll())
    }
    /// Colours or sizes changed: start over, without a transition.
    pub fn redo(&mut self, cx: &Cx, style: &GlassStyle) -> Result<()> {
        self.glass.style(style, &cx.st.pal)?;
        self.old.clear();
        let mut next = Page::new(cx, &self.glass)?;
        next.code = self.page.code.take();
        next.paint(cx, &self.glass, &self.what, self.rect, false)?;
        next.slide(&self.what, px(self.rect, cx.scale).x, None)?;
        if let (Some(b), Some(old)) = (&mut next.body, &self.page.body) {
            b.resume(cx, &self.what, old.scroll)?;
        }
        if let (Some(b), Some(old)) = (&mut next.day, &self.page.day) {
            b.resume(cx, &self.what, old.scroll)?;
        }
        self.page = next;
        self.torn = false;
        Ok(())
    }
    /// an island without what it is telling, which is below or above the rest of it, or beside that on an upright bar
    pub fn usual(&self) -> Rect {
        let r = self.rect;
        match (&self.what, self.page.out.body) {
            (What::Island(_), Some((a, _))) if a.w < r.w => rect(r.x + if a.x > 0.0 { 0.0 } else { a.w }, r.y, r.w - a.w, r.h),
            (What::Island(_), Some((a, _))) => rect(r.x, r.y + if a.y > 0.0 { 0.0 } else { a.h }, r.w, r.h - a.h),
            _ => r,
        }
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        self.old.retain(|o| now < o.1);
        if self.glass.leaving() {
            // It takes the page along as that is
            self.page.hung = None;
        } else if self.page.hung.is_some_and(|t| now >= t) {
            let _ = self.page.let_down(&self.glass, &self.what);
        }
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}

fn hover_neighbors(a: Rect, r: Rect) -> bool {
    // Rounding both edges in px can give equal logical slots widths one pixel apart.
    let dx = (a.cx() - r.cx()).abs();
    let dy = (a.cy() - r.cy()).abs();
    (a.w - r.w).abs() <= 1.0 && dx.min(dy) < 1.0 && dx.hypot(dy) < r.w.max(r.h) * 1.6
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{IconRef, Offer, Quick, Subject, Tab, To};
    use crate::ui::g;
    use smooth_compose::Backdrop;
    use smooth_core::config::Island;
    use smooth_core::github::{Deed, News};
    use smooth_core::hotspot::Obstacle;
    use smooth_core::layout::Seat;
    use smooth_core::run::Origin;

    #[test]
    fn a_page_that_loses_its_fold_is_whole_again() {
        let (_queue, gfx) = views::paper();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let (mut st, lens, glass) = (State::new(Default::default(), look), Lens::new(&gfx).unwrap(), Glass::new(&gfx, (1920.0, 1080.0)).unwrap());
        let (w, ctx) = (What::Quick(Quick::Hotspot), Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 });
        let mut page = None;
        // On, off, and then there is nothing to share. In the end it is back
        for (on, barred) in [(true, None), (false, None), (false, Some(Obstacle::Offline)), (false, None), (true, None)] {
            (st.hotspot.on, st.hotspot.barred) = (on, barred);
            let cx = Cx { gfx: &gfx, st: &st, motion: Motion::default(), ctx, scale: 1.0, lens: &lens };
            let (wide, high) = views::size(&st, &gfx.shared, ctx, &w);
            let page = page.get_or_insert_with(|| Page::new(&cx, &glass).unwrap());
            page.paint(&cx, &glass, &w, rect(0.0, 0.0, wide, high), false).unwrap();
            let cut = page.chrome.visual.Clip().is_ok();
            assert_eq!((cut, page.foot.is_some()), (barred.is_none(), barred.is_none()), "on: {on}, {barred:?}");
        }
    }

    #[test]
    fn the_pointer_finds_a_button_only_once_it_is_painted() {
        let (_queue, gfx) = views::paper();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let (mut st, lens, glass) = (State::new(Default::default(), look), Lens::new(&gfx).unwrap(), Glass::new(&gfx, (1920.0, 1080.0)).unwrap());
        (st.github, st.github_account) = (vec![(st.today(), 1, 3)], Some("ada".into()));
        st.github_news = News::read(r#"[{"id": "7", "repository": {"full_name": "ada/notes"}}]"#);
        let (w, mut page) = (What::Widget(Island::Github), None);
        for at in [None, Some("7".to_string())] {
            let out = at.is_some();
            st.github_at[0] = at;
            let cx = cx(&gfx, &st, &lens);
            let (wide, high) = views::size(&st, &gfx.shared, cx.ctx, &w);
            let page = page.get_or_insert_with(|| Page::new(&cx, &glass).unwrap());
            page.paint(&cx, &glass, &w, rect(0.0, 0.0, wide, high), false).unwrap();
            let b = page.body.as_ref().unwrap();
            let n = b.out.spots.iter().position(|s| matches!(s.act, Act::News(_, Deed::Done))).unwrap();
            let r = b.out.spots[n].r.offset(b.area.x, b.area.y - b.scroll);
            assert_eq!(page.hit(r.cx(), r.cy()), Some(Place::Body(if out { n } else { n - 1 })), "until then the row is there");
            assert!(page.order().contains(&Place::Body(n)), "the keyboard finds it all the same");
        }
    }

    fn cx<'a>(gfx: &'a Rc<Gfx>, st: &'a State, lens: &'a Lens) -> Cx<'a> {
        Cx { gfx, st, motion: Motion::default(), ctx: Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 }, scale: 1.0, lens }
    }
    #[test]
    fn an_island_keeps_what_it_always_shows_where_it_is() {
        let (_queue, gfx) = views::paper();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let (lens, style, screen) = (Lens::new(&gfx).unwrap(), GlassStyle::new(&gfx, Backdrop::Solid, 1.0, (1.0, 1.0), (0.0, 1.0)).unwrap(), (1920.0, 1080.0));
        for (edge, title) in Edge::ALL.iter().flat_map(|e| [(*e, "Short"), (*e, "So long that the island has to become wider for it")]) {
            let (mut st, what) = (State::new(Default::default(), look), What::Island(Island::Status));
            st.cfg.bar.edge = edge;
            let place = |st: &State| {
                let (len, deep) = edge.turn(views::size(st, &gfx.shared, cx(&gfx, st, &lens).ctx, &what));
                edge.place(screen, Seat { at: 500.0 - (len / 2.0).floor(), len, off: 10.0, deep })
            };
            let mut s = Surface::new(&cx(&gfx, &st, &lens), &style, screen, &what, place(&st), edge.anchor()).unwrap();
            let spots = |s: &Surface| s.page.out.spots.iter().map(|x| edge.seat(screen, x.r.offset(s.rect.x, s.rect.y))).collect::<Vec<_>>();
            let (quiet, all, rest) = (s.rect, spots(&s), s.usual());
            assert_eq!(rest, quiet);

            st.tell(Island::Status, Subject::Charger, title, "", To::Sender, Duration::from_secs(9));
            s.update(&cx(&gfx, &st, &lens), &what, place(&st), 0, None).unwrap();
            let [now, before, inner] = [s.rect, quiet, s.usual()].map(|r| edge.seat(screen, r));
            assert_eq!((inner.off, inner.deep), (before.off, before.deep), "{edge:?}");
            // Beside an upright bar the words need more room than that
            assert!(now.deep == before.deep + views::bar::NOTICE || edge.upright() && now.deep > before.deep + views::bar::NOTICE, "{edge:?}: {now:?}");
            assert!(spots(&s).iter().zip(&all).all(|(a, b)| (a.at - b.at).abs() <= 1.0 && (a.off, a.len, a.deep) == (b.off, b.len, b.deep)), "{title} {edge:?}: {:?} {all:?}", spots(&s));
            let b = s.page.body.as_ref().unwrap();
            assert_eq!(s.page.hit(b.area.x + 40.0, b.area.cy()), Some(Place::Body(0)));
            let (clip, page) = (b.clip.clone(), s.rect);

            // It leaves from where it was, although the page is smaller now
            let was = clip.Offset().unwrap();
            st.take_notice(Island::Status);
            s.update(&cx(&gfx, &st, &lens), &what, place(&st), 0, None).unwrap();
            assert_eq!((s.rect, spots(&s)), (quiet, all));
            let (is, (ax, ay)) = (clip.Offset().unwrap(), edge.anchor());
            assert_eq!((is.X, is.Y), (was.X - ax * (page.w - quiet.w), was.Y - ay * (page.h - quiet.h)), "{edge:?}");
        }
    }

    #[test]
    fn the_bolt_goes_on_flashing_while_the_island_is_painted_again() {
        let (_queue, gfx) = views::paper();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let (lens, style) = (Lens::new(&gfx).unwrap(), GlassStyle::new(&gfx, Backdrop::Solid, 1.0, (1.0, 1.0), (0.0, 1.0)).unwrap());
        let (mut st, what) = (State::new(Default::default(), look), What::Island(Island::Status));
        let battery = |percent, plugged| Some(smooth_platform::power::Battery { percent, charging: plugged, plugged, saver: false, minutes: None });
        (st.battery, st.drip.slow) = (battery(40, true), true);
        let mut s = Surface::new(&cx(&gfx, &st, &lens), &style, (1920.0, 1080.0), &what, rect(800.0, 990.0, 200.0, 60.0), (0.5, 1.0)).unwrap();
        let bolt = s.page.flash.as_ref().unwrap().1.visual.clone();
        for percent in 41..45 {
            (st.now, st.battery) = (st.now + 60, battery(percent, true));
            s.update(&cx(&gfx, &st, &lens), &what, s.rect, u32::MAX, None).unwrap();
            assert!(s.page.flash.as_ref().unwrap().1.visual == bolt && bolt.Parent().is_ok(), "{percent} %");
        }
        for (slow, plugged, animations) in [(false, true, true), (true, false, true), (true, true, false)] {
            (st.drip.slow, st.battery, st.look.animations) = (true, battery(45, true), true);
            s.update(&cx(&gfx, &st, &lens), &what, s.rect, u32::MAX, None).unwrap();
            assert!(s.page.flash.is_some());
            (st.drip.slow, st.battery, st.look.animations) = (slow, battery(45, plugged), animations);
            s.update(&cx(&gfx, &st, &lens), &what, s.rect, u32::MAX, None).unwrap();
            assert!(s.page.flash.is_none(), "slow: {slow}, plugged in: {plugged}, animations: {animations}");
        }
    }

    #[test]
    fn a_button_goes_along_with_the_frame_and_can_be_clicked_there() {
        let (_queue, gfx) = views::paper();
        let (lens, screen) = (Lens::new(&gfx).unwrap(), (1920.0, 1080.0));
        let style = GlassStyle::new(&gfx, Backdrop::Solid, 1.0, (1.0, 1.0), (0.0, 1.0)).unwrap();
        // So many rows that they are painted in strips, among them a folder and a long line
        let row = |i| match i {
            12 => (r"C:\Users".to_string(), IconRef::Glyph(g::FOLDER)),
            13 => ("cmd /k a long line ".repeat(9), IconRef::Glyph(g::WINDOW)),
            _ => (format!("tool{i}"), IconRef::Glyph(g::WINDOW)),
        };
        for rtl in [false, true] {
            let mut st = crate::ui::tests::state();
            st.rtl = rtl;
            st.run.rows = (0..60).map(row).map(|(text, icon)| Offer { text, icon, origin: Origin::Before }).collect();
            let (w, h) = views::size(&st, &gfx.shared, cx(&gfx, &st, &lens).ctx, &What::Run);
            let r = rect(720.0, 600.0, w, h);
            let mut s = Surface::new(&cx(&gfx, &st, &lens), &style, screen, &What::Run, r, (0.5, 1.0)).unwrap();
            assert!(s.page.body.as_ref().unwrap().rider.is_none(), "nothing is chosen");
            let mut first = None;
            for i in [0, 1, 12, 13, 14, 35, 59, 0] {
                st.run.chosen = Some(i);
                s.update(&cx(&gfx, &st, &lens), &What::Run, r, u32::MAX, None).unwrap();
                s.page.reveal(&cx(&gfx, &st, &lens), &What::Run).unwrap();
                let b = s.page.body.as_ref().unwrap();
                let (ring, rider) = (b.ring.as_ref().unwrap().at().unwrap(), b.rider.as_ref().unwrap());
                let spot = b.out.spots.iter().find(|x| matches!(x.act, Act::Line(n, true) if n == i)).map(|x| px(x.r, 1.0));
                assert_eq!((rider.at(), spot.is_some()), (spot, i != 12), "row {i}");
                assert!(spot.is_none_or(|r| ring.contains(r.x, r.y) && ring.contains(r.right(), r.bottom())), "row {i}: {spot:?} in {ring:?}");
                assert!(*first.get_or_insert_with(|| rider.visual.clone()) == rider.visual, "it is the same one all the way");
                assert!(b.rows.Clip().is_ok(), "nothing shines through it");
            }
            // What is only likely has no frame, but a light that goes on below the button
            for likely in [Some(1), None] {
                (st.run.chosen, st.run.likely) = (None, likely);
                s.update(&cx(&gfx, &st, &lens), &What::Run, r, u32::MAX, None).unwrap();
                let b = s.page.body.as_ref().unwrap();
                assert_eq!((b.ring.is_none(), b.rider.is_some(), b.rows.Clip().is_err()), (true, likely.is_some(), true));
            }
        }
    }

    /// notifications of three senders, so many of each, and what brings out the older ones of the first two
    fn told(many: [u32; 3]) -> (State, [String; 2]) {
        let mut st = crate::ui::tests::state();
        (st.tab, st.notes) = (Tab::Notes, views::home::tests::notes(many.iter().sum()));
        let from = ["Mail", "Clock", "Map"].iter().zip(many).flat_map(|(app, n)| std::iter::repeat_n(*app, n as usize));
        st.notes.iter_mut().zip(from).for_each(|(n, app)| n.app = app.into());
        let rows = st.note_rows();
        (st, [0, 1].map(|i| rows[i].group.clone().unwrap()))
    }
    fn at_home(st: &State, gfx: &Gfx) -> Rect {
        let (w, h) = views::size(st, &gfx.shared, Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 }, &What::Home);
        rect(700.0, 1000.0 - h, w, h)
    }
    /// what is moving while a stack of notifications opens or closes
    fn on_the_way(s: &Surface) -> (bool, bool) {
        let b = s.page.body.as_ref().unwrap();
        assert_eq!(b.rows.IsVisible().unwrap(), b.fan.is_none(), "either the list or its rows");
        assert!(b.card.as_ref().is_none_or(|c| c.1.IsVisible().unwrap() == b.fan.is_none()));
        (b.fan.is_some(), s.page.hung.is_some())
    }
    /// how the list and everything around it are in the end
    fn whole(s: &Surface) -> impl PartialEq + std::fmt::Debug {
        let (b, page) = (s.page.body.as_ref().unwrap(), &s.page);
        let place = |v: &SpriteVisual| (v.Offset().unwrap().Y, v.Size().unwrap().Y);
        let list = (b.scroll, b.clip.Offset().unwrap().Y, b.clip.Size().unwrap().Y, b.strips.len(), b.card.as_ref().map(|c| place(&c.1)));
        (list, page.foot.is_some(), page.chrome.visual.Clip().is_ok(), page.out.fold, s.rect)
    }
    #[test]
    fn older_notifications_come_out_from_behind_the_newest() {
        let (_queue, gfx) = views::paper();
        let (lens, style, screen) = (Lens::new(&gfx).unwrap(), GlassStyle::new(&gfx, Backdrop::Solid, 1.0, (1.0, 1.0), (0.0, 1.0)).unwrap(), (1920.0, 1080.0));
        let look = |st: &State| Surface::new(&cx(&gfx, st, &lens), &style, screen, &What::Home, at_home(st, &gfx), (0.5, 1.0)).unwrap();
        // So few that the panel grows with them, and so many that it cannot
        for (many, grows) in [([4, 3, 1], true), ([12, 8, 9], false)] {
            let (mut st, [mail, clock]) = told(many);
            let mut s = look(&st);
            assert_eq!((on_the_way(&s), s.tick(Instant::now())), ((false, false), None));
            for open in [Some(&mail), Some(&clock), None, Some(&clock)] {
                st.unfolded = open.cloned();
                s.update(&cx(&gfx, &st, &lens), &What::Home, at_home(&st, &gfx), u32::MAX, None).unwrap();
                let (moves, hangs) = on_the_way(&s);
                assert!(moves && (hangs || !grows), "{many:?} {open:?}");
                // It is over soon, and nothing has to be looked after any more
                let (now, mut at) = (Instant::now(), Some(Instant::now()));
                while let Some(t) = at {
                    assert!(t < now + Duration::from_secs(1));
                    at = s.tick(t + Duration::from_millis(1));
                }
                assert_eq!(on_the_way(&s), (false, false));
                let mut fresh = look(&st);
                let b = s.page.body.as_ref().unwrap();
                fresh.page.body.as_mut().unwrap().resume(&cx(&gfx, &st, &lens), &What::Home, b.scroll).unwrap();
                assert_eq!(whole(&s), whole(&fresh), "{many:?} {open:?}");
            }
            // More than that has changed, or nothing is to move: it is there at once
            st.notes.remove(0);
            st.unfolded = None;
            s.update(&cx(&gfx, &st, &lens), &What::Home, at_home(&st, &gfx), u32::MAX, None).unwrap();
            assert_eq!(on_the_way(&s), (false, false));
            st.unfolded = Some(clock);
            let still = Cx { motion: Motion { reduced: true, ..Default::default() }, ..cx(&gfx, &st, &lens) };
            s.update(&still, &What::Home, at_home(&st, &gfx), u32::MAX, None).unwrap();
            assert_eq!(on_the_way(&s), (false, false));
        }
    }

    #[test]
    fn the_light_and_the_keyboard_stay_on_a_button_whose_row_moves() {
        let (_queue, gfx) = views::paper();
        let (lens, style, screen) = (Lens::new(&gfx).unwrap(), GlassStyle::new(&gfx, Backdrop::Solid, 1.0, (1.0, 1.0), (0.0, 1.0)).unwrap(), (1920.0, 1080.0));
        let (mut st, [mail, clock]) = told([4, 3, 1]);
        let mut s = Surface::new(&cx(&gfx, &st, &lens), &style, screen, &What::Home, at_home(&st, &gfx), (0.5, 1.0)).unwrap();
        let lit = |s: &Surface, p: Place| s.page.spot(p).map(|x| px(x.lit, 1.0));
        let light = |s: &Surface| s.page.body.as_ref().unwrap().hover.at();
        assert_eq!(s.page.unfolds("nobody"), None);
        // The stack above it opens, and then its own instead of that
        for open in [&mail, &clock] {
            let was = s.page.unfolds(&clock).unwrap();
            s.page.hover(&cx(&gfx, &st, &lens), Some(was)).unwrap();
            st.unfolded = Some(open.clone());
            s.update(&cx(&gfx, &st, &lens), &What::Home, at_home(&st, &gfx), u32::MAX, None).unwrap();
            let now = s.page.unfolds(&clock).unwrap();
            assert!(now != was && light(&s).is_some() && light(&s) == lit(&s, now), "{was:?} {now:?}");
            s.page.focus(&cx(&gfx, &st, &lens), &What::Home, Some(now)).unwrap();
            assert!(s.page.focused(1.0, now) && on_the_way(&s).0, "it does not stop for that");

            // Any other row is lit when it is there, unless the pointer has gone on by then
            let other = Place::Body(0);
            s.page.hover(&cx(&gfx, &st, &lens), Some(other)).unwrap();
            assert_eq!(light(&s), None);
            if open == &clock {
                s.page.hover(&cx(&gfx, &st, &lens), None).unwrap();
            }
            s.tick(Instant::now() + Duration::from_secs(2));
            assert_eq!((on_the_way(&s), light(&s)), ((false, false), lit(&s, other).filter(|_| open == &mail)));
        }
    }

    #[test]
    fn a_network_is_found_again_when_its_row_moves() {
        let (_queue, gfx) = views::paper();
        let (mut st, lens, glass) = (crate::ui::tests::state(), Lens::new(&gfx).unwrap(), Glass::new(&gfx, (1920.0, 1080.0)).unwrap());
        let (w, mut page) = (What::Quick(Quick::Wifi), None);
        let mut find = |st: &State, name: &str, was| {
            let cx = cx(&gfx, st, &lens);
            let (wide, high) = views::size(st, &gfx.shared, cx.ctx, &w);
            let page = page.get_or_insert_with(|| Page::new(&cx, &glass).unwrap());
            page.paint(&cx, &glass, &w, rect(0.0, 0.0, wide, high), false).unwrap();
            page.named(name, Place::Body(was))
        };
        let net = |ssid: &str, connected| smooth_platform::net::Wifi { ssid: ssid.into(), connected, ..Default::default() };
        (st.net.wifi, st.net.networks) = (Some(true), vec![net("Home", true), net("Office", false)]);
        assert_eq!(find(&st, "Office", 1), Some(Place::Body(1)));
        st.net.networks = vec![net("Office", true), net("Home", false)];
        assert_eq!(find(&st, "Office", 1), Some(Place::Body(0)), "the one in use comes first");
        st.net.networks.remove(0);
        assert_eq!(find(&st, "Office", 0), None);
    }

    #[test]
    fn the_keyboard_tells_notifications_with_the_same_title_apart() {
        let (_queue, gfx) = views::paper();
        let (mut st, lens, glass) = (crate::ui::tests::state(), Lens::new(&gfx).unwrap(), Glass::new(&gfx, (1920.0, 1080.0)).unwrap());
        (st.github, st.github_account) = (vec![(st.today(), 1, 3)], Some("ada".into()));
        let one = |id: u32| format!(r#"{{"id": "{id}", "updated_at": "2027-01-0{id}T09:00:00Z", "repository": {{"full_name": "ada/engine"}}, "subject": {{"title": "Tests have failed"}}}}"#);
        let (w, mut page) = (What::Widget(Island::Github), None);
        // Pressed once more, the last of the buttons does the opposite and is called something else
        let mut find = |st: &State, key: &str| {
            let cx = cx(&gfx, st, &lens);
            let (wide, high) = views::size(st, &gfx.shared, cx.ctx, &w);
            let page = page.get_or_insert_with(|| Page::new(&cx, &glass).unwrap());
            page.paint(&cx, &glass, &w, rect(0.0, 0.0, wide, high), false).unwrap();
            let all = page.order().into_iter().filter_map(|p| Some((p, page.spot(p)?))).filter(|s| matches!(s.1.act, Act::News(_, Deed::Keep)));
            let all: Vec<_> = all.map(|(p, s)| (p, s.key(), s.label.clone())).collect();
            let at = page.named(key, Place::Body(0)).and_then(|p| all.iter().position(|s| s.0 == p));
            (at, all)
        };
        st.github_news = News::read(&format!("[{}, {}]", one(1), one(2)));
        let (_, all) = find(&st, "");
        assert!(all.len() == 2 && all[0].1 != all[1].1 && all[0].2 == all[1].2);
        let key = all[1].1.clone();
        st.github_kept.turn("ada", &st.github_news.as_ref().unwrap()[0].clone());
        let (at, all) = find(&st, &key);
        assert!(at == Some(1) && all[0].2 != all[1].2, "{at:?}");
        st.github_news = News::read(&format!("[{}, {}, {}]", one(1), one(2), one(3)));
        assert_eq!(find(&st, &key).0, Some(2), "a newer one is above it");
        st.github_gone.insert("1".into(), "2027-01-01T09:00:00Z".into());
        assert_eq!(find(&st, &key).0, None);
    }

    #[test]
    fn a_day_is_outlined_and_anything_else_is_lit() {
        let (_queue, gfx) = views::paper();
        let (lens, style, screen) = (Lens::new(&gfx).unwrap(), GlassStyle::new(&gfx, Backdrop::Solid, 1.0, (1.0, 1.0), (0.0, 1.0)).unwrap(), (1920.0, 1080.0));
        let (mut st, panel) = (crate::ui::tests::state(), What::Widget(Island::Github));
        (st.github, st.github_account) = (vec![(st.today(), 2, 3)], Some("ada".into()));
        let (w, h) = views::size(&st, &gfx.shared, cx(&gfx, &st, &lens).ctx, &panel);
        let mut s = Surface::new(&cx(&gfx, &st, &lens), &style, screen, &panel, rect(700.0, 1000.0 - h, w, h), (0.5, 1.0)).unwrap();
        let all = s.page.order();
        let is_day = |s: &Surface, p: Place| matches!(s.page.spot(p).unwrap().act, Act::Contributions(_));
        assert_eq!(all.iter().map(|p| is_day(&s, *p)).collect::<Vec<_>>(), [false, true]);
        for p in [all[0], all[1], all[0]] {
            s.page.hover(&cx(&gfx, &st, &lens), Some(p)).unwrap();
            let f = s.page.hover.as_ref().unwrap();
            assert_eq!((f.line() > 0.0, f.at()), (is_day(&s, p), s.page.spot(p).map(|s| px(s.lit, 1.0))));
        }
    }

    #[test]
    fn what_got_stuck_on_its_way_is_put_in_place() {
        use crate::ui::tests::{screen, state, Easel};
        use windows::Win32::UI::WindowsAndMessaging::*;
        let easel = Easel::new();
        let (st, lens, k) = (state(), Lens::new(&easel.gfx).unwrap(), 1.5);
        let cx = Cx { gfx: &easel.gfx, st: &st, motion: Motion::default(), ctx: screen(1080.0), scale: k, lens: &lens };
        let style = GlassStyle::new(&easel.gfx, smooth_compose::Backdrop::Solid, k, (1.0, 1.0), (0.0, 1.0)).unwrap();
        let s = Surface::new(&cx, &style, (2880.0, 1620.0), &What::Island(smooth_core::config::Island::Apps), rect(100.0, 1000.0, 60.0, 48.0), (0.5, 0.5)).unwrap();
        let island = play::Carrier::new(&easel.gfx, &s.glass).unwrap();
        let mark = &s.page.sprites[views::bar::START];
        let pic = mark.pic.as_ref().unwrap();
        let (all, at): ([Visual; 3], _) = ([island.visual.cast().unwrap(), pic.inner.visual.clone(), pic.holder.visual.clone()], px(mark.sprite.r, k));
        // The numbers of what runs in the compositor only come back while messages are handled.
        let become_so = |want: [(f32, f32, f32, f32); 3]| {
            let now = || all.each_ref().map(|v| (v.Scale().unwrap(), v.Offset().unwrap())).map(|(s, o)| (s.X, s.Y, o.X, o.Y));
            let until = Instant::now() + Duration::from_secs(10);
            while now() != want && Instant::now() < until {
                let mut m = MSG::default();
                while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&m) };
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(now(), want);
        };
        // The lens sees to the size of the holder.
        for (v, small) in all.iter().zip([0.5, 0.25, 1.0]) {
            // One of its own, so that the other does not know about it
            let stray = Pose::of(v).unwrap();
            stray.glide(7.0, 9.0, None).unwrap();
            if small < 1.0 {
                stray.scale(None, small, None, Duration::ZERO).unwrap();
            }
        }
        become_so([(0.5, 0.5, 7.0, 9.0), (0.25, 0.25, 7.0, 9.0), (1.0, 1.0, 7.0, 9.0)]);
        s.page.settle(k).unwrap();
        island.settle().unwrap();
        become_so([(1.0, 1.0, 0.0, 0.0), (1.0, 1.0, 0.0, 0.0), (1.0, 1.0, at.x, at.y)]);
    }
    #[test]
    fn tray_hover_slides_in_both_directions_at_110_dpi() {
        let [a, b, c] = [5.0, 37.0, 69.0].map(|x| px(rect(x, 0.0, 32.0, 32.0), 110.0 / 96.0));
        for (from, to) in [(a, b), (b, a), (b, c), (c, b)] {
            assert!(hover_neighbors(from, to));
        }
        assert!(!hover_neighbors(a, c));
        assert!(!hover_neighbors(a, b.offset(0.0, 2.0)));
        assert!(!hover_neighbors(a, rect(b.x, b.y, a.w + 2.0, b.h)));
    }
    #[test]
    fn the_mark_of_start_turns_around_its_middle_after_a_picture_too() {
        let easel = crate::ui::tests::Easel::new();
        let (st, lens) = (crate::ui::tests::state(), Lens::new(&easel.gfx).unwrap());
        let motion = Motion { style: Default::default(), speed: Default::default(), reduced: true };
        let cx = Cx { gfx: &easel.gfx, st: &st, motion, ctx: crate::ui::tests::screen(1080.0), scale: 1.0, lens: &lens };
        let glass = Glass::new(&easel.gfx, (1920.0, 1080.0)).unwrap();
        let mut page = Page::new(&cx, &glass).unwrap();
        let mut middle = |draw| {
            page.out.sprites = vec![Sprite { key: "start:".into(), r: rect(10.0, 10.0, 24.0, 24.0), draw, badge: None, magnify: true }];
            page.sprites(&cx).unwrap();
            let c = page.sprites["start:"].pic.as_ref().unwrap().layer.visual.CenterPoint().unwrap();
            (c.X, c.Y)
        };
        // A picture stands on the edge of the screen.
        let picture = || Drawn::Letter("a".into());
        assert_eq!(middle(picture()), (12.0, 24.0));
        assert_eq!(middle(Drawn::Mark), (12.0, 12.0));
        assert_eq!(middle(picture()), (12.0, 24.0));
    }
    #[test]
    fn strips_meet_without_sharing_a_pixel() {
        for screen in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
            for size in [0.88, 1.0, 1.14, 1.3] {
                let k: f32 = screen * size;
                for i in 0..20 {
                    let (y, h) = strip(i, 1e5, k);
                    let next = strip(i + 1, 1e5, k).0;
                    assert_eq!((y * k).round() + (h * k).ceil(), (next * k).round(), "strip {i} at {k}");
                    assert!(((y * k) - (y * k).round()).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn ring_skips_glide_when_live_thumbnails_are_present() {
        let s = Some(Spring::new(18.0, 0.9));
        assert_eq!(ring_spring(s, false), s);
        assert_eq!(ring_spring(s, true), None);
        assert_eq!(ring_spring(None, false), None);
        assert_eq!(ring_spring(None, true), None);
    }
}
