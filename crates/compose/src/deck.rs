//! cards of the window switcher: live pictures, what is painted on them, and the frame around the chosen one
//!
//! The window manager draws live pictures above everything else of ours. So it also gets what belongs on top of
//! them, and moves all of it on the same springs as the glass below.
use crate::gfx::Gfx;
use crate::glass::Way;
use crate::painter::Painter;
use crate::thumbs::{round, shared, Pic, Thumbs, Tree};
use smooth_motion::{Animated, Motion, Spring};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_NOREMOVE};
use windows_numerics::Matrix3x2;

/// how much is left of the cards that are not chosen
pub const DIM: f32 = 0.7;
/// how much of a window may be cut off to fill the place of its picture
const CUT: f32 = 0.25;
/// how much later the glass sets out than what is handed over here in the same frame
const LATE: Duration = Duration::from_millis(12);
/// and how much later still in a window that has just been shown
const WAKING: Duration = Duration::from_millis(16);
/// how close to its place an edge is close enough
const NEAR: f32 = 0.25;
/// opacity of cards that wait for their glass: nobody can see them, but the window manager draws them already
const FAINT: f32 = 0.0004;

/// picture of a window and what is painted on it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub win: isize,
    /// its place on the page, and that of the picture on the card
    pub at: Rect,
    pub shot: Rect,
    /// stands for what is painted on it: another number, another look
    pub face: u64,
    pub chosen: bool,
}

/// all cards on show
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hand {
    pub cards: Vec<Card>,
    /// corners of the pictures
    pub round: f32,
    /// frame around the chosen one, and its corners
    pub ring: Option<(Rect, f32)>,
}

impl Hand {
    /// the same in pixels (what is equally large stays so)
    pub fn scaled(&self, k: f32) -> Hand {
        let px = |r: Rect| rect((r.x * k).round(), (r.y * k).round(), (r.w * k).round(), (r.h * k).round());
        let cards = self.cards.iter().map(|c| Card { at: px(c.at), shot: px(c.shot), ..*c }).collect();
        Hand { cards, round: self.round * k, ring: self.ring.map(|(r, q)| (px(r), q * k)) }
    }
    /// the same on a page of this width that is laid out from right to left
    pub fn mirrored(mut self, w: f32) -> Hand {
        self.cards.iter_mut().map(|c| &mut c.at).chain(self.ring.as_mut().map(|r| &mut r.0)).for_each(|r| *r = r.mirror(w));
        self
    }
    /// how large they can be if all cards have to fit into this room
    fn within(&self, (w, h): (f32, f32)) -> f32 {
        self.cards.iter().fold(1.0, |k: f32, c| k.min(w / c.at.right()).min(h / c.at.bottom()))
    }
}

/// how to paint what belongs to the cards
pub struct Look<'a> {
    pub scale: f32,
    pub motion: Motion,
    /// whether the window has just been shown
    pub woken: bool,
    pub ring: Color,
    /// paints a card, given its number and whether its window has a picture
    pub face: &'a dyn Fn(&mut Painter, usize, bool),
}

static BROKEN: AtomicBool = AtomicBool::new(false);
/// Whether the window manager takes cards; without it they are painted like everything else, below the pictures
pub fn works() -> bool {
    shared().is_some() && !BROKEN.load(Relaxed)
}

/// Give the cards another chance, after something that may have stood in their way has changed
pub fn again() {
    BROKEN.store(false, Relaxed);
}

/// piece of a movement: when it begins, and the cubic from there
type Piece = (f32, [f32; 4]);
const STEP: f32 = 0.016;

/// The next part of a movement that takes `time`, in pieces that meet at the right places and speeds, and when it ends
///
/// `at` is a place and the speed there
fn pieces(at: impl Fn(Instant) -> (f32, f32), now: Instant, time: Duration) -> (Vec<Piece>, f32) {
    let n = (time.as_secs_f32() / STEP).ceil() as usize;
    let at = |i: usize| at(now + Duration::from_secs_f32(i as f32 * STEP));
    let piece = |i: usize| {
        let ((x0, v0), (x1, v1)) = (at(i), at(i + 1));
        let mean = (x1 - x0) / STEP;
        (i as f32 * STEP, [x0, v0, (3.0 * mean - 2.0 * v0 - v1) / STEP, (v0 + v1 - 2.0 * mean) / (STEP * STEP)])
    };
    ((0..n).map(piece).collect(), n as f32 * STEP)
}

/// Let something follow a number, as a movement, or as the value it has once it rests
fn tell(
    dev: &IDCompositionDesktopDevice,
    now: Instant,
    time: Duration,
    at: impl Fn(Instant) -> (f32, f32),
    go: impl FnOnce(&IDCompositionAnimation) -> Result<()>,
    put: impl FnOnce(f32) -> Result<()>,
) -> Result<()> {
    // Long after that it is exactly where it belongs
    let end = at(now + time + Duration::from_secs(60)).0;
    let (way, over) = pieces(at, now, time);
    if way.is_empty() {
        return put(end);
    }
    unsafe {
        let a = dev.CreateAnimation()?;
        for (t, [x, v, q, w]) in way {
            a.AddCubic(t as f64, x, v, q, w)?;
        }
        a.End(over as f64, end)?;
        go(&a)
    }
}

/// number the window manager is told about, on its way to a goal
struct Mover {
    now: Animated,
    /// how close is close enough
    near: f32,
}

impl Mover {
    fn new(v: f32, near: f32) -> Mover {
        Mover { now: Animated::new(v), near }
    }
    fn goal(&self) -> f32 {
        self.now.target()
    }
    /// Head for `to`; false if it does already
    fn send(&mut self, to: f32, on: Option<Spring>, now: Instant) -> bool {
        let other = self.goal() != to;
        if other {
            self.now.go(now, to, on);
        }
        other
    }
    fn left(&self, now: Instant) -> Duration {
        self.now.left(now, self.near)
    }
    fn tell(&self, dev: &IDCompositionDesktopDevice, now: Instant, go: impl FnOnce(&IDCompositionAnimation) -> Result<()>, put: impl FnOnce(f32) -> Result<()>) -> Result<()> {
        tell(dev, now, self.left(now), |t| self.now.at(t), go, put)
    }
}

/// how much of something can be seen
struct Light {
    fx: IDCompositionEffectGroup,
    level: Mover,
}

impl Light {
    fn new(dev: &IDCompositionDesktopDevice, v: &IDCompositionVisual2, level: f32) -> Result<Light> {
        unsafe {
            let fx = dev.CreateEffectGroup()?;
            fx.SetOpacity2(level)?;
            v.SetEffect(&fx)?;
            // Each part for itself. As one picture all of it would have to be drawn somewhere else first
            v.SetOpacityMode(DCOMPOSITION_OPACITY_MODE_MULTIPLY)?;
            Ok(Light { fx, level: Mover::new(level, 0.004) })
        }
    }
    fn go(&mut self, dev: &IDCompositionDesktopDevice, to: f32, on: Option<Spring>, now: Instant) -> Result<()> {
        if !self.level.send(to, on, now) {
            return Ok(());
        }
        let fx = &self.fx;
        self.level.tell(dev, now, |a| unsafe { fx.SetOpacity(a) }, |v| unsafe { fx.SetOpacity2(v) })
    }
}

/// card the way the window manager has it
struct Laid {
    card: Card,
    bed: IDCompositionVisual2,
    root: IDCompositionVisual2,
    light: Light,
    /// none if the window has none, such as one that was never open
    pic: Option<Pic>,
    /// what the picture is on, and how much of it can be seen
    below: IDCompositionVisual2,
    shot: Light,
    face: IDCompositionVisual2,
}

impl Drop for Laid {
    fn drop(&mut self) {
        let _ = unsafe { self.bed.RemoveVisual(&self.root) };
    }
}

struct Ring {
    v: IDCompositionVisual2,
    /// what it was painted for
    size: (f32, f32),
    color: Color,
    x: Mover,
    y: Mover,
}

pub(crate) struct Deck {
    host: IDCompositionVisual2,
    /// corner of the page, which stays where it is while the glass opens over it or closes, and goes along with its left edge
    /// when it changes in between
    root: IDCompositionVisual2,
    x: Mover,
    y: f32,
    light: Light,
    /// shows as much of the page as there is glass
    pane: IDCompositionVisual2,
    clip: IDCompositionRectangleClip,
    bed: IDCompositionVisual2,
    /// the glass, setting out when we do; none as long as the cards wait for it
    glass: Option<Way>,
    hand: Hand,
    cards: Vec<Laid>,
    ring: Option<Ring>,
}

impl Drop for Deck {
    fn drop(&mut self) {
        self.cards.clear();
        let _ = unsafe { self.host.RemoveVisual(&self.root) };
    }
}

fn place(v: &IDCompositionVisual2, x: f32, y: f32) -> Result<()> {
    unsafe {
        v.SetOffsetX2(x)?;
        v.SetOffsetY2(y)
    }
}

/// something painted by us, for the window manager to show
fn paint(t: &Tree, gfx: &Gfx, (w, h): (f32, f32), scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<IDCompositionSurface> {
    unsafe {
        let s = t.dev.CreateSurface(w.max(1.0) as u32, h.max(1.0) as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
        let mut at = POINT::default();
        let dc: ID2D1DeviceContext = gfx.note(s.BeginDraw(None, &mut at))?;
        gfx.draw(&dc, at, scale, (w / scale, h / scale), draw);
        gfx.note(s.EndDraw())?;
        Ok(s)
    }
}

impl Deck {
    /// Waiting for its glass
    fn new(t: &Tree) -> Result<Deck> {
        unsafe {
            let (root, pane, bed) = (t.dev.CreateVisual()?, t.dev.CreateVisual()?, t.dev.CreateVisual()?);
            let clip = t.dev.CreateRectangleClip()?;
            pane.AddVisual(&bed, false, None)?;
            root.AddVisual(&pane, false, None)?;
            let light = Light::new(&t.dev, &root, FAINT)?;
            t.host.AddVisual(&root, false, None)?;
            Ok(Deck { host: t.host.clone(), root, x: Mover::new(0.0, NEAR), y: 0.0, light, pane, clip, bed, glass: None, hand: Hand::default(), cards: vec![], ring: None })
        }
    }

    /// Wait at this place and in this size
    fn wait(&mut self, (x, y): (f32, f32), k: f32) -> Result<()> {
        (self.x, self.y) = (Mover::new(x, NEAR), y);
        place(&self.root, x, y)?;
        unsafe { self.root.SetTransform2(&Matrix3x2 { M11: k, M22: k, ..Default::default() }) }
    }

    /// Stay on the glass and go along with it, `late` by that much where it grows
    fn follow(&mut self, t: &Tree, glass: &Way, late: Duration, now: Instant) -> Result<()> {
        let (to, on) = (glass.goal(), glass.sideways(now));
        if self.glass.is_none() {
            unsafe { self.pane.SetClip(&self.clip)? };
        }
        let start = self.glass.get_or_insert(glass.before()).follow(glass, now, late);
        if self.x.send(to.x, on, start) {
            let root = &self.root;
            self.x.tell(&t.dev, now, |a| unsafe { root.SetOffsetX(a) }, |v| unsafe { root.SetOffsetX2(v) })?;
        }
        // The page is in its place at once, whatever its height
        self.y = to.y;
        unsafe { self.root.SetOffsetY2(to.y)? };
        self.open(t, now)
    }
    /// Show as much of the page as there is glass
    fn open(&self, t: &Tree, now: Instant) -> Result<()> {
        let Some(glass) = self.glass else { return Ok(()) };
        let c = &self.clip;
        let time = glass.left(now, NEAR).max(self.x.left(now));
        let page = |t: Instant| [self.x.now.at(t), (self.y, 0.0), self.x.now.at(t), (self.y, 0.0), (0.0, 0.0)];
        let edge = |i: usize| move |t: Instant| (glass.at(t)[i].0 - page(t)[i].0, glass.at(t)[i].1 - page(t)[i].1);
        let dev = &t.dev;
        unsafe {
            tell(dev, now, time, edge(0), |a| c.SetLeft(a), |v| c.SetLeft2(v))?;
            tell(dev, now, time, edge(1), |a| c.SetTop(a), |v| c.SetTop2(v))?;
            tell(dev, now, time, edge(2), |a| c.SetRight(a), |v| c.SetRight2(v))?;
            tell(dev, now, time, edge(3), |a| c.SetBottom(a), |v| c.SetBottom2(v))?;
            let go = |a: &IDCompositionAnimation| {
                c.SetTopLeftRadiusX(a)?;
                c.SetTopLeftRadiusY(a)?;
                c.SetTopRightRadiusX(a)?;
                c.SetTopRightRadiusY(a)?;
                c.SetBottomLeftRadiusX(a)?;
                c.SetBottomLeftRadiusY(a)?;
                c.SetBottomRightRadiusX(a)?;
                c.SetBottomRightRadiusY(a)
            };
            tell(dev, now, time, edge(4), go, |v| round(c, v))
        }
    }

    /// Put the cards in their places. New ones are made for as long as `time`, but there is at least one. Returns whether that
    /// was all of them
    fn lay(&mut self, t: &Tree, win: HWND, gfx: &Gfx, hand: &Hand, look: &Look, time: Duration) -> Result<bool> {
        let (now, mut made, mut all) = (Instant::now(), false, true);
        // As long as nobody can see them nothing has to move
        let on = look.motion.feedback().filter(|_| self.glass.is_some());
        let mut old = std::mem::take(&mut self.cards);
        for (i, c) in hand.cards.iter().enumerate() {
            let level = if c.chosen { 1.0 } else { DIM };
            // Starting over makes a picture blink, so the ones that stay are kept
            let same = |l: &Laid| l.card.win == c.win && (l.card.at.w, l.card.at.h) == (c.at.w, c.at.h);
            let kept = old.iter().position(same).map(|k| old.swap_remove(k));
            let fresh = kept.is_none();
            if fresh && made && now.elapsed() >= time {
                all = false;
                continue;
            }
            made |= fresh;
            let mut l = match kept {
                Some(l) => l,
                None => self.card(t, win, c, hand.round, level)?,
            };
            if l.card.at != c.at {
                // Names are there at once, the picture comes up in its new place. Both start anew, because the window manager
                // skips a value it was given before, wherever a movement has left it
                place(&l.root, c.at.x, c.at.y)?;
                (l.light, l.shot) = (Light::new(&t.dev, &l.root, level)?, Light::new(&t.dev, &l.below, 0.0)?);
            }
            l.light.go(&t.dev, level, on, now)?;
            l.shot.go(&t.dev, 1.0, on, now)?;
            if fresh || l.card.face != c.face {
                let s = paint(t, gfx, (c.at.w, c.at.h), look.scale, |p| (look.face)(p, i, l.pic.is_some()))?;
                unsafe { l.face.SetContent(&s)? };
            }
            l.card = *c;
            self.cards.push(l);
        }
        drop(old);
        self.frame(t, gfx, hand.ring, look, now)?;
        self.hand = hand.clone();
        Ok(all)
    }

    fn card(&self, t: &Tree, win: HWND, c: &Card, round: f32, level: f32) -> Result<Laid> {
        unsafe {
            let [root, below, face] = [t.dev.CreateVisual()?, t.dev.CreateVisual()?, t.dev.CreateVisual()?];
            place(&root, c.at.x, c.at.y)?;
            let (light, shot) = (Light::new(&t.dev, &root, level)?, Light::new(&t.dev, &below, 0.0)?);
            let pic = Pic::round(t, &below, win, c.win, c.shot, round, CUT);
            root.AddVisual(&below, false, None)?;
            root.AddVisual(&face, false, None)?;
            self.bed.AddVisual(&root, false, None)?;
            Ok(Laid { card: *c, bed: self.bed.clone(), root, light, pic, below, shot, face })
        }
    }

    /// The frame goes from card to card, above the pictures
    fn frame(&mut self, t: &Tree, gfx: &Gfx, ring: Option<(Rect, f32)>, look: &Look, now: Instant) -> Result<()> {
        let Some((r, q)) = ring else {
            if let Some(f) = self.ring.take() {
                unsafe { self.pane.RemoveVisual(&f.v)? };
            }
            return Ok(());
        };
        if self.ring.is_none() {
            unsafe {
                let v = t.dev.CreateVisual()?;
                place(&v, r.x, r.y)?;
                self.pane.AddVisual(&v, false, None)?;
                self.ring = Some(Ring { v, size: (0.0, 0.0), color: look.ring, x: Mover::new(r.x, 0.25), y: Mover::new(r.y, 0.25) });
            }
        }
        let Some(f) = &mut self.ring else { return Ok(()) };
        if (f.size, f.color) != ((r.w, r.h), look.ring) {
            (f.size, f.color) = ((r.w, r.h), look.ring);
            let k = look.scale;
            let s = paint(t, gfx, f.size, k, |p| p.stroke(p.area(), q / k, p.whole(2.0), look.ring))?;
            unsafe { f.v.SetContent(&s)? };
        }
        let (v, on) = (&f.v, look.motion.stride().filter(|_| self.glass.is_some()));
        if f.x.send(r.x, on, now) {
            f.x.tell(&t.dev, now, |a| unsafe { v.SetOffsetX(a) }, |x| unsafe { v.SetOffsetX2(x) })?;
        }
        if f.y.send(r.y, on, now) {
            f.y.tell(&t.dev, now, |a| unsafe { v.SetOffsetY(a) }, |y| unsafe { v.SetOffsetY2(y) })?;
        }
        Ok(())
    }

    /// Fade away while the glass closes. Returns how long that takes
    fn fold(&mut self, t: &Tree, glass: Option<&Way>, motion: Motion, now: Instant) -> Result<Duration> {
        if let Some((mine, g)) = self.glass.as_mut().zip(glass) {
            mine.follow(g, now, LATE);
            self.open(t, now)?;
        }
        self.light.go(&t.dev, 0.0, motion.fade(), now)?;
        Ok(self.light.level.left(now))
    }
}

impl Thumbs {
    /// Make cards before there is glass for them, for as long as `time`. Returns whether there are more to come
    ///
    /// The first time it draws them, many pictures take the window manager longer than a frame lasts. It draws only what is in
    /// the window, so they wait in a size in which all of them fit into its `room`
    pub fn prepare(&mut self, room: (f32, f32), hand: &Hand, look: &Look, time: Duration) -> bool {
        if self.dealt() {
            // The last ones are still to be taken away
            return true;
        }
        if !self.healthy() {
            self.recover();
        }
        let (old, win, gfx) = (self.deck.take(), self.win, self.gfx.clone());
        let lay = |t: &Tree| -> Result<(Deck, bool)> {
            let mut d = match old {
                Some(d) => d,
                None => Deck::new(t)?,
            };
            let all = d.lay(t, win, &gfx, hand, look, time)?;
            d.wait((0.0, 0.0), hand.within(room))?;
            unsafe { t.dev.Commit()? };
            Ok((d, all))
        };
        let Some((d, all)) = self.tree().and_then(|t| lay(t).ok()) else {
            // There is another try when they are dealt
            self.recover();
            return false;
        };
        self.deck = Some(d);
        !all
    }
    /// whether there are cards that wait for their glass
    fn waiting(&self) -> bool {
        self.deck.as_ref().is_some_and(|d| d.glass.is_none())
    }
    /// There will be no glass for them
    pub fn forget(&mut self) {
        if self.waiting() {
            self.deck = None;
            self.commit();
        }
    }
    /// Show these cards on this glass, or bring them to their new places
    ///
    /// New ones are uncovered by the glass when it opens. False if the window manager does not take them; then nothing is shown
    pub fn deal(&mut self, glass: Way, hand: &Hand, look: &Look) -> bool {
        // A lost device gets a second chance with a new one
        for _ in 0..2 {
            if !self.healthy() {
                self.recover();
            }
            if self.deck.as_ref().is_some_and(|d| d.glass.is_some_and(|g| g.joins(&glass)) && d.hand == *hand) {
                return true;
            }
            let old = self.deck.take();
            let to = glass.goal();
            let less = |g: Way| to.w < g.goal().w || to.h < g.goal().h;
            let shrinks = old.as_ref().and_then(|d| d.glass).is_some_and(less);
            let (win, gfx) = (self.win, self.gfx.clone());
            let deal = |t: &Tree| -> Result<Deck> {
                let mut d = match old {
                    Some(d) => d,
                    None => Deck::new(t)?,
                };
                if d.glass.is_none() {
                    d.wait((to.x, to.y), 1.0)?;
                }
                d.lay(t, win, &gfx, hand, look, Duration::MAX)?;
                // New cards take their time, so they go ahead, and only the movement is left to be handed over with the glass
                unsafe { t.dev.Commit()? };
                let now = Instant::now();
                d.follow(t, &glass, if look.woken { LATE + WAKING } else { LATE }, now)?;
                d.light.go(&t.dev, 1.0, look.motion.fade(), now)?;
                Ok(d)
            };
            self.deck = self.tree().and_then(|t| deal(t).ok());
            if self.deck.is_some() {
                self.hand_over(shrinks);
                return true;
            }
            self.recover();
        }
        BROKEN.store(true, Relaxed);
        false
    }
    /// whether there are cards on show
    pub fn dealt(&self) -> bool {
        self.deck.as_ref().is_some_and(|d| d.glass.is_some())
    }
    /// Take the cards away together with their glass
    pub fn fold(&mut self, glass: Option<Way>, motion: Motion) {
        let (Some(mut d), now) = (self.deck.take(), Instant::now()) else { return };
        if let Some(time) = self.tree.as_ref().and_then(|t| d.fold(t, glass.as_ref(), motion, now).ok()).filter(|t| !t.is_zero()) {
            self.folded.push((d, now + time));
        }
        self.hand_over(true);
    }
    /// Cards and glass can end up in different frames. On glass that shrinks the cards may be the first, on glass that grows
    /// they must not
    fn hand_over(&mut self, first: bool) {
        self.due = !first;
        if first {
            self.commit();
        }
    }
    /// Hand over what has changed, and finish what is on its way out. Returns when to look again
    ///
    /// This comes last before the thread waits
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let n = self.folded.len();
        self.folded.retain(|(_, t)| now < *t);
        if std::mem::take(&mut self.due) || self.folded.len() != n {
            // The compositor sends the glass as soon as the thread looks for messages
            let _ = unsafe { PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE) };
            self.commit();
        }
        self.folded.iter().map(|f| f.1).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_follow_the_spring() {
        let t0 = Instant::now();
        for (omega, zeta) in [(22.0, 0.72), (34.0, 1.0), (55.0, 1.0)] {
            let spring = Some(Spring::new(omega, zeta));
            let mut a = Animated::new(100.0);
            a.go(t0, 700.0, spring);
            // Another goal on the way: place and speed carry over
            let t1 = t0 + Duration::from_millis(40);
            a.go(t1, 368.0, spring);
            let (way, end) = pieces(|t| a.at(t), t1, a.left(t1, NEAR));
            for ms in 0..(end * 1000.0) as u64 {
                let t = ms as f32 / 1000.0;
                let (from, [x, v, q, w]) = *way.iter().rev().find(|p| p.0 <= t).unwrap();
                let s = t - from;
                assert!((x + s * (v + s * (q + s * w)) - a.value(t1 + Duration::from_millis(ms))).abs() < 1.0, "{omega} {zeta} after {ms} ms");
            }
            assert!((a.value(t1 + Duration::from_secs_f32(end)) - 368.0).abs() <= NEAR);
        }
    }

    #[test]
    fn what_rests_has_no_way_to_go() {
        let now = Instant::now();
        let way = |m: &Mover| pieces(|t| m.now.at(t), now, m.left(now)).0.len();
        let mut m = Mover::new(5.0, NEAR);
        assert_eq!(way(&m), 0);
        assert!(!m.send(5.0, Some(Spring::new(20.0, 1.0)), now), "it is there");
        assert!(m.send(9.0, None, now) && way(&m) == 0, "without a spring it is there at once");
        assert!(m.send(50.0, Some(Spring::new(20.0, 1.0)), now) && way(&m) > 0);
    }

    #[test]
    fn a_hand_from_right_to_left_is_the_same_the_other_way_round() {
        let card = |x: f32| Card { win: x as isize, at: rect(x, 15.0, 264.0, 216.0), shot: rect(6.0, 6.0, 252.0, 157.5), face: 0, chosen: x == 15.0 };
        let hand = Hand { cards: [15.0, 283.0].map(card).into(), round: 13.0, ring: Some((card(15.0).at, 19.0)) };
        let other = hand.clone().mirrored(700.0);
        assert_eq!((other.cards[0].at.x, other.cards[1].at.x), (421.0, 153.0));
        assert_eq!(other.ring.unwrap().0, other.cards[0].at);
        assert_eq!(other.mirrored(700.0), hand);
    }

    #[test]
    fn cards_that_wait_fit_into_the_window() {
        let card = |x: f32, y: f32| Card { win: 1, at: rect(x, y, 264.0, 216.0), shot: rect(6.0, 6.0, 252.0, 157.5), face: 0, chosen: false };
        let hand = Hand { cards: [card(15.0, 15.0), card(283.0, 15.0), card(15.0, 235.0)].into(), ..Default::default() };
        for (w, h) in [(1920.0, 147.0), (147.0, 1280.0), (300.0, 200.0)] {
            let k = hand.within((w, h));
            assert!(k < 1.0 && hand.cards.iter().all(|c| c.at.right() * k <= w + 0.01 && c.at.bottom() * k <= h + 0.01));
        }
        assert_eq!(hand.within((1920.0, 1280.0)), 1.0);
    }

    #[test]
    fn equal_cards_are_equal_in_pixels() {
        let card = |x: f32| Card { win: 1, at: rect(x, 15.0, 264.0, 216.0), shot: rect(6.0, 6.0, 252.0, 157.5), face: 0, chosen: false };
        let hand = Hand { cards: (0..5).map(|i| card(15.0 + 268.0 * i as f32)).collect(), round: 13.0, ring: Some((card(15.0).at, 19.0)) };
        for k in [0.88, 1.1, 1.32, 1.75, 2.0] {
            let h = hand.scaled(k);
            assert!(h.cards.iter().all(|c| (c.at.w, c.at.h, c.shot) == (h.cards[0].at.w, h.cards[0].at.h, h.cards[0].shot)), "{k}");
            assert_eq!(h.ring.unwrap().0, h.cards[0].at, "{k}");
        }
    }
}
