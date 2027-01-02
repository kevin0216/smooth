//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, span, ui_color};
use crate::painter::{Painter, TextStyle};
use crate::pose::{go, Pose};
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_FILL_MODE_ALTERNATE, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1Geometry, D2D1_ROUNDED_RECT};
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl};
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    /// how thick its line is, and the colour
    look: Cell<Option<(f32, Color)>>,
    /// Where it stands, and until when it can be seen if it is on its way out.
    at: Cell<Option<(Rect, Option<Instant>)>>,
    /// left and upper edge, width and height on their way
    sides: [Cell<Animated>; 4],
}
const SIDES: [&HSTRING; 4] = [h!("Offset.X"), h!("Offset.Y"), h!("Size.X"), h!("Size.Y")];

/// send something to a place, all four sides of it on the same spring
fn sides_to(o: &impl Interface, sides: &[Cell<Animated>; 4], a: Rect, on: Option<Spring>) -> Result<()> {
    let to = SIDES.iter().zip(sides).zip([a.x, a.y, a.w, a.h]);
    to.into_iter().try_for_each(|((n, at), v)| go(o, &[*n], at, (None, 0.0), v, on, Duration::ZERO))
}

impl Frame {
    /// `line`: thickness of the outline; 0 for a filled highlight.
    pub fn new(gfx: &Gfx, area: (f32, f32), line: f32, col: Color) -> Result<Frame> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(area.0, area.1))?;
        visual.SetOpacity(0.0)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
        visual.Shapes()?.Append(&shape)?;
        let f = Frame { visual, geo, shape, look: Cell::new(None), at: Cell::new(None), sides: [0.0; 4].map(|v| Cell::new(Animated::new(v))) };
        f.look(gfx, line, col)?;
        Ok(f)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        self.look(gfx, self.line(), col)
    }
    /// An outline can become a highlight and the other way round, as for `new`
    pub fn look(&self, gfx: &Gfx, line: f32, col: Color) -> Result<()> {
        if self.look.replace(Some((line, col))) == Some((line, col)) {
            return Ok(());
        }
        let b: CompositionBrush = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?.cast()?;
        let (stroke, fill) = if line > 0.0 { (Some(&b), None) } else { (None, Some(&b)) };
        self.shape.SetStrokeThickness(line)?;
        self.shape.SetStrokeBrush(stroke)?;
        self.shape.SetFillBrush(fill)
    }
    pub fn line(&self) -> f32 {
        self.look.get().map_or(0.0, |l| l.0)
    }
    pub fn at(&self) -> Option<Rect> {
        self.at.get().filter(|a| a.1.is_none()).map(|a| a.0)
    }
    /// The same, or where it is just fading.
    pub fn seen(&self) -> Option<Rect> {
        self.at.get().filter(|a| a.1.is_none_or(|end| Instant::now() < end)).map(|a| a.0)
    }
    /// Glides when it can be seen, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let (was, shown) = (self.seen(), self.at().is_some());
        self.at.set(Some((r, None)));
        if !shown {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        if was == Some(r) {
            return Ok(());
        }
        let i = self.line() / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.geo.SetCornerRadius(v2(q, q))?;
        let on = on.filter(|_| was.is_some());
        if on.is_none() {
            self.geo.SetOffset(v2(a.x, a.y))?;
            self.geo.SetSize(v2(a.w, a.h))?;
        }
        sides_to(&self.geo, &self.sides, a, on)
    }
    /// Put it where it was sent, for the reason `Glass::settle` gives.
    pub fn settle(&self) -> Result<()> {
        let (Some(r), i) = (self.at(), self.line() / 2.0) else { return Ok(()) };
        sides_to(&self.geo, &self.sides, r.inset(i, i), None)
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line() / 2.0 + by;
        match (self.at(), on) {
            (Some(r), Some(_)) => sides_to(&self.geo, &self.sides, r.inset(i, i), on),
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        self.hide_after(time, Duration::ZERO)
    }
    /// Wait a little before it fades: on the way over the gap to the next place it should not blink.
    pub fn hide_after(&self, time: Duration, wait: Duration) -> Result<()> {
        let Some((r, end)) = self.at.get() else { return Ok(()) };
        let gone = Instant::now() + wait + time;
        if end.is_some_and(|t| t <= gone) {
            return Ok(());
        }
        self.at.set(Some((r, Some(gone))));
        fade(&self.visual, None, 0.0, time, wait)
    }
}

/// a shape of Direct2D, the way the compositor takes it
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Outline(ID2D1Geometry);
/// all there is but `place`, for what lies below something that is there
pub(crate) fn all_but(gfx: &Gfx, place: ID2D1Geometry) -> Result<CompositionPathGeometry> {
    let whole = D2D_RECT_F { left: -2.0 * FAR, top: -2.0 * FAR, right: 2.0 * FAR, bottom: 2.0 * FAR };
    let rest: ID2D1Geometry = unsafe {
        let parts = [gfx.factory.CreateRectangleGeometry(&whole)?.cast()?, place];
        gfx.factory.CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &parts.map(Some))?.cast()?
    };
    gfx.compositor.CreatePathGeometryWithPath(&CompositionPath::Create(&IGeometrySource2D::from(Outline(rest)))?)
}
impl IGeometrySource2D_Impl for Outline_Impl {}
impl IGeometrySource2DInterop_Impl for Outline_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

/// a picture that goes along with a frame. With less room than all of it takes it shows its beginning and its very end, like a
/// drawer that is pushed in
pub struct Rider {
    pub visual: ContainerVisual,
    /// for what it goes over: all but the place where it is, as nothing should shine through
    pub rest: CompositionGeometricClip,
    face: Layer,
    /// the same picture again, which keeps to the end of the room
    end: SpriteVisual,
    /// what of the two is to be seen
    cuts: [InsetClip; 2],
    rtl: bool,
    /// where it stands, and whether it can be seen there
    at: Cell<Option<(Rect, bool)>>,
    sides: [Cell<Animated>; 4],
}
/// further than any list is long
const FAR: f32 = 1e5;
impl Rider {
    /// `rtl`: as `Painter::mirror`
    pub fn new(gfx: &Rc<Gfx>, rtl: bool) -> Result<Rider> {
        let c = &gfx.compositor;
        let (visual, room, face, end) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, gfx.layer()?, c.CreateSpriteVisual()?);
        let cuts = [c.CreateInsetClip()?, c.CreateInsetClip()?];
        room.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        room.SetClip(&cuts[0])?;
        end.SetClip(&cuts[1])?;
        end.SetBrush(face.brush())?;
        // The one on the right stays there, however much room there is
        let right: Visual = if rtl { face.visual.cast()? } else { end.cast()? };
        right.SetRelativeOffsetAdjustment(v3(1.0, 0.0))?;
        right.SetAnchorPoint(v2(1.0, 0.0))?;
        room.Children()?.InsertAtTop(&face.visual)?;
        let kids = visual.Children()?;
        kids.InsertAtTop(&room)?;
        kids.InsertAtTop(&end)?;
        visual.SetOpacity(0.0)?;
        let rest = c.CreateGeometricClip()?;
        // Out of sight it is in nobody's way
        let side = if rtl { "v.Offset.X + v.Size.X" } else { "v.Offset.X" };
        let place = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector2(v.Opacity > 0 ? {side} : {FAR}, v.Offset.Y)")))?;
        place.SetReferenceParameter(h!("v"), &visual)?;
        rest.StartAnimation(h!("Offset"), &place)?;
        Ok(Rider { visual, rest, face, end, cuts, rtl, at: Cell::new(None), sides: [0.0; 4].map(|v| Cell::new(Animated::new(v))) })
    }
    /// `w`×`h` is all of it, with `round` corners, and so much of its `end` is always there
    pub fn paint(&self, gfx: &Gfx, (w, h): (f32, f32), (round, end): (f32, f32), scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        // A hair less than whole pixels, as layers round up
        let whole = |v: f32| ((v * scale).round() - 0.01) / scale;
        self.face.paint(whole(w), whole(h), scale, draw)?;
        let (all, end) = (self.face.visual.Size()?, (end * scale).round());
        self.end.SetSize(all)?;
        let cut = |c: &InsetClip, left: bool, by: f32| if left { c.SetLeftInset(by) } else { c.SetRightInset(by) };
        cut(&self.cuts[0], self.rtl, end)?;
        cut(&self.cuts[1], !self.rtl, all.X - end)?;
        // Nothing comes after its end, so the place goes on there however wide it is
        let (q, (left, right)) = (round * scale, if self.rtl { (-FAR, 0.0) } else { (0.0, FAR) });
        let place = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left, top: 0.0, right, bottom: all.Y }, radiusX: q, radiusY: q };
        self.rest.SetGeometry(&all_but(gfx, unsafe { gfx.factory.CreateRoundedRectangleGeometry(&place)?.cast()? })?)
    }
    /// where it can be seen
    pub fn at(&self) -> Option<Rect> {
        self.at.get().filter(|a| a.1).map(|a| a.0)
    }
    /// go to a place, also when there is nothing to be `seen` of it, to be found there the next time
    pub fn go(&self, r: Rect, seen: bool, on: Option<Spring>, time: Duration) -> Result<()> {
        let was = self.at.replace(Some((r, seen)));
        if was.map(|w| w.1) != Some(seen) {
            fade(&self.visual, None, seen as u8 as f32, time, Duration::ZERO)?;
        }
        if was.map(|w| w.0) == Some(r) {
            return Ok(());
        }
        let (a, on) = (Rect { h: self.face.visual.Size()?.Y, ..r }, on.filter(|_| was.is_some()));
        if on.is_none() {
            self.visual.SetOffset(v3(a.x, a.y))?;
            self.visual.SetSize(v2(a.w, a.h))?;
        }
        sides_to(&self.visual, &self.sides, a, on)
    }
}

/// Bars that dance to the music.
pub struct Wave {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    shapes: Vec<CompositionSpriteShape>,
}
const BAR: [&HSTRING; 5] = [h!("a"), h!("b"), h!("c"), h!("d"), h!("e")];

impl Wave {
    pub fn new(gfx: &Gfx, r: Rect, col: Color) -> Result<Wave> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        let props = c.CreatePropertySet()?;
        let step = r.w / BAR.len() as f32;
        let w = (step * 0.62).round().max(2.0);
        let mut shapes = vec![];
        for (i, n) in BAR.iter().enumerate() {
            props.InsertScalar(n, 0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetCornerRadius(v2(w / 2.0, w / 2.0))?;
            let x = (i as f32 * step + (step - w) / 2.0).round();
            let tall = format!("({w} + ({} - {w}) * p.{n})", r.h);
            for (name, e) in [(h!("Size"), format!("Vector2({w}, {tall})")), (h!("Offset"), format!("Vector2({x}, ({} - {tall}) / 2)", r.h))] {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("p"), &props)?;
                geo.StartAnimation(name, &e)?;
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            visual.Shapes()?.Append(&s)?;
            shapes.push(s);
        }
        let w = Wave { visual, props, shapes };
        w.color(gfx, col)?;
        Ok(w)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        self.shapes.iter().try_for_each(|s| s.SetFillBrush(&b))
    }
    /// Loudness of each bar, 0–1; it is reached in `time`.
    pub fn set(&self, levels: &[f32; 5], time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        for (n, v) in BAR.iter().zip(levels) {
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v.clamp(0.0, 1.0), &c.CreateLinearEasingFunction()?)?;
            a.SetDuration(span(time))?;
            self.props.StartAnimation(n, &a)?;
        }
        Ok(())
    }
}

/// A line of text too long for its place, passing by with soft edges.
pub struct Marquee {
    pub visual: SpriteVisual,
    _text: Layer,
    _mask: Layer,
}
impl Marquee {
    /// `rtl`: the text is read from right to left, so it begins there and passes the other way.
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle, rtl: bool) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge where it begins lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(if rtl { r.x } else { r.x - SOFT * scale }, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.mirror(rtl);
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.mirror(rtl);
            p.fill_gradient(p.area(), 0.0, &[(0.0, white.alpha(0.0)), (SOFT / w, white), (0.9, white), (1.0, white.alpha(0.0))], true)
        })?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(line.brush())?;
        b.SetMask(mask.brush())?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBrush(&b)?;
        // Rest, pass by, rest again.
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let (rest, go) = (3.0, one / 32.0);
        let away = -(one * scale).round();
        let (from, to) = if rtl { (away, 0.0) } else { (0.0, away) };
        a.InsertKeyFrame(0.0, from)?;
        a.InsertKeyFrame(rest / (rest + go), from)?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, _text: line, _mask: mask })
    }
}

/// One line of text that gives way to the next: the old one rises and fades while the new one comes up into its place.
pub struct Verse {
    pub visual: ContainerVisual,
    line: Option<(Layer, Pose)>,
    /// The one on its way out, kept until the next takes its turn.
    gone: Option<Layer>,
}
impl Verse {
    pub fn new(gfx: &Gfx, r: Rect) -> Result<Verse> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetClip(&c.CreateInsetClip()?)?;
        Ok(Verse { visual, line: None, gone: None })
    }
    /// `on` and `time` are the way it moves and fades; without a spring the text is simply replaced. `rtl`: as `Painter::mirror`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, gfx: &Rc<Gfx>, scale: f32, text: &str, style: TextStyle, rtl: bool, on: Option<Spring>, time: Duration) -> Result<()> {
        let size = self.visual.Size()?;
        let kids = self.visual.Children()?;
        let new = gfx.layer()?;
        new.paint(size.X / scale, size.Y / scale, scale, |p| {
            p.mirror(rtl);
            p.text(text, p.area(), style)
        })?;
        if let Some(old) = self.gone.take() {
            kids.Remove(&old.visual)?;
        }
        let far = (size.Y * 0.7).round();
        let moves = on.filter(|_| self.line.is_some());
        if let Some((old, pose)) = self.line.take() {
            if moves.is_some() {
                let old = self.gone.insert(old);
                pose.rise(None, -far, moves, Duration::ZERO)?;
                fade(&old.visual, None, 0.0, time, Duration::ZERO)?;
            } else {
                kids.Remove(&old.visual)?;
            }
        }
        let pose = Pose::of(&new.visual)?;
        kids.InsertAtTop(&new.visual)?;
        let (new, pose) = self.line.insert((new, pose));
        if moves.is_some() {
            pose.rise(Some(far), 0.0, moves, Duration::ZERO)?;
            fade(&new.visual, Some(0.0), 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// a formula, and what its names stand for
pub(crate) fn formula(c: &Compositor, e: &str, names: &[(&HSTRING, CompositionObject)]) -> Result<ExpressionAnimation> {
    let x = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
    names.iter().try_for_each(|(n, o)| x.SetReferenceParameter(n, o))?;
    Ok(x)
}

/// Let scrolled content, painted with `picture`, fade out at the edges of its view instead of being cut off.
/// `scroller` moves it, `y` is its place on that, `view` and `total` are heights.
pub fn soft_edges(gfx: &Gfx, picture: &impl Interface, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<CompositionMaskBrush> {
    Edges { names: vec![(h!("s"), scroller.cast()?)], view: view.to_string(), total: total.to_string(), most: view, soft }.soften(gfx, picture, &y.to_string())
}

/// The view on something scrolled, at the edges of which that fades. How high they are is told by formulas, in which `s` is
/// what scrolls, and `names` says what else there is
pub(crate) struct Edges {
    pub names: Vec<(&'static HSTRING, CompositionObject)>,
    pub view: String,
    pub total: String,
    /// how high the view ever is
    pub most: f32,
    pub soft: f32,
}
impl Edges {
    /// the same picture with soft edges, for something that begins at `y`
    pub fn soften(&self, gfx: &Gfx, picture: &impl Interface, y: &str) -> Result<CompositionMaskBrush> {
        let (c, Edges { view, total, most, soft, .. }) = (&gfx.compositor, self);
        let g = c.CreateLinearGradientBrush()?;
        g.SetMappingMode(CompositionMappingMode::Absolute)?;
        g.SetStartPoint(v2(0.0, 0.0))?;
        g.SetEndPoint(v2(0.0, *most))?;
        // Nothing fades at an end that has been reached.
        let top = format!("Clamp(-s.Offset.Y, 0, {soft}) / {most}");
        let bottom = format!("({view} - Clamp({total} - {view} + s.Offset.Y, 0, {soft})) / {most}");
        let end = (*view != most.to_string()).then(|| format!("{view} / {most}"));
        for (a, at) in [(0.0, None), (1.0, Some(top)), (1.0, Some(bottom)), (0.0, end)] {
            let last = g.ColorStops()?.Size()? == 3;
            let s = c.CreateColorGradientStopWithOffsetAndColor(last as u8 as f32, ui_color(Color::WHITE.alpha(a)))?;
            if let Some(e) = at {
                s.StartAnimation(h!("Offset"), &formula(c, &e, &self.names)?)?;
            }
            g.ColorStops()?.Append(&s)?;
        }
        g.StartAnimation(h!("Offset"), &formula(c, &format!("Vector2(0, -s.Offset.Y - ({y}))"), &self.names)?)?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(&picture.cast::<CompositionBrush>()?)?;
        b.SetMask(&g)?;
        Ok(b)
    }
}

/// something to lie behind rows, however many they are: `draw` paints it once, and only what is between its corners is stretched
pub fn plate(gfx: &Rc<Gfx>, corner: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<CompositionBrush> {
    let inset = (corner * scale).ceil() + 1.0;
    // A hair less than whole pixels, as layers round up
    let (face, side) = (gfx.layer()?, (inset * 2.0 + 1.99) / scale);
    face.paint(side, side, scale, draw)?;
    face.stretch()?;
    let nine = gfx.compositor.CreateNineGridBrush()?;
    nine.SetInsets(inset)?;
    nine.SetSource(face.brush())?;
    nine.cast()
}

/// a shape that flashes to be noticed
pub struct Flash {
    pub visual: SpriteVisual,
    _shape: Layer,
}
impl Flash {
    /// `r` in pixels, the points in units of the interface
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, shape: &[(f32, f32)], col: Color) -> Result<Flash> {
        let layer = gfx.layer()?;
        layer.paint(r.w / scale, r.h / scale, scale, |p| p.shape(shape, col))?;
        let visual = layer.visual.clone();
        visual.SetOffset(v3(r.x, r.y))?;
        // There for longer than it is gone, and never quite gone
        let c = &gfx.compositor;
        let (a, ease) = (c.CreateScalarKeyFrameAnimation()?, c.CreateCubicBezierEasingFunction(v2(0.4, 0.0), v2(0.6, 1.0))?);
        for (at, opacity) in [(0.0, 1.0), (0.4, 1.0), (0.65, 0.1), (0.9, 1.0), (1.0, 1.0)] {
            a.InsertKeyFrameWithEasingFunction(at, opacity, &ease)?;
        }
        a.SetDuration(span(Duration::from_millis(1300)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        visual.StartAnimation(h!("Opacity"), &a)?;
        Ok(Flash { visual, _shape: layer })
    }
}

/// The blinking line in a text field.
pub struct Caret {
    pub visual: SpriteVisual,
}
impl Caret {
    pub fn new(gfx: &Gfx, col: Color) -> Result<Caret> {
        let visual = gfx.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(col))?)?;
        Ok(Caret { visual })
    }
    /// Every move starts the blink over, so it is always visible while typing.
    pub fn place(&self, r: Rect) -> Result<()> {
        self.visual.SetOffset(v3(r.x.round(), r.y.round()))?;
        self.visual.SetSize(v2(r.w.max(1.0).round(), r.h.round()))?;
        let c = self.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        a.SetDuration(span(Duration::from_millis(1060)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
}

/// How far the pointer reaches: icons near it grow. One per bar.
pub struct Lens {
    pub props: CompositionPropertySet,
}
impl Lens {
    pub fn new(gfx: &Gfx) -> Result<Lens> {
        let props = gfx.compositor.CreatePropertySet()?;
        props.InsertScalar(h!("x"), 0.0)?;
        props.InsertScalar(h!("k"), 0.0)?;
        Ok(Lens { props })
    }
    /// Let a visual centred at `x` (in the lens' coordinates) grow up to `max` times. `down`: the icons stand below each
    /// other, and `x` is a height.
    pub fn attach(&self, v: &Visual, reach: f32, max: f32, down: bool) -> Result<()> {
        let c = v.Compositor()?;
        let d = if down { 'Y' } else { 'X' };
        let near = format!("Max(0, 1 - Abs(this.Target.Offset.{d} + this.Target.Size.{d} / 2 - l.x) / r)");
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1)")))?;
        e.SetReferenceParameter(h!("l"), &self.props)?;
        e.SetScalarParameter(h!("r"), reach)?;
        e.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        self.props.InsertScalar(h!("x"), x)
    }
    /// 1 while the pointer is over the bar, 0 otherwise.
    pub fn strength(&self, k: f32, time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, k)?;
        a.SetDuration(span(time.max(Duration::from_millis(1))))?;
        self.props.StartAnimation(h!("k"), &a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::WinRT::*;

    #[test]
    fn a_rider_goes_the_way_of_its_frame() {
        // The compositor wants one on its thread
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let (gfx, on) = (Gfx::new().unwrap(), Some(Spring::new(22.0, 0.82)));
        for rtl in [false, true] {
            let (frame, rider) = (Frame::new(&gfx, (400.0, 400.0), 2.0, Color::WHITE).unwrap(), Rider::new(&gfx, rtl).unwrap());
            rider.paint(&gfx, (150.0, 28.0), (9.0, 8.0), 1.0, |_| ()).unwrap();
            let go = |row: f32, w: f32, seen| {
                frame.go(rect(0.0, 44.0 * row, 400.0, 40.0), 12.0, on, Duration::ZERO).unwrap();
                rider.go(rect(if rtl { 10.0 } else { 390.0 - w }, 44.0 * row + 6.0, w, 28.0), seen, on, Duration::ZERO).unwrap();
            };
            // How far it is on each side, and on which spring
            let ways = |sides: &[Cell<Animated>; 4]| [0, 1, 2, 3].map(|i| sides[i].get()).map(|a| ((a.target() - a.origin()).round(), (a.target() != a.origin()).then_some(a.spring)));
            go(0.0, 150.0, true);
            assert_eq!(ways(&rider.sides), [(0.0, None); 4], "the first time it is simply there");
            go(1.0, 150.0, true);
            assert_eq!(ways(&rider.sides), [(0.0, None), (44.0, on), (0.0, None), (0.0, None)]);
            assert_eq!(ways(&rider.sides)[1], ways(&frame.sides)[1]);
            assert_eq!(rider.at(), Some(rect(if rtl { 10.0 } else { 240.0 }, 50.0, 150.0, 28.0)));
            // Out of sight it goes along, and its end stays where it is
            go(2.0, 32.0, false);
            let [x, y, w, h] = ways(&rider.sides);
            assert_eq!((x, w, h), (if rtl { (0.0, None) } else { (118.0, on) }, (-118.0, on), (0.0, None)));
            // How far it still has to go depends on how busy the computer is
            assert_eq!((rider.sides[1].get().target(), y.1, rider.at()), (94.0, on, None));
        }
    }
}
