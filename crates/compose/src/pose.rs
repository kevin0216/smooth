//! Where things are and where they are going.
//!
//! Every spring is told where it begins. The compositor could look for itself, but it does so only once the spring is to
//! run, and if what moves is gone by then, the window manager crashes and takes the whole screen along. It does the same
//! when a spring begins or ends at no number.
use crate::glass::{put, single, span, zoom, SIDES};
use crate::springs::swing;
use smooth_motion::{Animated, Spring};
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::UI::Composition::*;
use windows_numerics::Vector3;

/// the only place that makes springs, so none is without a beginning and an end
pub(crate) fn spring(c: &Compositor, s: Spring, (from, speed): (f32, f32), to: f32) -> Result<SpringScalarNaturalMotionAnimation> {
    // Better something stays where it is than all of the screen goes black
    if !s.sound() || ![from, speed, to].iter().all(|v| v.is_finite()) {
        return Err(E_INVALIDARG.into());
    }
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetInitialValue(&single(from)?)?;
    a.SetInitialVelocity(speed)?;
    a.SetFinalValue(&single(to)?)?;
    Ok(a)
}

/// where something goes from now on. It stands still until it sets out, which is `after` a while
fn way(mut a: Animated, now: Instant, (from, speed): (Option<f32>, f32), to: f32, on: Option<Spring>, after: Duration) -> Animated {
    if let Some(x) = from.filter(|x| x.is_finite()).or((!after.is_zero()).then(|| a.value(now))) {
        a.set(x);
    }
    let on = on.filter(Spring::sound);
    a.go(now, to, on);
    // Without a spring nothing would bring it back
    let a = if on.is_some() && speed.is_normal() { a.pushed(speed) } else { a };
    a.since(now + after)
}

/// start `way` for properties that go together
fn run(o: &impl Interface, names: &[&HSTRING], way: Animated, now: Instant, after: Duration) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let start = now + after;
    // A spring without a way to go would not even start, and leave everything as it is.
    if way.settled(start) {
        return names.iter().try_for_each(|n| put(&o, n, way.target()));
    }
    let a = spring(&o.Compositor()?, way.spring, way.at(start), way.target())?;
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    names.iter().try_for_each(|n| swing(&o, n, &a, way.spring, way.target(), after))
}

/// Send properties to a value: on a spring that starts from where they are, as fast as they move, or from `from`; without a
/// spring at once. They set out `after` a while, with a `speed` of their own unless that is 0. `at` keeps track of them.
pub(crate) fn go(o: &impl Interface, names: &[&HSTRING], at: &Cell<Animated>, (from, speed): (Option<f32>, f32), to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    // What is no number is no place to go to
    if !to.is_finite() {
        return Ok(());
    }
    let now = Instant::now();
    at.set(way(at.get(), now, (from, speed), to, on, after));
    run(o, names, at.get(), now, after)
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
        go(&self.visual, &[h!("Offset.X")], &self.x, (from, 0.0), to, on, after)
    }
    pub fn rise(&self, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
        go(&self.visual, &[h!("Offset.Y")], &self.y, (from, 0.0), to, on, after)
    }
    /// go to a place with a speed of its own to set out with, so many pixels a second, such as that of a finger, or a run-up the
    /// other way. Where that is 0 it goes on as fast as it moves
    pub fn toss(&self, to: (f32, f32), speed: (f32, f32), on: Option<Spring>, after: Duration) -> Result<()> {
        go(&self.visual, &[h!("Offset.X")], &self.x, (None, speed.0), to.0, on, after)?;
        go(&self.visual, &[h!("Offset.Y")], &self.y, (None, speed.1), to.1, on, after)
    }
    /// Move to a place, on a spring or at once.
    pub fn glide(&self, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
        if on.is_none() && x.is_finite() && y.is_finite() {
            self.visual.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
        }
        self.slide(None, x, on, Duration::ZERO)?;
        self.rise(None, y, on, Duration::ZERO)
    }
    pub fn scale(&self, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
        if let Some(s) = on.filter(|s| s.sound() && from.is_none() && self.curved()) {
            return self.zoom(None, to, Duration::from_secs_f32(s.settle(0.01)));
        }
        self.curve.set(None);
        go(&self.visual, &SIDES, &self.size, (from, 0.0), to, on, after)
    }
    /// go on from `by` below where another one is, as fast as that moves. Nothing moves until it is sent somewhere
    pub fn relay(&self, from: &Pose, by: f32) {
        self.x.set(from.x.get());
        self.y.set(from.y.get().moved(by));
    }
    pub fn turn(&self, degrees: f32, on: Option<Spring>) -> Result<()> {
        go(&self.visual, &[h!("RotationAngleInDegrees")], &self.angle, (None, 0.0), degrees, on, Duration::ZERO)
    }
    /// The same as `scale`, but on a curve, which finds out by itself where it begins
    pub fn zoom(&self, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
        if !to.is_finite() {
            return Ok(());
        }
        self.curve.set(Some(Instant::now() + time));
        self.size.set(Animated::new(to));
        zoom(&self.visual, from, to, time)
    }
    /// It is about to leave the ground for `time`, up or down or `sideways`, on curves that end where it stands
    pub(crate) fn jump(&self, sideways: bool, time: Duration) {
        self.curve.set(Some(Instant::now() + time));
        let way = if sideways { &self.x } else { &self.y };
        way.set(Animated::new(0.0));
        self.size.set(Animated::new(1.0));
    }
    pub(crate) fn curved(&self) -> bool {
        self.curve.get().is_some_and(|t| Instant::now() < t)
    }
    /// Push it off the ground, so many pixels a second to the right and down. The spring brings it back
    pub(crate) fn push(&self, speed: (f32, f32), on: Spring) -> Result<()> {
        let axes = [(h!("Offset.X"), &self.x, speed.0), (h!("Offset.Y"), &self.y, speed.1)];
        axes.into_iter().filter(|a| a.2 != 0.0).try_for_each(|(n, at, v)| go(&self.visual, &[n], at, (None, v), 0.0, Some(on), Duration::ZERO))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::{dip, hop};
    use windows::Win32::System::WinRT::*;

    const NONE: [f32; 3] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];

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

    #[test]
    fn a_run_up_leads_the_other_way_first() {
        let (now, ms, on) = (Instant::now(), Duration::from_millis, Some(Spring::new(18.0, 1.0)));
        let a = way(Animated::new(0.0), now, (None, -500.0), 76.0, on, ms(50));
        assert_eq!([0, 49, 50].map(|t| a.at(now + ms(t))), [(0.0, 0.0), (0.0, 0.0), (0.0, -500.0)], "it stands still until it sets out");
        assert!(a.value(now + ms(70)) < -2.0 && a.value(now + ms(2000)) == 76.0);
        // Halfway it turns around where it is, as fast as it moves or with a speed of its own
        let t = now + ms(150);
        assert!(a.at(t).0 > 0.0 && a.at(t).1 > 0.0);
        assert_eq!(way(a, t, (None, 0.0), 0.0, on, Duration::ZERO).at(t), a.at(t));
        assert_eq!(way(a, t, (None, 90.0), 0.0, on, Duration::ZERO).at(t), (a.value(t), 90.0));
    }

    #[test]
    fn a_list_goes_on_as_fast_as_it_was_pushed() {
        let (now, ms) = (Instant::now(), Duration::from_millis);
        for (to, speed) in [(-600.0, -2000.0), (-40.0, -5000.0), (300.0, 900.0)] {
            // This is how hard the spring has to be for that
            let a = way(Animated::new(0.0), now, (None, speed), to, Some(Spring::new(speed / to, 1.0)), Duration::ZERO);
            assert_eq!((a.at(now), a.value(now + ms(4000))), ((0.0, speed), to));
            let part: Vec<f32> = (0..4000).map(|t| a.value(now + ms(t)) / to).collect();
            assert!(part.windows(2).all(|p| p[0] <= p[1] + 1e-4 && p[1] < 1.0001), "it neither turns back nor runs over the end");
        }
    }

    #[test]
    fn what_has_no_way_to_go_is_put_there() {
        let (now, on) = (Instant::now(), Some(Spring::new(25.0, 0.42)));
        let rests = |from, speed, on| way(Animated::new(5.0), now, (from, speed), 5.0, on, Duration::ZERO).settled(now);
        assert!(rests(None, 0.0, on) && rests(Some(5.0), -0.0, on), "a spring would not even start");
        assert!(rests(Some(9.0), 300.0, None), "nothing would bring it back");
        assert!(!rests(Some(9.0), 0.0, on) && !rests(None, 300.0, on));
    }

    #[test]
    fn nothing_but_numbers_comes_out() {
        let (now, ms, good) = (Instant::now(), Duration::from_millis, Spring::new(22.0, 0.82));
        let odd = || NONE.into_iter().chain([0.0, -0.0, -7.0, 7.0]);
        let springs: Vec<_> = odd().flat_map(|v| [Spring::new(v, 1.0), Spring::new(15.0, v)]).chain([good]).map(Some).chain([None]).collect();
        for (from, speed) in odd().map(Some).chain([None]).flat_map(|x| odd().map(move |v| (x, v))) {
            for (on, after) in springs.iter().flat_map(|s| [(*s, Duration::ZERO), (*s, ms(30))]) {
                let a = way(Animated::new(3.0), now, (from, speed), 40.0, on, after);
                let fine = |(x, v): (f32, f32)| x.is_finite() && v.is_finite();
                assert!((0..900).step_by(30).all(|t| fine(a.at(now + ms(t)))), "{from:?} {speed} {on:?}");
                assert!(a.settled(now) || on.is_some_and(|s| s.sound()));
                assert_eq!(a.value(now + ms(3000)), 40.0, "and it arrives");
            }
        }
    }

    #[test]
    fn a_visual_goes_where_it_is_sent() {
        // The compositor wants one on its thread
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let c = Compositor::new().unwrap();
        let (p, on) = (Pose::of(&c.CreateContainerVisual().unwrap()).unwrap(), Spring::new(13.0, 0.5));
        let goals = || [&p.x, &p.y, &p.size].map(|a| a.get().target());
        let moves = || [&p.x, &p.y].map(|a| !a.get().settled(Instant::now()));
        dip(&p, (7.0, 0.0), Some(on)).unwrap();
        assert_eq!((goals(), moves()), ([0.0, 0.0, 1.0], [true, false]), "off the ground, and only that way");
        dip(&p, (0.0, -7.0), Some(on)).unwrap();
        assert_eq!((goals(), moves()), ([0.0, 0.0, 1.0], [true, true]));
        hop(&p, (-20.0, 0.0), Duration::from_secs(60)).unwrap();
        assert_eq!(moves(), [false, true], "a curve has taken it over");
        dip(&p, (7.0, 0.0), Some(on)).unwrap();
        assert_eq!(moves(), [false, true], "in the air it cannot be pushed off the ground");
        p.glide(5.0, 6.0, None).unwrap();
        p.toss((30.0, 40.0), (0.0, -200.0), Some(on), Duration::ZERO).unwrap();
        assert_eq!((goals(), moves()), ([30.0, 40.0, 1.0], [true, true]));
        for v in NONE {
            p.toss((v, v), (v, v), Some(on), Duration::ZERO).unwrap();
            p.glide(v, 0.0, None).unwrap();
            p.scale(Some(v), v, None, Duration::ZERO).unwrap();
            p.zoom(None, v, Duration::ZERO).unwrap();
            assert_eq!(goals(), [30.0, 0.0, 1.0], "there is no way to {v}");
            assert!([((v, 0.0), 1.0), ((0.0, v), 1.0), ((0.0, 0.0), v)].iter().all(|(from, to)| spring(&c, on, *from, *to).is_err()));
        }
        // What counts as sound is what Windows takes
        assert!([(1.0, 0.05), (1.0, 4.0), (1000.0, 0.05), (1000.0, 4.0)].iter().all(|(w, z)| spring(&c, Spring::new(*w, *z), (0.0, 9.0), 1.0).is_ok()));
        assert!(spring(&c, Spring::new(0.0, 1.0), (0.0, 0.0), 1.0).is_err());
    }
}
