//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use crate::deck::Deck;
use crate::gfx::Gfx;
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::rc::Rc;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
pub(crate) fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

pub(crate) struct Tree {
    pub dev: IDCompositionDesktopDevice,
    pub host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND, gfx: &Gfx) -> Option<Tree> {
        unsafe {
            (|| -> Result<Tree> {
                let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(&gfx.device())?;
                let _target = dev.CreateTargetForHwnd(win, true)?;
                let host = dev.CreateVisual()?;
                _target.SetRoot(&host)?;
                Ok(Tree { dev, host, _target })
            })()
            .ok()
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            match self.dev.cast::<IDCompositionDevice>() {
                Ok(d) => d.CheckDeviceState().is_ok_and(|ok| ok.as_bool()),
                Err(_) => true,
            }
        }
    }
}

pub struct Thumbs {
    pub(crate) win: HWND,
    pub(crate) gfx: Rc<Gfx>,
    pub(crate) tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list applied on the current tree, including windows DWM refused to register.
    wanted: Vec<(isize, Rect)>,
    /// cards of the window switcher, and those on their way out
    pub(crate) deck: Option<Deck>,
    pub(crate) folded: Vec<(Deck, Instant)>,
    /// whether something about them is still to be handed over
    pub(crate) due: bool,
}

pub(crate) struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    id: isize,
    /// Only with rounded corners: what it is on, and its own.
    page: Option<[IDCompositionVisual2; 2]>,
}

#[derive(Debug, PartialEq)]
enum Recovery {
    /// Committed cleanly, or nothing needed DirectComposition.
    Done,
    /// Device failed on first try: drop it, build a fresh one, and try rounded thumbnails again.
    Rebuild,
    /// Still failing after a rebuild: drop it and fall back to plain DWM thumbnails.
    Plain,
}

fn after_commit(ok: bool, rebuilt: bool) -> Recovery {
    if ok {
        Recovery::Done
    } else if !rebuilt {
        Recovery::Rebuild
    } else {
        Recovery::Plain
    }
}

fn settled(tree_valid: bool, wanted: &[(isize, Rect)], list: &[(isize, Rect)]) -> bool {
    tree_valid && wanted == list
}

impl Thumbs {
    pub fn new(win: isize, gfx: &Rc<Gfx>) -> Thumbs {
        Thumbs { win: HWND(win as _), gfx: gfx.clone(), tree: None, shown: vec![], wanted: vec![], deck: None, folded: vec![], due: false }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    pub(crate) fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win, &self.gfx);
        }
        self.tree.as_ref()
    }
    /// Whether this exact list has already been applied on a healthy device.
    pub fn shows(&self, list: &[(isize, Rect)]) -> bool {
        settled(self.healthy(), &self.wanted, list)
    }
    /// Drop the composition device so the next preview builds a fresh one after a display or DWM reset.
    pub fn recover(&mut self) {
        self.clear();
        self.deck = None;
        self.folded.clear();
        self.tree = None;
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list {
            return;
        }
        self.apply(list, radius, true);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius, rounded),
            };
            self.shown.extend(pic);
        }
    }
    /// Whether any of these windows is on show.
    pub fn any(&self, list: &[(isize, Rect)]) -> bool {
        self.shown.iter().any(|p| list.iter().any(|l| l.0 == p.source))
    }
    pub fn clear(&mut self) {
        self.wanted.clear();
        if self.shown.is_empty() {
            if !self.healthy() {
                self.tree = None;
            }
            return;
        }
        self.shown.clear();
        self.commit();
    }
    pub(crate) fn commit(&mut self) {
        if self.tree.as_ref().is_some_and(|t| !t.valid() || unsafe { t.dev.Commit() }.is_err()) {
            self.recover();
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool) -> Option<Pic> {
        let win = self.win;
        let round = rounded.then(|| self.tree()).flatten().and_then(|t| Pic::round(t, &t.host, win, src, at, radius, 0.0));
        round.or_else(|| {
            let p = Pic::plain(win, src, at, 0.0)?.0;
            p.put();
            Some(p)
        })
    }
}

impl Drop for Pic {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
            if let Some([on, v]) = &self.page {
                let _ = on.RemoveVisual(v);
            }
        }
    }
}

/// Scale of a window of this size at a place, and how much of it can be seen there. It fills the place if that cuts off
/// no more than the share `cut` of it, on the right or at the bottom, and is never enlarged
fn fit((w, h): (f32, f32), at: Rect, cut: f32) -> (f32, (f32, f32)) {
    let (x, y) = (at.w / w, at.h / h);
    let k = (x.min(y) / (1.0 - cut)).min(x.max(y)).min(1.0);
    (k, (w.min(at.w / k), h.min(at.h / k)))
}

impl Pic {
    /// Not on show yet. Also says how large the window is, and its scale; none if it has no picture
    fn plain(win: HWND, src: isize, at: Rect, cut: f32) -> Option<(Pic, SIZE, f32)> {
        unsafe {
            let id = DwmRegisterThumbnail(win, HWND(src as _)).ok()?;
            let size = DwmQueryThumbnailSourceSize(id).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(id);
                return None;
            }
            let (k, seen) = fit((size.cx as f32, size.cy as f32), at, cut);
            let q = at.center((seen.0 * k).round().max(1.0), (seen.1 * k).round().max(1.0));
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            Some((Pic { source: src, at, fills: q, id, page: None }, size, k))
        }
    }
    /// With rounded corners, on something of ours. To fill its place it may lose the share `cut` of the window
    pub(crate) fn round(t: &Tree, on: &IDCompositionVisual2, win: HWND, src: isize, at: Rect, radius: f32, cut: f32) -> Option<Pic> {
        const ENABLE_3D: u32 = 0x400_0000;
        let f = shared()?;
        let (p, size, k) = Pic::plain(win, src, at, cut)?;
        let small = |v: i32| (v as f32 * k).round().max(1.0) as i32;
        // Windows makes it small. Shrunk by the compositor, text loses whole rows of pixels.
        let how = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
            rcDestination: RECT { left: 0, top: 0, right: small(size.cx), bottom: small(size.cy) },
            rcSource: RECT { left: 0, top: 0, right: size.cx, bottom: size.cy },
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        unsafe {
            let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
            if f(win, HWND(src as _), 2, &how, t.dev.as_raw(), &mut v, &mut id).is_err() || v.is_null() {
                return None;
            }
            let v = IUnknown::from_raw(v);
            match place(t, on, &v, p.fills, radius) {
                Ok(page) => Some(Pic { source: src, at, fills: p.fills, id, page: Some([on.clone(), page]) }),
                Err(_) => {
                    let _ = DwmUnregisterThumbnail(id);
                    None
                }
            }
        }
    }
    fn moved(mut self, at: Rect) -> Pic {
        let q = at.center(self.fills.w, self.fills.h);
        // Between two pixels it would be blurred.
        self.fills = rect(q.x.round(), q.y.round(), q.w, q.h);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some([_, v]) => v.SetTransform2(&Matrix3x2::translation(q.x, q.y)),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

/// Give all four corners this radius
pub(crate) fn round(clip: &IDCompositionRectangleClip, q: f32) -> Result<()> {
    unsafe {
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)
    }
}

fn place(t: &Tree, on: &IDCompositionVisual2, v: &IUnknown, at: Rect, radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(at.w)?;
        clip.SetBottom2(at.h)?;
        round(&clip, radius)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2::translation(at.x, at.y))?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        on.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
    }

    #[test]
    fn a_picture_fills_its_place_unless_too_much_is_lost() {
        let at = rect(0.0, 0.0, 320.0, 200.0);
        let shown = |w: f32, h: f32, cut: f32| {
            let (k, seen) = fit((w, h), at, cut);
            ((seen.0 * k).round(), (seen.1 * k).round(), (100.0 * seen.0 * seen.1 / (w * h)).round())
        };
        // Without cutting, the longer side decides
        assert_eq!([shown(1920.0, 1200.0, 0.0), shown(1000.0, 1000.0, 0.0), shown(3000.0, 1000.0, 0.0)], [(320.0, 200.0, 100.0), (200.0, 200.0, 100.0), (320.0, 107.0, 100.0)]);
        // A little less of the window, and nothing is left free
        assert_eq!([shown(1920.0, 1140.0, 0.25), shown(1200.0, 900.0, 0.25), shown(2000.0, 1000.0, 0.25)], [(320.0, 200.0, 95.0), (320.0, 200.0, 83.0), (320.0, 200.0, 80.0)]);
        // Of a tall or a very wide one most stays
        assert_eq!([shown(960.0, 1200.0, 0.25), shown(3600.0, 1000.0, 0.25)], [(213.0, 200.0, 75.0), (320.0, 119.0, 75.0)]);
        // And a small one is not enlarged
        assert_eq!([shown(200.0, 100.0, 0.25), shown(300.0, 220.0, 0.25)], [(200.0, 100.0, 100.0), (300.0, 200.0, 91.0)]);
    }

    #[test]
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
