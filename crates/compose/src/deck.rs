//! cards of the window switcher: live pictures, what is painted on them, and the frame around the chosen one
//!
//! The window manager draws live pictures above everything else of ours. So it also gets what belongs on top of
//! them, and moves all of it on the same springs as the glass below.
use crate::gfx::Gfx;
use crate::painter::Painter;
use crate::thumbs::{shared, Pic, Thumbs, Tree};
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

/// how much is left of the cards that are not chosen
pub const DIM: f32 = 0.7;
/// how much of a window may be cut off to fill the place of its picture
const CUT: f32 = 0.25;
/// how much later the glass sets out than what is handed over here in the same frame
const LATE: Duration = Duration::from_millis(12);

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
}

/// how to paint what belongs to the cards
pub struct Look<'a> {
    pub scale: f32,
    pub motion: Motion,
    pub ring: Color,
    /// paints a card, given its number and whether its window has a picture
    pub face: &'a dyn Fn(&mut Painter, usize, bool),
}

static BROKEN: AtomicBool = AtomicBool::new(false);
/// Whether the window manager takes cards; without it they are painted like everything else, below the pictures
pub fn works() -> bool {
    shared().is_some() && !BROKEN.load(Relaxed)
}

/// piece of a movement: when it begins, and the cubic from there
type Piece = (f32, [f32; 4]);
const STEP: f32 = 0.016;

/// The rest of the way of a value on its spring, in pieces that meet at the right places and speeds, and when it ends
fn pieces(a: &Animated, now: Instant, near: f32, map: (f32, f32)) -> (Vec<Piece>, f32) {
    let n = (a.left(now, near).as_secs_f32() / STEP).ceil() as usize;
    let at = |i: usize| {
        let (x, v) = a.at(now + Duration::from_secs_f32(i as f32 * STEP));
        (map.0 + map.1 * x, map.1 * v)
    };
    let piece = |i: usize| {
        let ((x0, v0), (x1, v1)) = (at(i), at(i + 1));
        let mean = (x1 - x0) / STEP;
        (i as f32 * STEP, [x0, v0, (3.0 * mean - 2.0 * v0 - v1) / STEP, (v0 + v1 - 2.0 * mean) / (STEP * STEP)])
    };
    ((0..n).map(piece).collect(), n as f32 * STEP)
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
    /// When to set out for `to` with the glass. Cards that are ahead of it stay on it where it shrinks. Where it grows
    /// they have to wait
    fn start(&self, to: f32, now: Instant) -> Instant {
        if to > self.goal() && self.now.settled(now) {
            now + LATE
        } else {
            now
        }
    }
    /// Let something follow it: `map.0` + `map.1` times the number, as a movement, or as a value once it rests
    fn tell(&self, dev: &IDCompositionDesktopDevice, now: Instant, map: (f32, f32), go: impl FnOnce(&IDCompositionAnimation) -> Result<()>, put: impl FnOnce(f32) -> Result<()>) -> Result<()> {
        let end = map.0 + map.1 * self.goal();
        let (way, over) = pieces(&self.now, now, self.near, map);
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
}
const SAME: (f32, f32) = (0.0, 1.0);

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
            // As one picture, or things would shine through each other
            v.SetOpacityMode(DCOMPOSITION_OPACITY_MODE_LAYER)?;
            Ok(Light { fx, level: Mover::new(level, 0.004) })
        }
    }
    fn go(&mut self, dev: &IDCompositionDesktopDevice, to: f32, on: Option<Spring>, now: Instant) -> Result<()> {
        if !self.level.send(to, on, now) {
            return Ok(());
        }
        let fx = &self.fx;
        self.level.tell(dev, now, SAME, |a| unsafe { fx.SetOpacity(a) }, |v| unsafe { fx.SetOpacity2(v) })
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
    /// corner of the page, which keeps to the left edge of the glass
    root: IDCompositionVisual2,
    light: Light,
    /// shows as much of the page as there is glass
    pane: IDCompositionVisual2,
    clip: IDCompositionRectangleClip,
    bed: IDCompositionVisual2,
    x: Mover,
    w: Mover,
    h: Mover,
    /// where the glass comes to rest, and whether it is the lower edge that stays
    glass: Rect,
    up: bool,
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
        let dc: ID2D1DeviceContext = s.BeginDraw(None, &mut at)?;
        gfx.draw(&dc, at, scale, (w / scale, h / scale), draw);
        s.EndDraw()?;
        Ok(s)
    }
}

impl Deck {
    /// Still rolled up, at the edge that stays
    fn new(t: &Tree, glass: Rect, up: bool) -> Result<Deck> {
        unsafe {
            let (root, pane, bed) = (t.dev.CreateVisual()?, t.dev.CreateVisual()?, t.dev.CreateVisual()?);
            let clip = t.dev.CreateRectangleClip()?;
            let edge = if up { glass.h } else { 0.0 };
            clip.SetLeft2(0.0)?;
            clip.SetRight2(glass.w)?;
            clip.SetTop2(edge)?;
            clip.SetBottom2(edge)?;
            pane.SetClip(&clip)?;
            pane.AddVisual(&bed, false, None)?;
            root.AddVisual(&pane, false, None)?;
            place(&root, glass.x, glass.y)?;
            let light = Light::new(&t.dev, &root, 0.0)?;
            t.host.AddVisual(&root, false, None)?;
            let [x, w, h] = [glass.x, glass.w, 0.0].map(|v| Mover::new(v, 0.25));
            Ok(Deck { host: t.host.clone(), root, light, pane, clip, bed, x, w, h, glass, up, hand: Hand::default(), cards: vec![], ring: None })
        }
    }

    /// Stay on the glass on its way to `to`
    fn follow(&mut self, t: &Tree, to: Rect, on: Option<Spring>, now: Instant) -> Result<()> {
        let (root, clip) = (&self.root, &self.clip);
        let (wide, high) = (self.w.start(to.w, now), self.h.start(to.h, now));
        if self.x.send(to.x, on, wide) {
            self.x.tell(&t.dev, now, SAME, |a| unsafe { root.SetOffsetX(a) }, |v| unsafe { root.SetOffsetX2(v) })?;
        }
        if self.w.send(to.w, on, wide) {
            self.w.tell(&t.dev, now, SAME, |a| unsafe { clip.SetRight(a) }, |v| unsafe { clip.SetRight2(v) })?;
        }
        // The page is in its place at once, whatever its height
        unsafe { root.SetOffsetY2(to.y)? };
        self.glass = to;
        if self.h.send(to.h, on, high) {
            self.open(t, now)?;
        }
        Ok(())
    }
    /// Show as much of the height as there is glass
    fn open(&self, t: &Tree, now: Instant) -> Result<()> {
        let clip = &self.clip;
        if self.up {
            unsafe { clip.SetBottom2(self.glass.h)? };
            self.h.tell(&t.dev, now, (self.glass.h, -1.0), |a| unsafe { clip.SetTop(a) }, |v| unsafe { clip.SetTop2(v) })
        } else {
            self.h.tell(&t.dev, now, SAME, |a| unsafe { clip.SetBottom(a) }, |v| unsafe { clip.SetBottom2(v) })
        }
    }

    fn lay(&mut self, t: &Tree, win: HWND, gfx: &Gfx, hand: &Hand, look: &Look, now: Instant) -> Result<()> {
        let mut old = std::mem::take(&mut self.cards);
        for (i, c) in hand.cards.iter().enumerate() {
            let level = if c.chosen { 1.0 } else { DIM };
            // Starting over makes a picture blink, so the ones that stay are kept
            let same = |l: &Laid| l.card.win == c.win && (l.card.at.w, l.card.at.h) == (c.at.w, c.at.h);
            let kept = old.iter().position(same).map(|k| old.swap_remove(k));
            let fresh = kept.is_none();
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
            l.light.go(&t.dev, level, look.motion.feedback(), now)?;
            l.shot.go(&t.dev, 1.0, look.motion.feedback(), now)?;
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
        Ok(())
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
        let (v, on) = (&f.v, look.motion.stride());
        if f.x.send(r.x, on, now) {
            f.x.tell(&t.dev, now, SAME, |a| unsafe { v.SetOffsetX(a) }, |x| unsafe { v.SetOffsetX2(x) })?;
        }
        if f.y.send(r.y, on, now) {
            f.y.tell(&t.dev, now, SAME, |a| unsafe { v.SetOffsetY(a) }, |y| unsafe { v.SetOffsetY2(y) })?;
        }
        Ok(())
    }

    /// Roll up again, with everything on it fading ahead of that. Returns how long that takes
    fn fold(&mut self, t: &Tree, motion: Motion, now: Instant) -> Result<Duration> {
        self.h.send(0.0, motion.unroll(), now);
        self.open(t, now)?;
        self.light.go(&t.dev, 0.0, motion.fade(), now)?;
        Ok(self.light.level.now.left(now, self.light.level.near))
    }
}

impl Thumbs {
    /// Show these cards on the glass that is or comes to rest at `glass`, or bring them to their new places
    ///
    /// New ones roll out together with the glass, away from its lower edge if `up`. False if the window manager does not take
    /// them; then nothing is shown
    pub fn deal(&mut self, glass: Rect, up: bool, hand: &Hand, look: &Look) -> bool {
        // A lost device gets a second chance with a new one
        for _ in 0..2 {
            if !self.healthy() {
                self.recover();
            }
            if self.deck.as_ref().is_some_and(|d| (d.glass, d.up) == (glass, up) && d.hand == *hand) {
                return true;
            }
            // What hangs from the other edge now comes from there
            let old = self.deck.take().filter(|d| d.up == up);
            let (win, gfx, now) = (self.win, self.gfx.clone(), Instant::now());
            let deal = |t: &Tree| -> Result<Deck> {
                let mut d = match old {
                    Some(d) => d,
                    None => Deck::new(t, glass, up)?,
                };
                d.lay(t, win, &gfx, hand, look, now)?;
                // New cards take their time, so they go ahead, and only the movement is left to be handed over with the glass
                unsafe { t.dev.Commit()? };
                let now = Instant::now();
                d.follow(t, glass, look.motion.unroll(), now)?;
                d.light.go(&t.dev, 1.0, look.motion.fade(), now)?;
                Ok(d)
            };
            self.deck = self.tree().and_then(|t| deal(t).ok());
            self.due = self.deck.is_some();
            if self.due {
                return true;
            }
            self.recover();
        }
        BROKEN.store(true, Relaxed);
        false
    }
    /// Take the cards away together with their glass
    pub fn fold(&mut self, motion: Motion) {
        let (Some(mut d), now) = (self.deck.take(), Instant::now()) else { return };
        self.due = true;
        if let Some(time) = self.tree.as_ref().and_then(|t| d.fold(t, motion, now).ok()).filter(|t| !t.is_zero()) {
            self.folded.push((d, now + time));
        }
    }
    /// Hand over what has changed, and finish what is on its way out. Returns when to look again
    ///
    /// This comes last before the thread waits, and after the glass, so that both go into the same frame
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let n = self.folded.len();
        self.folded.retain(|(_, t)| now < *t);
        if std::mem::take(&mut self.due) || self.folded.len() != n {
            // The compositor sends the glass as soon as the thread looks for messages. Cards sent before it would be ahead of it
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
            for map in [SAME, (900.0, -1.0)] {
                let (way, end) = pieces(&a, t1, 0.25, map);
                for ms in 0..(end * 1000.0) as u64 {
                    let t = ms as f32 / 1000.0;
                    let (from, [x, v, q, w]) = *way.iter().rev().find(|p| p.0 <= t).unwrap();
                    let s = t - from;
                    let real = map.0 + map.1 * a.value(t1 + Duration::from_millis(ms));
                    assert!((x + s * (v + s * (q + s * w)) - real).abs() < 1.0, "{omega} {zeta} after {ms} ms");
                }
                assert!((a.value(t1 + Duration::from_secs_f32(end)) - 368.0).abs() <= 0.25);
            }
        }
    }

    #[test]
    fn cards_wait_for_glass_that_grows() {
        let now = Instant::now();
        let (spring, ms) = (Some(Spring::new(34.0, 1.0)), Duration::from_millis);
        let mut m = Mover::new(300.0, 0.25);
        assert_eq!(m.start(200.0, now), now, "they are on it all the same");
        assert_eq!(m.start(400.0, now), now + LATE);
        m.send(400.0, spring, now + LATE);
        let (way, end) = pieces(&m.now, now, m.near, SAME);
        let ([x, v, q, w], s) = (way[0].1, LATE.as_secs_f32());
        assert!((x + s * (v + s * (q + s * w)) - 300.0).abs() < 0.5, "they stay until then");
        assert!((m.now.value(now + Duration::from_secs_f32(end)) - 400.0).abs() <= 0.25);
        assert_eq!(m.start(500.0, now + ms(50)), now + ms(50), "what is on its way does not stop");
    }

    #[test]
    fn what_rests_has_no_way_to_go() {
        let now = Instant::now();
        let way = |m: &Mover| pieces(&m.now, now, m.near, SAME).0.len();
        let mut m = Mover::new(5.0, 0.25);
        assert_eq!(way(&m), 0);
        assert!(!m.send(5.0, Some(Spring::new(20.0, 1.0)), now), "it is there");
        assert!(m.send(9.0, None, now) && way(&m) == 0, "without a spring it is there at once");
        assert!(m.send(50.0, Some(Spring::new(20.0, 1.0)), now) && way(&m) > 0);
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
