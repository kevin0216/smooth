//! The island of the phone: what Phone Link has written on its card for the place beside Start. Everything else happens there.
use crate::app::App;
use crate::state::PhoneLink;
use crate::views::topic;
use smooth_compose::Bitmap;
use smooth_core::config::Island;
use smooth_platform::phone::Found;

impl App {
    /// Look at the card as long as somebody can see the island
    pub fn demand_phone(&mut self) {
        let has = self.has_phone();
        let on = self.visible && !self.game && has;
        if std::mem::replace(&mut self.sees_phone, on) != on {
            let _ = self.to.phone.send(on);
        }
        if !has && self.st.phone.here.is_some() {
            // There may be messages on it, which nobody needs any more
            self.st.phone = PhoneLink::default();
        }
    }
    fn has_phone(&self) -> bool {
        self.st.cfg.bar.zone(Island::Phone).is_some()
    }
    pub fn found_phone(&mut self, f: Found) {
        // The island may have left the bar meanwhile
        if self.has_phone() {
            let pictures = f.pictures.into_iter().map(|p| p.map(|p| Bitmap::new(p.w, p.h, p.bgra))).collect();
            self.st.phone = PhoneLink { here: Some(f.here), card: f.card, pictures, at: f.at };
            self.dirty |= topic::PHONE;
        }
    }
}
