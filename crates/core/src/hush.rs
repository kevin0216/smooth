//! One switch that puts several things out at once, and knows which of them were out before.

/// Whether all of them are out; `None` when there are none. Each has its name, and whether it is out.
pub fn out(all: &[(String, bool)]) -> Option<bool> {
    (!all.is_empty()).then(|| all.iter().all(|x| x.1))
}

/// The ones that we put out: those that were out before stay so.
#[derive(Default)]
pub struct Hush(Vec<String>);
impl Hush {
    /// The ones to switch now.
    pub fn set(&mut self, all: &[(String, bool)], quiet: bool) -> Vec<String> {
        let other: Vec<String> = all.iter().filter(|x| x.1 != quiet).map(|x| x.0.clone()).collect();
        if quiet {
            self.0.extend(other.iter().cloned());
            return other;
        }
        let ours = std::mem::take(&mut self.0);
        let back: Vec<String> = other.iter().filter(|x| ours.contains(x)).cloned().collect();
        // Put out by somebody else: then all of them are meant. If our devices are
        // gone or already restored, leave those that were out before us alone.
        if ours.is_empty() {
            other
        } else {
            back
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(v: &[(&str, bool)]) -> Vec<(String, bool)> {
        v.iter().map(|(n, m)| (n.to_string(), *m)).collect()
    }
    #[test]
    fn quiet_only_when_none_is_left() {
        assert_eq!(out(&[]), None);
        assert_eq!(out(&all(&[("a", true), ("b", false)])), Some(false));
        assert_eq!(out(&all(&[("a", true), ("b", true)])), Some(true));
    }
    #[test]
    fn unplugging_a_device_does_not_restore_devices_that_were_already_out() {
        let mut h = Hush::default();
        assert_eq!(h.set(&all(&[("usb microphone", false), ("built-in microphone", true)]), true), ["usb microphone"]);
        // The USB microphone was disconnected; the built-in one was muted before us.
        assert!(h.set(&all(&[("built-in microphone", true)]), false).is_empty());
        // Without a preceding mute of our own, a later unmute still acts normally.
        assert_eq!(h.set(&all(&[("built-in microphone", true)]), false), ["built-in microphone"]);
    }

    #[test]
    fn restoring_only_our_devices_keeps_preexisting_disabled_radios_out() {
        let mut h = Hush::default();
        assert_eq!(h.set(&all(&[("Wi-Fi", false), ("Bluetooth", true)]), true), ["Wi-Fi"]);
        // Wi-Fi was turned back on manually while the general airplane setting was active.
        assert!(h.set(&all(&[("Wi-Fi", false), ("Bluetooth", true)]), false).is_empty());
    }
    #[test]
    fn what_was_out_before_stays_so() {
        let mut h = Hush::default();
        assert_eq!(h.set(&all(&[("a", false), ("b", true)]), true), ["a"]);
        // One that was plugged in since.
        assert_eq!(h.set(&all(&[("a", true), ("b", true), ("c", false)]), true), ["c"]);
        assert_eq!(h.set(&all(&[("a", true), ("b", true), ("c", true)]), false), ["a", "c"]);
        assert_eq!(h.set(&all(&[("a", true), ("b", true)]), false), ["a", "b"], "by somebody else");
    }
}
