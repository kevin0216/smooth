//! Where things are and where they are going.
//!
//! Every spring is told where it begins. The compositor could look for itself, but it does so only once the spring is to
//! run, and if what moves is gone by then, the window manager crashes and takes the whole screen along.
use crate::glass::{put, single, span, zoom, SIDES};
use smooth_motion::{Animated, Spring};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::Vector3;

/// the only place that makes springs, so none is without a beginning and an end
pub(crate) fn spring(c: &Compositor, s: Spring, (from, speed): (f32, f32), to: f32) -> Result<SpringScalarNaturalMotionAnimation> {
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetInitialValue(&single(from)?)?;
    a.SetInitialVelocity(speed)?;
    a.SetFinalValue(&single(to)?)?;
    Ok(a)
}

/// start `way` for properties that go together
fn run(o: &impl Interface, names: &[&HSTRING], way: Animated, now: Instant, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    if way.settled(now) {
        return names.iter().try_for_each(|n| put(&o, n, way.target()));
    }
    let a = spring(&o.Compositor()?, way.spring, way.at(now), way.target())?;
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    names.iter().try_for_each(|n| o.StartAnimation(n, &a))
}

/// Send properties to a value: on a spring that starts from where they are, as fast as they move, or from `from`; without a
/// spring at once. They set out `after` a while. `at` keeps track of them.
pub(crate) fn go(o: &impl Interface, names: &[&HSTRING], at: &Cell<Animated>, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    let now = Instant::now();
    let mut way = at.get();
    if let Some(x) = from.or((!after.is_zero()).then(|| way.value(now))) {
        // It stands still until it sets out
        way.set(x);
    }
    way.go(now, to, on);
    at.set(way.since(now + after));
    run(o, names, way, now, after)
}

/// How a visual is moved, sized and turned
pub struct Pose {
    pub visual: Visual,
    x: Cell<Animated>,
    y: Cell<Animated>,
    size: Cell<Animated>,
    angle: Cell<Animated>,
    /// until when it follows a curve. Where on it that is, only the compositor knows
    curve: Cell<Option<Instant>>,
}

impl Pose {
    /// `v` is as it was made: at the origin, upright and in its own size
    pub fn of(v: &impl Interface) -> Result<Pose> {
        let at = |x| Cell::new(Animated::new(x));
        Ok(Pose { visual: v.cast()?, x: at(0.0), y: at(0.0), size: at(1.0), angle: at(0.0), curve: Cell::new(None) })
    }
    pub fn slide(&self, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
        go(&self.visual, &[h!("Offset.X")], &self.x, from, to, on, after)
    }
    pub fn rise(&self, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
        go(&self.visual, &[h!("Offset.Y")], &self.y, from, to, on, after)
    }
    /// Move to a place, on a spring or at once.
    pub fn glide(&self, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
        if on.is_none() {
            self.visual.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
        }
        self.slide(None, x, on, Duration::ZERO)?;
        self.rise(None, y, on, Duration::ZERO)
    }
    pub fn scale(&self, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
        if let Some(s) = on.filter(|_| from.is_none() && self.curved()) {
            return self.zoom(None, to, Duration::from_secs_f32(s.settle(0.01)));
        }
        self.curve.set(None);
        go(&self.visual, &SIDES, &self.size, from, to, on, after)
    }
    pub fn turn(&self, degrees: f32, on: Option<Spring>) -> Result<()> {
        go(&self.visual, &[h!("RotationAngleInDegrees")], &self.angle, None, degrees, on, Duration::ZERO)
    }
    /// The same as `scale`, but on a curve, which finds out by itself where it begins
    pub fn zoom(&self, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
        self.curve.set(Some(Instant::now() + time));
        self.size.set(Animated::new(to));
        zoom(&self.visual, from, to, time)
    }
    /// It is about to leave the ground for `time`, on curves that end where it stands
    pub(crate) fn jump(&self, time: Duration) {
        self.curve.set(Some(Instant::now() + time));
        self.y.set(Animated::new(0.0));
        self.size.set(Animated::new(1.0));
    }
    pub(crate) fn curved(&self) -> bool {
        self.curve.get().is_some_and(|t| Instant::now() < t)
    }
    /// Push it off the ground, so many pixels a second. The spring brings it back
    pub(crate) fn push(&self, speed: f32, on: Spring) -> Result<()> {
        let now = Instant::now();
        let mut way = self.y.get();
        way.go(now, 0.0, Some(on));
        self.y.set(way.pushed(speed));
        run(&self.visual, &[h!("Offset.Y")], self.y.get(), now, Duration::ZERO)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn springs_are_made_here_only() {
        let (mut dirs, mut found) = (vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")], vec![]);
        while let Some(d) = dirs.pop() {
            for p in std::fs::read_dir(d).unwrap().map(|f| f.unwrap().path()) {
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|e| e == "rs") && std::fs::read_to_string(&p).unwrap().contains(concat!("Create", "Spring")) {
                    found.push(p.file_name().unwrap().to_owned());
                }
            }
        }
        assert_eq!(found, ["pose.rs"], "one without a beginning crashes the window manager");
    }
}
