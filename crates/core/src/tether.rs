//! the hotspot of a phone that is linked to this computer: it is off until somebody wants it, and then the phone switches it on
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    On,
    Joining,
    Joined,
    /// it was wanted, and nothing came of it
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tether {
    /// how Windows tells it from others
    pub id: u128,
    /// what the phone is called
    pub name: String,
    /// what its network is called (empty: nobody has been told yet)
    pub ssid: String,
    pub state: State,
    /// 0–5, how well the phone itself is connected (None: unknown)
    pub bars: Option<u8>,
    pub battery: Option<u8>,
}
impl Tether {
    /// what its lines are opened by, which is no name of a network
    pub fn key(&self) -> String {
        format!("phone {:032x}", self.id)
    }
}

/// how far it is, in the numbers of Windows: what sort of network it is, and its connection (None: that is not the hotspot of a phone)
pub fn state(kind: i32, link: i32) -> Option<State> {
    Some(match (kind, link) {
        (6 | 7, 2) => State::Joining,
        // With or without a way into the internet
        (6 | 7, 3..=5) => State::Joined,
        (6, _) => State::Off,
        (7, _) => State::On,
        _ => return None,
    })
}

/// the one that somebody wants, until that has come to an end
#[derive(Debug, Default)]
pub struct Wish {
    now: Option<Wanted>,
    /// whose hotspot could not be joined last time
    failed: Option<String>,
}
#[derive(Debug)]
struct Wanted {
    id: u128,
    name: String,
    since: Instant,
    begun: bool,
    /// nothing has been going on since then
    still: Option<Instant>,
}
impl Wish {
    /// how long it may take until Windows says that it has begun
    const START: Duration = Duration::from_secs(12);
    /// While the phone switches it on, the network may be gone for a moment
    const PAUSE: Duration = Duration::from_secs(5);
    /// Windows itself does not wait that long
    const LONGEST: Duration = Duration::from_secs(180);

    pub fn begin(&mut self, t: &Tether, now: Instant) {
        *self = Self { now: Some(Wanted { id: t.id, name: t.name.clone(), since: now, begun: false, still: None }), failed: None };
    }
    pub fn fail(&mut self) {
        self.failed = self.now.take().map(|w| w.name);
    }
    pub fn open(&self) -> bool {
        self.now.is_some()
    }
    /// bring what Windows says together with what somebody wants
    pub fn see(&mut self, all: &mut [Tether], now: Instant) {
        if let Some(w) = &mut self.now {
            // It may have another number once it is on
            let at = all.iter().position(|t| t.id == w.id).or_else(|| all.iter().position(|t| t.name == w.name));
            let over = match at.map(|i| all[i].state) {
                Some(State::Joined) => Some(true),
                Some(State::Joining) => {
                    (w.begun, w.still) = (true, None);
                    (now - w.since > Self::LONGEST).then_some(false)
                }
                _ => {
                    let wait = if w.begun { Self::PAUSE } else { Self::START };
                    (now - *w.still.get_or_insert(now) > wait).then_some(false)
                }
            };
            match (over, at) {
                (Some(true), _) => self.now = None,
                (Some(false), _) => self.fail(),
                (None, Some(i)) => all[i].state = State::Joining,
                (None, None) => {}
            }
        }
        let Some(t) = all.iter_mut().find(|t| self.failed.as_ref() == Some(&t.name)) else { return };
        match t.state {
            State::Off | State::On => t.state = State::Failed,
            // Somebody has got in some other way since
            _ => self.failed = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone(state: State) -> Tether {
        Tether { id: 1, name: "Anna's phone".into(), state, ..Default::default() }
    }
    /// what is shown, when Windows says this so many seconds after the start
    fn shown(w: &mut Wish, start: Instant, seconds: u64, says: State) -> State {
        let mut all = [Tether { id: 2, name: "Another phone".into(), ..Default::default() }, phone(says)];
        w.see(&mut all, start + Duration::from_secs(seconds));
        assert_eq!(all[0].state, State::Off, "that one has nothing to do with it");
        all[1].state
    }
    fn wanted(start: Instant) -> Wish {
        let mut w = Wish::default();
        w.begin(&phone(State::Off), start);
        w
    }

    #[test]
    fn windows_tells_the_hotspots_of_phones_from_other_networks() {
        assert_eq!([0, 1, 2, 4, 5, 6].map(|link| state(6, link).unwrap()), [State::Off, State::Off, State::Joining, State::Joined, State::Joined, State::Off]);
        assert_eq!([0, 2, 3, 5].map(|link| state(7, link).unwrap()), [State::On, State::Joining, State::Joined, State::Joined]);
        assert!([0, 1, 5, 8, 11].iter().all(|kind| state(*kind, 5).is_none()));
    }
    #[test]
    fn it_is_being_joined_from_the_click_on() {
        let start = Instant::now();
        let mut w = wanted(start);
        assert_eq!(shown(&mut w, start, 0, State::Off), State::Joining, "Windows has not said anything yet");
        assert_eq!(shown(&mut w, start, 3, State::Joining), State::Joining);
        assert_eq!(shown(&mut w, start, 9, State::On), State::Joining, "it has only just been switched on");
        assert_eq!(shown(&mut w, start, 11, State::Joining), State::Joining);
        assert_eq!((shown(&mut w, start, 12, State::Joined), w.open()), (State::Joined, false));
        assert_eq!(shown(&mut w, start, 99, State::On), State::On, "it was left again, which is no failure");
    }
    #[test]
    fn it_says_so_when_nothing_comes_of_it() {
        let start = Instant::now();
        let mut w = wanted(start);
        shown(&mut w, start, 1, State::Joining);
        assert_eq!(shown(&mut w, start, 30, State::Off), State::Joining);
        assert_eq!((shown(&mut w, start, 36, State::Off), w.open()), (State::Failed, false));
        assert_eq!(shown(&mut w, start, 50, State::Off), State::Failed, "until it is tried again");
        w.begin(&phone(State::Off), start);
        assert_eq!(shown(&mut w, start, 51, State::Off), State::Joining);

        let mut w = wanted(start);
        assert_eq!((shown(&mut w, start, 0, State::Off), shown(&mut w, start, 12, State::Off)), (State::Joining, State::Joining));
        assert_eq!(shown(&mut w, start, 13, State::Off), State::Failed, "Windows has never begun");
        assert_eq!(shown(&mut w, start, 14, State::Joined), State::Joined, "somebody has done it elsewhere");
        assert_eq!(shown(&mut w, start, 15, State::Off), State::Off);

        let mut w = wanted(start);
        shown(&mut w, start, 1, State::Joining);
        assert_eq!(shown(&mut w, start, 181, State::Joining), State::Joining, "that is what Windows says");
        assert!(!w.open(), "but nobody waits for it any more");
    }
    #[test]
    fn it_is_the_same_phone_with_another_number() {
        let start = Instant::now();
        let mut w = wanted(start);
        let mut all = [Tether { id: 7, ..phone(State::On) }];
        w.see(&mut all, start);
        assert_eq!(all[0].state, State::Joining);
        w.see(&mut [], start + Duration::from_secs(2));
        assert!(w.open(), "gone for a moment");
        w.see(&mut [], start + Duration::from_secs(20));
        assert!(!w.open());
    }
}
