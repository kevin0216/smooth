//! The card Phone Link keeps for the place beside Start. It is only read, and only while somebody wants to know.
use crate::image::{decode, Pixels};
use crate::util::{pace, safely, thread};
use crate::Post;
use smooth_core::phone::Card;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// how Windows calls the package of Phone Link
pub const FAMILY: &str = "Microsoft.YourPhone_8wekyb3d8bbwe";
const CARD: &str = r"LocalState\StartMenu\StartMenuCompanion.json";
/// how often to look, in ms
const LOOK: u64 = 2000;
/// how many bytes to read at most
const LARGE: u64 = 8 << 20;
/// how large to keep a picture
const SIDE: u32 = 256;
/// how long to wait for the rest of a card that is being written, and how often
const REST: Duration = Duration::from_millis(150);
const TRIES: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// whether Phone Link is on this computer
    pub here: bool,
    pub card: Card,
    /// the pictures on it, as far as they can be shown
    pub pictures: Vec<Option<Pixels>>,
    /// when it was written
    pub at: i64,
}

/// a thread that looks as long as somebody wants to know, and tells what is new
pub fn watch(post: Post<Found>) -> Sender<bool> {
    let (tx, rx) = channel();
    thread("phone", move || {
        let Some(home) = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Packages").join(FAMILY)) else { return };
        let mut place = None::<Place>;
        loop {
            let on = match &place {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(_) => rx.recv_timeout(pace(LOOK)),
            };
            match on {
                Ok(false) => place = None,
                Ok(true) | Err(RecvTimeoutError::Timeout) => {
                    let at = place.get_or_insert_with(|| Place { home: home.clone(), seen: None });
                    if let Some(new) = safely(|| at.look()).flatten() {
                        post(new);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    tx
}

/// changes whenever the card is written
type Stamp = (u64, SystemTime);
struct Place {
    /// where Phone Link keeps its things. Windows takes that away together with it
    home: PathBuf,
    /// whether that was there the last time, and which card
    seen: Option<(bool, Option<Stamp>)>,
}
impl Place {
    /// what is there, unless it is what was there the last time
    fn look(&mut self) -> Option<Found> {
        let file = self.home.join(CARD);
        let stamp = std::fs::metadata(&file).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
        let now = (self.home.is_dir(), stamp);
        if self.seen.replace(now) == Some(now) {
            return None;
        }
        let mut card = stamp.filter(|s| s.0 <= LARGE).and_then(|_| read(&file)).unwrap_or_default();
        let pictures = std::mem::take(&mut card.pictures).iter().map(|p| decode(p, SIDE).ok()).collect();
        let at = stamp.and_then(|s| s.1.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        Some(Found { here: now.0, card, pictures, at })
    }
}
fn read(file: &Path) -> Option<Card> {
    (0..TRIES).find_map(|n| {
        std::thread::sleep(REST * n.min(1) as u32);
        Card::read(&std::fs::read_to_string(file).ok()?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::save_png;
    use smooth_core::google::base64url;

    #[test]
    fn a_card_is_told_once() {
        let (tx, rx) = channel();
        // Pictures need a thread that Windows knows about
        thread("test", move || tx.send(safely(looks)).unwrap());
        rx.recv().unwrap().unwrap();
    }
    fn looks() {
        let home = std::env::temp_dir().join(format!("smooth-phone-{}", std::process::id()));
        let file = home.join(CARD);
        let mut place = Place { home: home.clone(), seen: None };
        assert_eq!((place.look(), place.look()), (Some(Found::default()), None), "no Phone Link");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        assert_eq!((place.look(), place.look()), (Some(Found { here: true, ..Default::default() }), None), "it has no card yet");
        let dot = Pixels { w: 2, h: 1, bgra: vec![0, 0, 255, 255, 0, 255, 0, 255] };
        save_png(&home.join("dot.png"), &dot).unwrap();
        let png = base64url(&std::fs::read(home.join("dot.png")).unwrap());
        let way = |picture: &str| format!(r#"{{"title": "a", "launchUrl": "ms-phone:a", "icon": "data:image/png;base64,{picture}"}}"#);
        let card = format!(r#"{{"$data": {{"device": {{"name": "Ada's phone", "indicators": {{}}}}, "features": [{}, {}]}}}}"#, way(&png), way("bm9uZQ"));
        std::fs::write(&file, &card).unwrap();
        let found = place.look().unwrap();
        assert_eq!((found.card.phone.as_ref().map(|p| p.name.as_str()), found.card.pictures.len()), (Some("Ada's phone"), 0));
        assert_eq!(found.pictures, [Some(dot), None], "what is no picture leaves its number behind");
        assert!((crate::util::now() - found.at).abs() < 60);
        assert_eq!(place.look(), None);
        // The rest of one that is being written comes soon, or never
        let (half, rest) = (card[..40].to_string(), card.clone());
        std::fs::write(&file, &half).unwrap();
        let late = file.clone();
        std::thread::spawn(move || {
            std::thread::sleep(REST / 2);
            std::fs::write(late, rest).unwrap();
        });
        assert!(place.look().unwrap().card.known());
        std::fs::write(&file, &half).unwrap();
        assert_eq!(place.look().map(|f| (f.here, f.card)), Some((true, Card::default())));
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(place.look(), Some(Found::default()));
    }
}
