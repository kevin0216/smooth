//! messages for one place, which take turns
use std::time::{Duration, Instant};

/// how long one stays at least while others wait
const GLANCE: Duration = Duration::from_millis(2500);

/// when a message begins and ends
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    from: Instant,
    /// how long it stays if nothing comes after it
    time: Duration,
    pub until: Instant,
}
impl Turn {
    pub fn new(time: Duration, now: Instant) -> Turn {
        Turn { from: now, time, until: now + time }
    }
}

/// one after the other, the first of them now
pub fn line_up<'a>(turns: impl DoubleEndedIterator<Item = &'a mut Turn>, now: Instant) {
    let mut free = None;
    let mut turns = turns.peekable();
    while let Some(t) = turns.next() {
        t.from = free.unwrap_or(t.from.min(now));
        let time = if turns.peek().is_some() { t.time.min(GLANCE) } else { t.time };
        t.until = (t.from + time).max(now);
        free = Some(t.until);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_millis;
    /// when each of them ends, in ms after `from`
    fn ends(v: &[Turn], from: Instant) -> Vec<u128> {
        v.iter().map(|t| t.until.duration_since(from).as_millis()).collect()
    }

    #[test]
    fn a_message_that_comes_next_lets_the_last_one_be_read() {
        let from = Instant::now();
        let mut v = vec![Turn::new(S(6000), from)];
        line_up(v.iter_mut(), from);
        assert_eq!(ends(&v, from), [6000]);
        for (at, all) in [(1000, vec![2500, 8500]), (1200, vec![2500, 5000, 11000])] {
            let now = from + S(at);
            v.push(Turn::new(S(6000), now));
            line_up(v.iter_mut(), now);
            assert_eq!(ends(&v, from), all);
        }
    }
    #[test]
    fn who_has_been_there_long_enough_goes_at_once() {
        let from = Instant::now();
        let mut v = vec![Turn::new(S(6000), from), Turn::new(S(6000), from + S(4000))];
        line_up(v.iter_mut(), from + S(4000));
        assert_eq!(ends(&v, from), [4000, 10000]);
    }
    #[test]
    fn the_next_one_comes_when_the_first_is_sent_away() {
        let from = Instant::now();
        let mut v: Vec<_> = (0..3).map(|_| Turn::new(S(6000), from)).collect();
        line_up(v.iter_mut(), from);
        assert_eq!(ends(&v, from), [2500, 5000, 11000]);
        v.remove(0);
        line_up(v.iter_mut(), from + S(500));
        assert_eq!(ends(&v, from), [3000, 9000]);
    }
}
