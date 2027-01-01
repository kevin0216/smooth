//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::Gfx;
use crate::pose::{spring, Pose};
use crate::springs::{run, swing};
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    /// None at all, if nobody wants one.
    shadow: Option<CompositionNineGridBrush>,
    shadow_reach: f32,
    /// How far it falls, and which way.
    shadow_drop: (f32, f32),
}

impl GlassStyle {
    /// `round`: 1 for a shadow of round corners, 0 for one of square ones. `way`: where it falls, `(0, 1)` is down.
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, (strength, round): (f32, f32), way: (f32, f32)) -> Result<GlassStyle> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale * round).round());
        let make = || -> Result<CompositionNineGridBrush> {
            let inset = reach + corner;
            let n = (inset * 2.0) as u32 + 2;
            let px = shadow_pixels(n, reach, corner, strength);
            let layer = gfx.layer()?;
            layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
            layer.stretch()?;
            let nine = gfx.compositor.CreateNineGridBrush()?;
            nine.SetInsets(inset)?;
            nine.SetSource(layer.brush())?;
            Ok(nine)
        };
        let shadow = if strength > 0.0 { Some(make()?) } else { None };
        let drop = (reach * 0.18).round();
        Ok(GlassStyle { backdrop, shadow, shadow_reach: reach, shadow_drop: (way.0 * drop, way.1 * drop) })
    }
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.62;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

impl Shape {
    /// rolled up into the edge that stays, which an upright bar has at its side
    fn rolled(self, (ax, ay): (f32, f32)) -> Shape {
        let r = self.rect;
        let flat = if ay == 0.5 && ax != 0.5 { rect(r.x + r.w * ax, r.y, 0.0, r.h) } else { rect(r.x, r.y + r.h * ay, r.w, 0.0) };
        Shape { rect: flat, ..self }
    }
}

/// a shape on its way to another one, for what lies on the glass without being part of it
#[derive(Clone, Copy, Debug)]
pub struct Way {
    numbers: [Animated; 5],
    anchor: (f32, f32),
}

impl Way {
    pub fn goal(&self) -> Rect {
        let [px, py, w, h, _] = self.numbers.map(|n| n.target());
        rect(px - w * self.anchor.0, py - h * self.anchor.1, w, h)
    }
    /// Whether it leads to the same shape
    pub fn joins(&self, o: &Way) -> bool {
        self.anchor == o.anchor && (0..5).all(|i| self.numbers[i].target() == o.numbers[i].target())
    }
    /// Left, upper, right and lower edge and the radius, and how fast each of them moves
    pub(crate) fn at(&self, t: Instant) -> [(f32, f32); 5] {
        let [px, py, w, h, r] = self.numbers.map(|n| n.at(t));
        let on = |a: (f32, f32), k: f32, b: (f32, f32)| (a.0 + k * b.0, a.1 + k * b.1);
        let (ax, ay) = self.anchor;
        let low = if w.0 < h.0 { w } else { h };
        let half = (low.0 / 2.0, low.1 / 2.0);
        [on(px, -ax, w), on(py, -ay, h), on(px, 1.0 - ax, w), on(py, 1.0 - ay, h), if r.0 < half.0 { r } else { half }]
    }
    /// How long until none of it is more than `near` from where it belongs
    pub(crate) fn left(&self, now: Instant, near: f32) -> Duration {
        self.numbers.iter().map(|n| n.left(now, near)).max().unwrap_or_default()
    }
    /// The spring it goes sideways on, if it does
    pub(crate) fn sideways(&self, now: Instant) -> Option<Spring> {
        [0, 2].map(|i| self.numbers[i]).iter().find(|n| !n.settled(now)).map(|n| n.spring)
    }
    /// The same before it has set out
    pub(crate) fn before(&self) -> Way {
        Way { numbers: self.numbers.map(|n| Animated::new(n.origin())), ..*self }
    }
    /// Go where `to` goes, setting out `now`, but only after a while where that means to grow from a standstill. Returns
    /// when it sets out sideways
    pub(crate) fn follow(&mut self, to: &Way, now: Instant, late: Duration) -> Instant {
        let start = |i: usize| {
            let (a, b) = (&self.numbers[i], &to.numbers[i]);
            now + if b.target() > a.target() && a.settled(now) { late } else { Duration::ZERO }
        };
        let (wide, high) = (start(2), start(3));
        for (i, t) in [wide, high, wide, high, high].into_iter().enumerate() {
            if self.numbers[i].target() != to.numbers[i].target() {
                self.numbers[i] = to.numbers[i].since(t);
            }
        }
        self.anchor = to.anchor;
        wide
    }
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    pose: Pose,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    /// Hardly a trace of white, and only while the glass is drawn anew.
    veil: SpriteVisual,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    bare: Cell<bool>,
    lifted: Cell<(f32, f32)>,
    fade_until: Cell<Option<Instant>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, Min(g.w, g.h) / 2), Min(g.r, Min(g.w, g.h) / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, tint, veil) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        veil.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 1, R: 255, G: 255, B: 255 })?)?;
        veil.SetOpacity(0.0)?;
        for v in [&backdrop, &tint, &veil] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(h!("Offset"), &expr(h!("Vector2(g.px - g.w * g.ax + 0.5, g.py - g.h * g.ay + 0.5)"))?)?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0))"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            pose: Pose::of(&root)?,
            root,
            props,
            backdrop,
            tint,
            veil,
            shadow,
            rim,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            bare: Cell::new(false),
            lifted: Cell::new((0.0, 0.0)),
            fade_until: Cell::new(None),
            frost: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        match &s.backdrop {
            Backdrop::Live => {
                if let Ok(behind) = c.CreateHostBackdropBrush() {
                    // Raw blur washes colours out; put some life back.
                    let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
                    let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, if p.dark { 1.55 } else { 1.35 });
                    let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
                    brush.SetSourceParameter(h!("behind"), &behind)?;
                    self.backdrop.SetBrush(&brush)?;
                } else {
                    self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                }
            }
            Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
            Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live)?;
        }
        // The wallpaper is drawn as if the sprite were the whole screen.
        let expr = |e: &HSTRING| self.expr(e);
        if let Backdrop::Wallpaper(_) = s.backdrop {
            self.backdrop.StopAnimation(h!("Offset"))?;
            self.backdrop.StopAnimation(h!("Size"))?;
            self.backdrop.SetOffset(Vector3::default())?;
            self.backdrop.SetSize(self.rim.Size()?)?;
        } else {
            self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
            self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
        }
        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.tint.0))?)?;
        tint.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.tint.1))?)?;
        self.tint.SetBrush(&tint)?;

        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(p.rim.0))?)?;
        rim.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(p.rim.1))?)?;
        let line = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
        line.SetStrokeBrush(&rim)?;
        line.SetStrokeThickness(if p.edge.is_some() { 2.0 } else { 1.0 })?;

        let Some(shadow) = &s.shadow else { return self.shadow.SetBrush(None::<&CompositionBrush>) };
        self.shadow.SetBrush(shadow)?;
        let (r, (dx, dy)) = (s.shadow_reach, s.shadow_drop);
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {}, g.py - g.h * g.ay - {}, 0)", r - dx, r - dy)))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.rim.SetSize(s)?;
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    /// The same, but only up and down. Its `Offset.X` is up to the caller
    pub fn pin_down(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        v.StartAnimation(h!("Offset.Y"), &self.expr(&HSTRING::from(format!("g.py - {h} * g.ay")))?)
    }

    /// the same for a page that becomes higher or lower while it is open: it keeps to the upper edge, so nothing on it jumps
    pub fn hang(&self, v: &ContainerVisual, w: f32) -> Result<()> {
        v.StartAnimation(h!("Offset"), &self.expr(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - g.h * g.ay, 0)")))?)
    }
    /// what keeps to the lower edge on such a page, which is `h` high in the end. It is at `y` then
    pub fn stand(&self, v: &impl Interface, h: f32, y: f32) -> Result<()> {
        v.cast::<Visual>()?.StartAnimation(h!("Offset.Y"), &self.expr(&HSTRING::from(format!("g.h - {h} + {y}")))?)
    }
    /// what is between the two gets the room that is left of the glass without `rest`
    pub fn make_room(&self, v: &ContainerVisual, rest: f32) -> Result<()> {
        v.StartAnimation(h!("Size.Y"), &self.expr(&HSTRING::from(format!("Max(g.h - {rest}, 0)")))?)
    }
    /// and something in it that is `h` high becomes as small as that room, until it cannot be seen any more
    pub fn shrink(&self, v: &ContainerVisual, rest: f32, h: f32) -> Result<()> {
        // Half a pixel too much, so that in the end it has exactly its own size
        let size = format!("Clamp((g.h - {rest} + 0.5) / {h}, 0.01, 1)");
        let x = self.expr(&HSTRING::from(&size))?;
        SIDES.iter().try_for_each(|n| v.StartAnimation(n, &x))?;
        v.StartAnimation(h!("Opacity"), &self.expr(&HSTRING::from(format!("Clamp({size} * 2 - 0.6, 0, 1)")))?)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], spring, now)?;
        }
        Ok(())
    }
    /// Put what has arrived where it belongs once more. A spring that runs while the screen is off can get
    /// stuck on its way, and nothing tells.
    pub fn settle(&self) -> Result<()> {
        let now = Instant::now();
        for (a, name) in self.values.borrow_mut().iter_mut().zip(NAMES) {
            if a.settled(now) {
                let to = a.target();
                drive(&self.gfx.compositor, &self.props, name, a, to, None, now)?;
            }
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn way(&self) -> Way {
        Way { numbers: *self.values.borrow(), anchor: self.anchor.get() }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    /// How long until nothing of it is more than a pixel from where it belongs.
    pub fn left(&self, now: Instant) -> Duration {
        self.values.borrow().iter().map(|v| v.left(now, 1.0)).max().unwrap_or_default()
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        self.pose.scale(None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Have all of it drawn again for a moment. Windows keeps the blur it has until something in front of
    /// it changes, even one that was made while other glass was open.
    pub fn freshen(&self) -> Result<()> {
        fade(&self.veil, Some(1.0), 0.0, Duration::from_millis(1500), Duration::ZERO)
    }
    /// Only what is in it can be seen, because it lies on glass that is there for several.
    pub fn bare(&self, on: bool, time: Duration) -> Result<()> {
        if self.bare.replace(on) == on {
            return Ok(());
        }
        let parts: [Visual; 4] = [self.shadow.cast()?, self.backdrop.cast()?, self.tint.cast()?, self.rim.cast()?];
        parts.iter().try_for_each(|v| fade(v, None, if on { 0.0 } else { 1.0 }, time, Duration::ZERO))
    }
    /// It ends where windows begin, so it throws no shadow on them.
    pub fn flat(&self) -> Result<()> {
        self.shadow.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        self.pose.scale(None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by so many pixels; none to lie down again.
    pub fn lift(&self, by: (f32, f32), on: Option<Spring>) -> Result<()> {
        let was = self.lifted.replace(by);
        if was.0 != by.0 {
            self.pose.slide(None, by.0, on, Duration::ZERO)?;
        }
        if was.1 != by.1 {
            self.pose.rise(None, by.1, on, Duration::ZERO)?;
        }
        Ok(())
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        self.pose.zoom(Some(0.93), 1.0, time)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.fade_out(time)?;
        self.pose.zoom(None, 0.96, time)
    }
    /// Appear in place. On its way out it turns around where it is.
    pub fn fade_in(&self, time: Duration) -> Result<()> {
        let from = (!self.leaving()).then_some(0.0);
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, from, 1.0, time, Duration::ZERO)
    }
    pub fn fade_out(&self, time: Duration) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + time));
        fade(&self.root, None, 0.0, time, Duration::ZERO)
    }
    /// Roll out of the edge that stays
    pub fn roll_out(&self, on: Option<Spring>, time: Duration) -> Result<()> {
        let s = self.target();
        self.show()?;
        self.move_to(s.rolled(self.anchor()), None)?;
        self.move_to(s, on)?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)
    }
    /// And up again. The shadow would be the last to be seen, so all of it fades towards the end
    pub fn roll_up(&self, on: Option<Spring>) -> Result<()> {
        if on.is_none() || !self.visible() {
            return self.hide();
        }
        self.move_to(self.target().rolled(self.anchor()), on)?;
        let now = Instant::now();
        let time = self.left(now);
        self.visible.set(false);
        self.fade_until.set(Some(now + time));
        fade(&self.root, None, 0.0, time.mul_f32(0.45), time.mul_f32(0.3))
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

/// What is dropped is gone from the screen too, also when something went wrong halfway
impl Drop for Glass {
    fn drop(&mut self) {
        let _ = remove(&self.root);
    }
}

/// take it out of the picture, wherever in it that is
pub fn remove(v: &impl Interface) -> Result<()> {
    let v: Visual = v.cast()?;
    v.Parent()?.Children()?.Remove(&v)
}
/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
pub fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, on: Option<Spring>, now: Instant) -> Result<()> {
    // What is no number is no place to go to
    if !target.is_finite() {
        return Ok(());
    }
    let from = a.value(now);
    let v = a.go(now, target, on);
    match on {
        Some(s) if !a.settled(now) => swing(&props.cast()?, name, &spring(c, s, (from, v), target)?, s, target, Duration::ZERO),
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(ease, v, from, to, time, delay)
}
/// Stays in sight for most of the time, for what should be seen leaving.
pub fn fade_late(v: &impl Interface, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(|c| c.CreateCubicBezierEasingFunction(Vector2 { X: 0.4, Y: 0.0 }, Vector2 { X: 0.85, Y: 1.0 }), v, None, to, time, delay)
}
fn fade_by(ease: impl Fn(&Compositor) -> Result<CubicBezierEasingFunction>, v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
pub(crate) const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| run(&v.cast()?, n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    run(&o, name, &a)
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATE: Duration = Duration::from_millis(12);
    /// Numbers of glass whose lower edge stays, at rest: its middle, width, height and radius
    fn glass(x: f32, w: f32, h: f32, r: f32) -> Way {
        Way { numbers: [x, 960.0, w, h, r].map(Animated::new), anchor: (0.5, 1.0) }
    }
    fn go(from: &Way, to: &Way, now: Instant) -> Way {
        let mut way = *from;
        for (n, t) in way.numbers.iter_mut().zip(to.numbers) {
            if n.target() != t.target() {
                n.go(now, t.target(), Some(Spring::new(34.0, 1.0)));
            }
        }
        way
    }

    #[test]
    fn what_lies_on_glass_keeps_to_its_edges() {
        let (now, ms) = (Instant::now(), Duration::from_millis);
        let (pill, panel) = (glass(400.0, 200.0, 40.0, 20.0), glass(727.0, 1366.0, 280.0, 34.0));
        let (open, mut cards) = (go(&pill, &panel, now), pill);
        assert_eq!(open.goal(), rect(44.0, 680.0, 1366.0, 280.0));
        assert!(!cards.joins(&open));
        cards.follow(&open, now, LATE);
        assert!(cards.joins(&open));
        let edges = |w: &Way, t: u64| w.at(now + ms(t)).map(|e| e.0);
        assert_eq!(edges(&cards, 11), [300.0, 920.0, 500.0, 960.0, 20.0], "it waits for glass that grows");
        for t in 0..400 {
            let (a, b) = (edges(&open, t), edges(&cards, t + 12));
            assert!((0..5).all(|i| (a[i] - b[i]).abs() < 0.05), "{a:?} and {b:?} after {t} ms");
        }
        assert_eq!(edges(&cards, 2000), [44.0, 680.0, 1410.0, 960.0, 34.0]);
        // Nothing sticks out of glass that closes when it is ahead of it
        let later = now + ms(2000);
        cards.follow(&go(&open, &pill, later), later, LATE);
        let soon = edges(&cards, 2010);
        assert!(soon[0] > 44.0 && soon[1] > 680.0 && soon[2] < 1410.0, "{soon:?}");
    }

    #[test]
    fn what_is_on_its_way_does_not_stop() {
        let (now, ms) = (Instant::now(), Duration::from_millis);
        let pill = glass(400.0, 200.0, 40.0, 20.0);
        let open = go(&pill, &glass(400.0, 600.0, 280.0, 34.0), now);
        let mut cards = pill;
        cards.follow(&open, now, LATE);
        let t = now + ms(60);
        let before = cards.at(t);
        cards.follow(&go(&open, &glass(400.0, 900.0, 280.0, 34.0), t), t, LATE);
        // The glass itself was a little ahead
        assert!((cards.at(t)[2].0 - before[2].0).abs() < 60.0 && cards.at(t)[2].1 > 0.0);
        assert_eq!((cards.at(t)[1], cards.at(t)[3]), (before[1], before[3]), "it is as high as it was");
        assert_eq!(cards.goal(), rect(-50.0, 680.0, 900.0, 280.0));
        assert_eq!(cards.sideways(t + ms(2000)), None);
    }

    #[test]
    fn corners_of_low_glass_are_half_as_large() {
        let now = Instant::now();
        let radius = |h: f32| glass(400.0, 600.0, h, 34.0).at(now)[4].0;
        assert_eq!([0.0, 30.0, 68.0, 280.0].map(radius), [0.0, 15.0, 34.0, 34.0]);
        // and so are those of narrow glass, as on an upright bar
        let radius = |w: f32| glass(400.0, w, 600.0, 34.0).at(now)[4].0;
        assert_eq!([0.0, 30.0, 68.0, 280.0].map(radius), [0.0, 15.0, 34.0, 34.0]);
    }

    #[test]
    fn glass_rolls_up_into_the_edge_of_the_bar() {
        let s = Shape { rect: rect(100.0, 200.0, 300.0, 80.0), radius: 20.0 };
        let up = |ax, ay| s.rolled((ax, ay)).rect;
        assert_eq!([up(0.5, 0.0), up(0.5, 1.0)], [rect(100.0, 200.0, 300.0, 0.0), rect(100.0, 280.0, 300.0, 0.0)]);
        assert_eq!([up(0.0, 0.5), up(1.0, 0.5)], [rect(100.0, 200.0, 0.0, 80.0), rect(400.0, 200.0, 0.0, 80.0)]);
        assert_eq!(up(0.5, 0.5), rect(100.0, 240.0, 300.0, 0.0), "in the middle of the screen there is none");
    }
}
