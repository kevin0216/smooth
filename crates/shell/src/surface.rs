//! A piece of glass together with what is in it. Painting happens only here; everything that
//! moves is handed to the compositor.
use crate::state::{Field, State, What};
use crate::ui::{draw_badge, draw_sprite, Ctx, Drawn, Out, Spot, Sprite, Ui};
use crate::views::{self, stays};
use smooth_compose::glass::{fade, remove, ui_color, zoom};
use smooth_compose::parts::{soft_edges, Caret, Flash, Frame, Lens, Marquee, Wave};
use smooth_compose::play;
use smooth_compose::{Gfx, Glass, GlassStyle, Layer, Pose, Shape};
use smooth_core::color::Color;
use smooth_core::config::Edge;
use smooth_core::qr::Code;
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
/// How much an icon grows right under the pointer.
const GROWTH: f32 = 1.4;

pub fn px(r: Rect, k: f32) -> Rect {
    let (x, y) = ((r.x * k).round(), (r.y * k).round());
    rect(x, y, (r.right() * k).round() - x, (r.bottom() * k).round() - y)
}

/// One of the clickable places of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Chrome(usize),
    Body(usize),
}

/// The scrolled part. It is painted in strips, and only the ones near the view exist.
struct Body {
    clip: ContainerVisual,
    scroller: ContainerVisual,
    /// How far the scroller has got.
    way: Pose,
    strips: BTreeMap<i32, Layer>,
    hover: Frame,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    thumb: SpriteVisual,
    /// Where the thumb is.
    spot: Pose,
    area: Rect,
    total: f32,
    scroll: f32,
    out: Out,
}

impl Body {
    fn new(cx: &Cx, host: &ContainerVisual, area: Rect, total: f32) -> Result<Body> {
        let c = &cx.gfx.compositor;
        let k = cx.scale;
        let a = px(area, k);
        let clip = c.CreateContainerVisual()?;
        clip.SetOffset(Vector3 { X: a.x, Y: a.y, Z: 0.0 })?;
        clip.SetSize(Vector2 { X: a.w, Y: a.h })?;
        clip.SetClip(&c.CreateInsetClip()?)?;
        let scroller = c.CreateContainerVisual()?;
        clip.Children()?.InsertAtTop(&scroller)?;
        let hover = Frame::new(cx.gfx, (a.w, total * k), 0.0, cx.st.pal.glow)?;
        scroller.Children()?.InsertAtTop(&hover.visual)?;
        let thumb = c.CreateSpriteVisual()?;
        thumb.SetBrush(&c.CreateColorBrushWithColor(smooth_compose::glass::ui_color(cx.st.pal.faint))?)?;
        thumb.SetOpacity(0.0)?;
        clip.Children()?.InsertAtTop(&thumb)?;
        host.Children()?.InsertAtTop(&clip)?;
        let (way, spot) = (Pose::of(&scroller)?, Pose::of(&thumb)?);
        Ok(Body { clip, scroller, way, strips: BTreeMap::new(), hover, ring: None, focus: None, caret: None, thumb, spot, area, total, scroll: 0.0, out: Out::default() })
    }
    fn paint(&mut self, cx: &Cx, w: &What, again: bool) -> Result<()> {
        let k = cx.scale;
        let tile = tile(k);
        let last = ((self.total / tile).ceil() as i32 - 1).max(0);
        let from = (((self.scroll - tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let to = (((self.scroll + self.area.h + tile * 0.5) / tile).floor() as i32).clamp(0, last);
        let kids = self.scroller.Children()?;
        self.strips.retain(|i, l| {
            let keep = (from - !again as i32..=to + !again as i32).contains(i);
            if !keep {
                let _ = kids.Remove(&l.visual);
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
                    views::body(&mut ui, w);
                    *out = ui.out;
                })
            })?;
            if fresh {
                let top = (y * k).round();
                l.visual.SetOffset(Vector3 { X: 0.0, Y: top, Z: 0.0 })?;
                if self.limit() > 0.0 {
                    soft_edges(cx.gfx, l, &self.way.visual, top, self.area.h * k, self.total * k, 26.0 * k)?;
                }
                kids.InsertAtBottom(&l.visual)?;
            }
        }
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
    /// Put the mark on the right edge where the scrolling has got to.
    fn mark(&self, k: f32, spring: Option<Spring>) -> Result<()> {
        let h = (self.area.h * self.area.h / self.total.max(1.0)).max(24.0);
        let y = (self.area.h - h) * self.scroll / self.limit().max(1.0);
        self.thumb.SetSize(Vector2 { X: (3.0 * k).round(), Y: h * k })?;
        self.spot.glide(((self.area.w - 4.0) * k).round(), y * k, spring)
    }
    fn go(&mut self, cx: &Cx, w: &What, to: f32, spring: Option<Spring>) -> Result<()> {
        let to = to.clamp(0.0, self.limit());
        if to == self.scroll {
            return Ok(());
        }
        self.scroll = to;
        self.paint(cx, w, false)?;
        self.way.glide(0.0, -(to * cx.scale).round(), spring)?;
        // Show for a moment where we are.
        self.mark(cx.scale, spring)?;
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
    /// The badge on the picture.
    badge: Option<Layer>,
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
    hover: Option<Frame>,
    ring: Option<Frame>,
    focus: Option<Frame>,
    caret: Option<Caret>,
    wave: Option<(Rect, Color, Wave)>,
    flash: Option<(crate::ui::Flash, Flash)>,
    marquee: Option<(Rect, String, Marquee)>,
    /// the one that is to be seen
    code: Option<Rc<Code>>,
    sprites: HashMap<String, Live>,
    /// On their way out: from where to take them, and when.
    gone: Vec<(ContainerVisual, Visual, Instant)>,
    turned: bool,
    /// Follows the pointer, so it is not told where to be.
    pub held: Option<String>,
    pub out: Out,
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
            hover: None,
            ring: None,
            focus: None,
            caret: None,
            wave: None,
            flash: None,
            marquee: None,
            code: None,
            sprites: HashMap::new(),
            gone: vec![],
            turned: false,
            held: None,
            out: Out::default(),
        };
        glass.content.Children()?.InsertAtTop(&page.root)?;
        glass.above.Children()?.InsertAtTop(&page.above)?;
        Ok(page)
    }

    /// Tie it to the glass
    fn pin(&self, glass: &Glass, w: &What, size: Rect) -> Result<()> {
        [&self.root, &self.above].into_iter().try_for_each(|v| if stays(w) { glass.pin_down(v, size.w, size.h) } else { glass.pin(v, size.w, size.h) })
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
        if (p.w, p.h) != (was.w, was.h) {
            self.size = p;
            self.pin(glass, w, p)?;
            // These are as large as the page.
            for f in [self.hover.take(), self.ring.take(), self.focus.take()].into_iter().flatten() {
                self.drop_part(&f.visual);
            }
            if let Some(f) = self.foot.take() {
                self.drop_part(&f);
            }
        }
        let mut out = Out::default();
        self.chrome.paint(at.w, at.h, k, |p| {
            let mut ui = Ui::new(p, cx.st, cx.ctx);
            views::draw(&mut ui, w);
            out = ui.out;
        })?;
        self.out = out;
        self.fold(cx, folded)?;
        // The glass has yet to become as high as this, and takes everything along
        let folds = folded && self.foot.is_some() && p.h != was.h && !cx.motion.reduced;
        if let Some(f) = self.foot.as_ref().filter(|_| folds) {
            glass.hang(&self.root, p.w)?;
            glass.stand(f, p.h)?;
        }
        // What an island has told leaves from where it was
        let by = match w {
            What::Island(_) => (glass.anchor().0 * (was.w - p.w), glass.anchor().1 * (was.h - p.h)),
            _ => (0.0, 0.0),
        };
        self.lighten(cx, w, at)?;
        self.parts(cx)?;
        self.sprites(cx)?;
        match self.out.body {
            Some((area, total)) => {
                if swap || self.body.as_ref().is_none_or(|b| b.area != area || b.total != total) {
                    let old = self.body.take();
                    let mut b = Body::new(cx, &self.root, area, total)?;
                    if folds {
                        b.squeeze(glass, k, p.h, old.is_none())?;
                    }
                    if swap {
                        b.scroll = 0.0;
                        fade(&b.clip, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        if let Some(old) = old {
                            self.retire(cx, old, by)?;
                        }
                    } else if let Some(old) = old {
                        self.drop_part(&old.clip);
                        b.scroll = old.scroll.clamp(0.0, b.limit());
                    }
                    if self.out.upwards {
                        b.scroll = b.limit();
                    }
                    b.way.glide(0.0, -(b.scroll * k).round(), None)?;
                    // It must be in its place before it is seen for the first time.
                    b.mark(k, None)?;
                    self.body = Some(b);
                }
                let b = self.body.as_mut().unwrap();
                b.paint(cx, w, true)?;
                // Another list begins with what is open in it
                if let Some(r) = b.out.open.filter(|_| swap) {
                    b.resume(cx, w, r.y - EDGE)?;
                }
            }
            None => {
                if let Some(b) = self.body.take() {
                    if swap {
                        self.retire(cx, b, by)?;
                    } else if let Some(s) = cx.motion.panel().filter(|_| folds) {
                        b.squeeze(glass, k, was.h, true)?;
                        self.gone.push((self.root.clone(), b.clip.cast()?, Instant::now() + Duration::from_secs_f32(s.settle(0.01))));
                    } else {
                        self.drop_part(&b.clip);
                    }
                }
            }
        }
        self.weave(cx)?;
        if swap {
            // Places have new numbers: no frame may stay on the place it had.
            self.hover(cx, None)?;
            self.focus(cx, w, None)?;
        }
        Ok(())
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

    fn parts(&mut self, cx: &Cx) -> Result<()> {
        let (k, pal, kids) = (cx.scale, &cx.st.pal, self.root.Children()?);
        let area = (self.size.w, self.size.h);
        match self.out.ring {
            Some((r, q)) => {
                if self.ring.is_none() {
                    let f = Frame::new(cx.gfx, area, (2.0 * k).round(), pal.accent)?;
                    kids.InsertAtTop(&f.visual)?;
                    self.ring = Some(f);
                }
                self.ring.as_ref().unwrap().go(px(r, k), q * k, cx.motion.follow(), Duration::ZERO)?;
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
                            self.drop_part(&w.2.visual);
                        }
                        let w = Wave::new(cx.gfx, r, c)?;
                        kids.InsertAtTop(&w.visual)?;
                        self.wave = Some((r, c, w));
                    }
                }
            }
            None => {
                if let Some(w) = self.wave.take() {
                    self.drop_part(&w.2.visual);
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
                        self.drop_part(&m.2.visual);
                    }
                    let m = Marquee::new(cx.gfx, r, k, &t, s)?;
                    kids.InsertAtTop(&m.visual)?;
                    self.marquee = Some((r, t, m));
                }
            }
            None => {
                if let Some(m) = self.marquee.take() {
                    self.drop_part(&m.2.visual);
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
                        let f = Frame::new(cx.gfx, (self.size.w * 4.0, self.size.h * 2.0), 0.0, *col)?;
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
                    let changed = live.sprite.draw != s.draw || live.sprite.r.w != s.r.w;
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
                            draw_sprite(p, &cx.st.pal, s, a)
                        })?;
                        l.stretch()?;
                        l.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                        holder.visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
                    }
                    // A part of the picture, so it grows and hops along, but larger than what the picture is painted on.
                    let place = s.badge.as_ref().zip(s.badge_at());
                    if let Some(b) = live.badge.take_if(|_| place.is_none()) {
                        l.visual.Children()?.Remove(&b.visual)?;
                    }
                    if let Some((b, at)) = place {
                        let new = live.badge.is_none();
                        if new {
                            let v = cx.gfx.layer()?;
                            l.visual.Children()?.InsertAtTop(&v.visual)?;
                            live.badge = Some(v);
                        }
                        let v = live.badge.as_ref().unwrap();
                        if new || live.sprite.badge != s.badge || live.sprite.r.w != s.r.w || v.stale() {
                            v.paint(at.w, at.h, k * if s.magnify { 2.0 } else { 1.0 }, |p| {
                                let a = p.area();
                                draw_badge(p, b, a)
                            })?;
                            v.stretch()?;
                            v.visual.SetSize(Vector2 { X: at.w * k, Y: at.h * k })?;
                            v.visual.SetOffset(Vector3 { X: ((at.x - s.r.x) * k).round(), Y: ((at.y - s.r.y) * k).round(), Z: 0.0 })?;
                        }
                    }
                    if fresh {
                        // It stands on the edge of the screen; the mark turns around its middle.
                        let ground = if s.draw == Drawn::Mark { r.h / 2.0 } else { self.ground(cx, r.h) };
                        l.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: ground, Z: 0.0 })?;
                    }
                    if fresh && s.magnify {
                        holder.visual.SetCenterPoint(Vector3 { X: r.w / 2.0, Y: self.ground(cx, r.h), Z: 0.0 })?;
                        if cx.st.cfg.bar.magnify && !cx.motion.reduced {
                            cx.lens.attach(&holder.visual, 92.0 * k, GROWTH)?;
                        }
                    }
                    if self.held.as_deref() != Some(&s.key) {
                        holder.glide(r.x, r.y, cx.motion.follow().filter(|_| !fresh))?;
                    }
                    if fresh && !first {
                        fade(&holder.visual, Some(0.0), 1.0, cx.motion.content_in(), Duration::ZERO)?;
                        inner.scale(Some(0.35), 1.0, cx.motion.bounce(), Duration::ZERO)?;
                    }
                }
            }
            live.sprite = s.clone();
            self.sprites.insert(s.key.clone(), live);
        }
        let out = cx.motion.popover();
        for (_, l) in old {
            let v: Visual = match (&l.pic, &l.dot) {
                (Some(p), _) => {
                    p.inner.zoom(None, 0.4, out)?;
                    p.holder.visual.clone()
                }
                (_, Some(d)) => d.visual.cast()?,
                _ => continue,
            };
            fade(&v, None, 0.0, out, Duration::ZERO)?;
            self.gone.push((self.above.clone(), v, Instant::now() + out));
        }
        self.out.sprites = list;
        Ok(())
    }
    /// Put a held sprite under the pointer.
    pub fn carry(&self, key: &str, x: f32, k: f32) -> Result<()> {
        if let Some((p, s)) = self.sprites.get(key).and_then(|l| Some((l.pic.as_ref()?, &l.sprite))) {
            p.holder.glide(((x - s.r.w / 2.0) * k).round(), (s.r.y * k).round(), None)?;
        }
        Ok(())
    }

    /// The side of a picture that is towards the edge of the screen.
    fn ground(&self, cx: &Cx, h: f32) -> f32 {
        if cx.st.cfg.bar.edge == Edge::Bottom {
            h
        } else {
            0.0
        }
    }
    /// Let a picture feel what happened to it.
    pub fn poke(&self, cx: &Cx, key: &str, p: Poke) -> Result<()> {
        let Some(v) = self.sprites.get(key).and_then(|l| Some(&l.pic.as_ref()?.inner)) else { return Ok(()) };
        let up = if cx.st.cfg.bar.edge == Edge::Bottom { cx.scale } else { -cx.scale };
        match p {
            _ if cx.motion.reduced => Ok(()),
            Poke::Down => v.scale(None, 0.8, cx.motion.feedback(), Duration::ZERO),
            Poke::Up => v.scale(None, 1.0, cx.motion.bounce(), Duration::ZERO),
            Poke::Hop(_) if cx.motion.hop().is_zero() => v.scale(None, 1.0, cx.motion.bounce(), Duration::ZERO),
            // A smaller hop takes less time.
            Poke::Hop(high) => play::hop(v, high * up, cx.motion.hop().mul_f32((high / LEAP).sqrt().min(1.0))),
            Poke::Dip => play::dip(v, 7.0 * up, cx.motion.bounce()),
        }
    }
    /// The pictures come out one after another, starting at the pointer. `x` is where that is on the page.
    pub fn emerge(&self, cx: &Cx, x: f32, after: Duration) -> Result<()> {
        let down = if cx.st.cfg.bar.edge == Edge::Bottom { 30.0 } else { -30.0 } * cx.scale;
        for l in self.sprites.values().filter(|l| l.sprite.magnify) {
            let Some(p) = &l.pic else { continue };
            let far = (l.sprite.r.cx() - x).abs();
            let after = after + cx.motion.wave(far * 2.2);
            let on = cx.motion.emerge((1.0 - far / 400.0).max(0.0));
            p.inner.rise(on.map(|_| down), 0.0, on, after)?;
            p.inner.scale(on.map(|_| 0.3), 1.0, on, after)?;
        }
        Ok(())
    }
    /// The mark lies on its side while Start is open.
    pub fn turn(&mut self, cx: &Cx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.turned, on) == on {
            return Ok(());
        }
        match self.sprites.values().find(|l| l.sprite.draw == Drawn::Mark).and_then(|l| l.pic.as_ref()) {
            Some(p) => p.inner.turn(if on { 90.0 } else { 0.0 }, cx.motion.panel()),
            None => Ok(()),
        }
    }

    /// A place gives way under the finger and lights up from there; `None` when it is let go.
    pub fn press(&mut self, cx: &Cx, p: Place, at: Option<(f32, f32)>) -> Result<()> {
        let k = cx.scale;
        let frame = match p {
            Place::Chrome(_) => self.hover.as_ref(),
            Place::Body(_) => self.body.as_ref().map(|b| &b.hover),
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
        let (host, above, x, y): (_, Visual, _, _) = match (p, &self.body) {
            (Place::Body(_), Some(b)) => (b.scroller.clone(), b.hover.visual.cast()?, x - b.area.x, y - b.area.y + b.scroll),
            _ => (self.root.clone(), self.chrome.visual.cast()?, x, y),
        };
        let v = play::bloom(cx.gfx, px(r, k), q * k, (x * k, y * k), light, time)?;
        host.Children()?.InsertAbove(&v, &above)?;
        self.gone.push((host, v.cast()?, Instant::now() + time));
        Ok(())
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
        if let Some(b) = self.body.as_ref().filter(|b| b.area.contains(x, y)) {
            let (bx, by) = (x - b.area.x, y - b.area.y + b.scroll);
            return b.out.spots.iter().rposition(|s| s.r.contains(bx, by)).map(Place::Body);
        }
        self.out.spots.iter().rposition(|s| s.r.contains(x, y)).map(Place::Chrome)
    }
    pub fn spot(&self, p: Place) -> Option<&Spot> {
        match p {
            Place::Chrome(i) => self.out.spots.get(i),
            Place::Body(i) => self.body.as_ref()?.out.spots.get(i),
        }
    }
    /// Where a spot is on the page, scrolling included.
    pub fn place(&self, p: Place) -> Option<Rect> {
        let r = self.spot(p)?.r;
        Some(match (p, &self.body) {
            (Place::Body(_), Some(b)) => r.offset(b.area.x, b.area.y - b.scroll),
            _ => r,
        })
    }
    /// Whether something in the scrolled part can be seen.
    pub fn in_view(&self, r: Rect) -> bool {
        self.body.as_ref().is_none_or(|b| r.bottom() > b.area.y + 2.0 && r.y < b.area.bottom() - 2.0)
    }
    /// All places in reading order: what is above the scrolled part, the part itself, the rest.
    pub fn order(&self) -> Vec<Place> {
        let chrome = (0..self.out.spots.len()).map(Place::Chrome);
        let Some(b) = &self.body else { return chrome.collect() };
        let (top, bottom): (Vec<_>, Vec<_>) = chrome.partition(|p| matches!(p, Place::Chrome(i) if self.out.spots[*i].r.y < b.area.y));
        top.into_iter().chain((0..b.out.spots.len()).map(Place::Body)).chain(bottom).collect()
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
        let (time, spring) = (cx.motion.content_in().mul_f32(0.6), cx.motion.feedback());
        // Within a list the highlight slides, across the page it does not.
        let near = |f: &Frame, r: Rect| {
            spring.filter(|_| {
                f.at().is_some_and(|a| (a.w - r.w).abs() < 1.0 && (a.cx() - r.cx()).abs().min((a.cy() - r.cy()).abs()) < 1.0 && (a.cx() - r.cx()).hypot(a.cy() - r.cy()) < r.w.max(r.h) * 1.6)
            })
        };
        let mut done = [false; 2];
        match glow {
            Some((Place::Chrome(_), r, q)) => {
                if self.hover.is_none() {
                    let f = Frame::new(cx.gfx, (self.size.w, self.size.h), 0.0, cx.st.pal.glow)?;
                    self.root.Children()?.InsertAbove(&f.visual, &self.chrome.visual)?;
                    self.hover = Some(f);
                }
                let f = self.hover.as_ref().unwrap();
                let r = px(r, k);
                f.go(r, q * k, near(f, r), time)?;
                done[0] = true;
            }
            Some((Place::Body(_), r, q)) => {
                if let Some(b) = &self.body {
                    let r = px(r, k);
                    b.hover.go(r, q * k, near(&b.hover, r), time)?;
                    done[1] = true;
                }
            }
            None => {}
        }
        if let Some(f) = self.hover.as_ref().filter(|_| !done[0]) {
            f.hide(time)?;
        }
        if let Some(b) = self.body.as_ref().filter(|_| !done[1]) {
            b.hover.hide(time)?;
        }
        Ok(())
    }

    /// The frame that shows where the keyboard is.
    pub fn focus(&mut self, cx: &Cx, w: &What, p: Option<Place>) -> Result<()> {
        if let Some(f) = &self.focus {
            f.hide(Duration::ZERO)?;
        }
        if let Some(f) = self.body.as_ref().and_then(|b| b.focus.as_ref()) {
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
            Place::Body(_) => {
                let Some(b) = &mut self.body else { return Ok(()) };
                if b.focus.is_none() {
                    let f = make(b.area.w * k, b.total * k)?;
                    b.scroller.Children()?.InsertAtTop(&f.visual)?;
                    b.focus = Some(f);
                }
                b.focus.as_ref().unwrap().go(px(r, k), q * k, None, Duration::ZERO)?;
                b.show(cx, w, r)
            }
        }
    }

    /// whether that frame is where this place is now
    pub fn focused(&self, k: f32, p: Place) -> bool {
        let frame = match p {
            Place::Chrome(_) => self.focus.as_ref(),
            Place::Body(_) => self.body.as_ref().and_then(|b| b.focus.as_ref()),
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
    /// Returns whether there was anything to scroll. The pointer may be anywhere on the page.
    pub fn scroll(&mut self, cx: &Cx, w: &What, by: f32) -> Result<bool> {
        let spring = cx.motion.follow().map(|s| Spring::new(s.omega, 1.0));
        match self.body.as_mut().filter(|b| b.limit() > 0.0) {
            Some(b) => b.go(cx, w, b.scroll + by, spring).map(|_| true),
            None => Ok(false),
        }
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
        self.gone.iter().map(|g| g.2).min()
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
        if matches!(what, What::Menu(_)) {
            glass.over()?;
        }
        glass.style(style, &cx.st.pal)?;
        glass.set_anchor(anchor.0, anchor.1)?;
        let mut s = Surface { what: what.clone(), key: views::key(cx.st, what), swapped: false, page: Page::new(cx, &glass)?, glass, old: vec![], rect: r, torn: false };
        s.glass.move_to(s.shape(cx, r), None)?;
        s.page.paint(cx, &s.glass, what, r, false)?;
        s.page.slide(what, px(r, cx.scale).x, None)?;
        Ok(s)
    }
    fn shape(&self, cx: &Cx, r: Rect) -> Shape {
        Shape { rect: px(r, cx.scale), radius: views::radius(&self.what, r.h) * cx.scale }
    }
    /// Show `what` at `r`. Paints only when `dirty` touches what is shown.
    pub fn update(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32, spring: Option<Spring>) -> Result<()> {
        let painted = self.repaint(cx, what, r, dirty);
        self.torn = painted.is_err();
        self.rect = r;
        painted.and(self.page.slide(what, px(r, cx.scale).x, spring)).and(self.glass.move_to(self.shape(cx, r), spring))
    }
    fn repaint(&mut self, cx: &Cx, what: &What, r: Rect, dirty: u32) -> Result<()> {
        let key = views::key(cx.st, what);
        let mut change = views::change(&self.key, &key);
        let other = self.what != *what;
        if change == views::Change::InPlace && other && !views::flows(&self.what, what) {
            change = views::Change::Page;
        }
        self.what = what.clone();
        let sized = (px(r, cx.scale).w, px(r, cx.scale).h) != (self.page.size.w, self.page.size.h);
        if let (What::Island(i), views::Change::InPlace, true) = (what, change, sized) {
            let form = |w| views::bar::form(cx.st, &cx.gfx.shared, cx.ctx, *i, w);
            if form(self.rect.w) != form(r.w) {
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
            let (out, into) = (cx.motion.content_out(), cx.motion.content_in());
            if !into.is_zero() {
                let (ax, ay) = self.glass.anchor();
                for v in [&next.root, &next.above] {
                    if *what == What::Switcher {
                        // Its cards, which it knows nothing of, are there as soon as the glass is
                        fade(v, Some(0.0), 1.0, out, Duration::ZERO)?;
                        continue;
                    }
                    fade(v, Some(0.0), 1.0, into, out.mul_f32(0.5))?;
                    // It opens up together with the glass.
                    v.SetCenterPoint(Vector3 { X: next.size.w * ax, Y: next.size.h * ay, Z: 0.0 })?;
                    zoom(v, Some(0.95), 1.0, into * 3)?;
                }
            }
            let was = std::mem::replace(&mut self.page, next);
            was.leave(out)?;
            self.old.push((was, Instant::now() + out));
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
        self.page = next;
        self.torn = false;
        Ok(())
    }
    /// an island without what it is telling
    pub fn usual(&self) -> Rect {
        match (&self.what, self.page.out.body) {
            (What::Island(_), Some((a, _))) => rect(self.rect.x, self.rect.y + if a.y > 0.0 { 0.0 } else { a.h }, self.rect.w, self.rect.h - a.h),
            _ => self.rect,
        }
    }
    /// A point of the overlay as a point of the page, if it is on this glass.
    pub fn local(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.rect.contains(x, y).then_some((x - self.rect.x, y - self.rect.y))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        self.old.retain(|o| now < o.1);
        let a = self.glass.tick(now).ok().flatten();
        let b = self.page.tick(now);
        self.old.iter().map(|o| o.1).chain(a).chain(b).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Quick, Subject, To};
    use smooth_compose::Backdrop;
    use smooth_core::config::Island;
    use smooth_core::hotspot::Obstacle;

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

    fn cx<'a>(gfx: &'a Rc<Gfx>, st: &'a State, lens: &'a Lens) -> Cx<'a> {
        Cx { gfx, st, motion: Motion::default(), ctx: Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 }, scale: 1.0, lens }
    }
    #[test]
    fn an_island_keeps_what_it_always_shows_where_it_is() {
        let (_queue, gfx) = views::paper();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let (lens, style) = (Lens::new(&gfx).unwrap(), GlassStyle::new(&gfx, Backdrop::Solid, 1.0, 1.0).unwrap());
        for (edge, title) in [Edge::Bottom, Edge::Top].into_iter().flat_map(|e| [(e, "Short"), (e, "So long that the island has to become wider for it")]) {
            let (mut st, what) = (State::new(Default::default(), look), What::Island(Island::Status));
            st.cfg.bar.edge = edge;
            let bottom = edge == Edge::Bottom;
            let place = |st: &State| {
                let (w, h) = views::size(st, &gfx.shared, cx(&gfx, st, &lens).ctx, &what);
                rect(800.0 - (w / 2.0).floor(), if bottom { 1000.0 - h } else { 10.0 }, w, h)
            };
            let mut s = Surface::new(&cx(&gfx, &st, &lens), &style, (1920.0, 1080.0), &what, place(&st), (0.5, if bottom { 1.0 } else { 0.0 })).unwrap();
            let spots = |s: &Surface| s.page.out.spots.iter().map(|x| x.r.offset(s.rect.x, s.rect.y)).collect::<Vec<_>>();
            let (quiet, all, rest) = (s.rect, spots(&s), s.usual());
            assert_eq!(rest, quiet);

            st.tell(Island::Status, Subject::Charger, title, "", To::Sender, Duration::from_secs(9));
            s.update(&cx(&gfx, &st, &lens), &what, place(&st), 0, None).unwrap();
            assert_eq!((s.rect.h, s.usual().y, s.usual().h), (quiet.h + views::bar::NOTICE, quiet.y, quiet.h), "{edge:?}");
            assert!(spots(&s).iter().zip(&all).all(|(a, b)| (a.x - b.x).abs() <= 1.0 && (a.y, a.w, a.h) == (b.y, b.w, b.h)), "{title} {edge:?}: {:?} {all:?}", spots(&s));
            let b = s.page.body.as_ref().unwrap();
            assert_eq!(s.page.hit(40.0, b.area.cy()), Some(Place::Body(0)));
            let (clip, page) = (b.clip.clone(), s.rect);

            // It leaves from where it was, although the page is smaller now
            let was = clip.Offset().unwrap();
            st.hush(Island::Status);
            s.update(&cx(&gfx, &st, &lens), &what, place(&st), 0, None).unwrap();
            assert_eq!((s.rect, spots(&s)), (quiet, all));
            let (is, by) = (clip.Offset().unwrap(), (page.w - quiet.w) / 2.0);
            assert_eq!((is.X, is.Y), (was.X - by, was.Y - if bottom { views::bar::NOTICE } else { 0.0 }));
        }
    }

    #[test]
    fn the_bolt_goes_on_flashing_while_the_island_is_painted_again() {
        let (_queue, gfx) = views::paper();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let (lens, style) = (Lens::new(&gfx).unwrap(), GlassStyle::new(&gfx, Backdrop::Solid, 1.0, 1.0).unwrap());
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
}
