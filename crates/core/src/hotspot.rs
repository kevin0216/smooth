//! the mobile hotspot: this computer shares its connection with others over Wi-Fi
use std::fmt;
use std::net::IpAddr;

/// what stands in its way
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    /// there is no connection to share
    Offline,
    WifiOff,
    MobileOff,
    /// the provider of the mobile network does not allow it
    Provider,
    /// whoever looks after this computer does not allow it
    Policy,
    /// this computer is not able to
    Hardware,
    Unknown,
}

/// where it sends
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Band {
    /// wherever Windows likes to
    #[default]
    Auto,
    /// 2.4 GHz, which every device knows
    Two,
    /// 5 GHz
    Five,
    /// 6 GHz
    Six,
}

/// how others get in
#[derive(Clone, Default, PartialEq)]
pub struct Access {
    pub name: String,
    pub password: String,
    pub band: Band,
}
impl fmt::Debug for Access {
    /// the password is not for everybody
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Access")
    }
}
impl Access {
    /// what Wi-Fi does not allow about them (None: nothing)
    pub fn flaw(&self) -> Option<Flaw> {
        let plain = self.password.bytes().all(|b| (b' '..=b'~').contains(&b));
        match (self.name.len(), self.password.len()) {
            _ if self.name.trim().is_empty() => Some(Flaw::NoName),
            (33.., _) => Some(Flaw::LongName),
            (_, 8..=63) if plain => None,
            _ => Some(Flaw::Password),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flaw {
    NoName,
    /// more than 32 bytes
    LongName,
    /// not 8 to 63 letters, numbers and signs of ASCII
    Password,
}

/// a device that uses the connection
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guest {
    /// what it calls itself (empty: it does not say)
    pub name: String,
    /// of its Wi-Fi
    pub address: String,
}
impl Guest {
    /// `names`: all Windows has for it, IP addresses among them
    pub fn new(address: &str, names: &[String]) -> Guest {
        let name = names.iter().find(|n| !n.is_empty() && n.parse::<IpAddr>().is_err());
        // Windows is the name server of such a network and hangs this on every name
        let name = name.map(|n| n.strip_suffix(".mshome.net").unwrap_or(n)).unwrap_or_default();
        Guest { name: name.into(), address: address.into() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hotspot {
    pub on: bool,
    /// it is just being switched on or off
    pub busy: bool,
    /// why it cannot be switched on
    pub barred: Option<Obstacle>,
    /// why a change has not worked, told once
    pub failed: Option<Obstacle>,
    pub access: Access,
    /// only devices that know WPA3 get in
    pub wpa3: bool,
    /// the choice this computer has
    pub bands: Vec<Band>,
    pub guests: Vec<Guest>,
    /// how many of them there can be
    pub room: u32,
}
impl Hotspot {
    /// what a phone reads from a code to get in (None: there is nothing to get into)
    pub fn invitation(&self) -> Option<String> {
        // As phones write it for a hotspot of their own
        let kind = if self.wpa3 { "SAE" } else { "WPA" };
        let part = |s: &str| s.chars().flat_map(|c| r#"\;,:""#.contains(c).then_some('\\').into_iter().chain([c])).collect::<String>();
        let a = &self.access;
        (self.on && a.flaw().is_none()).then(|| format!("WIFI:T:{kind};S:{};P:{};;", part(&a.name), part(&a.password)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_passwords_wifi_does_not_allow() {
        let flaw = |name: &str, password: &str| Access { name: name.into(), password: password.into(), band: Band::Auto }.flaw();
        for good in ["12345678", "with a space", &"~".repeat(63)] {
            assert_eq!(flaw("Boat", good), None, "{good}");
        }
        for bad in ["", "1234567", &"a".repeat(64), "pässwörter", "tab\tinside"] {
            assert_eq!(flaw("Boat", bad), Some(Flaw::Password), "{bad}");
        }
        assert_eq!((flaw("", "12345678"), flaw("  ", "12345678")), (Some(Flaw::NoName), Some(Flaw::NoName)));
        assert_eq!((flaw(&"n".repeat(32), "12345678"), flaw(&"n".repeat(33), "12345678")), (None, Some(Flaw::LongName)));
        assert_eq!((flaw("ボートの電波です", "12345678"), flaw("ボートの電波です、どうぞ", "12345678")), (None, Some(Flaw::LongName)), "bytes count, not letters");
    }

    #[test]
    fn guests_go_by_their_names() {
        let guest = |names: &[&str]| Guest::new("AA-BB", &names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).name;
        assert_eq!(guest(&["192.168.137.23", "Annas-Phone.mshome.net"]), "Annas-Phone");
        assert_eq!(guest(&["fe80::1", "", "tablet"]), "tablet");
        assert_eq!(guest(&["192.168.137.23"]), "", "an address is no name");
        assert_eq!(guest(&[]), "");
    }

    #[test]
    fn a_code_lets_phones_in() {
        let access = |name: &str, password: &str| Access { name: name.into(), password: password.into(), band: Band::Auto };
        let open = |name: &str, password: &str| Hotspot { on: true, access: access(name, password), ..Default::default() };
        assert_eq!(open("Boat", "red-boat").invitation().unwrap(), "WIFI:T:WPA;S:Boat;P:red-boat;;");
        assert_eq!(open(r#"a;b,c:d"e\f"#, "12:34;56").invitation().unwrap(), r#"WIFI:T:WPA;S:a\;b\,c\:d\"e\\f;P:12\:34\;56;;"#);
        assert_eq!(Hotspot { wpa3: true, ..open("電波", "red-boat") }.invitation().unwrap(), "WIFI:T:SAE;S:電波;P:red-boat;;");
        assert_eq!(Hotspot { on: false, ..open("Boat", "red-boat") }.invitation(), None, "nobody finds it");
        assert_eq!(open("", "").invitation(), None, "Windows has not told");
        let longest = open(&";".repeat(32), &":".repeat(63)).invitation().unwrap();
        assert!(crate::qr::Code::new(&longest).is_some());
    }

    #[test]
    fn the_password_stays_out_of_reports() {
        let access = Access { name: "Boat".into(), password: "very secret".into(), band: Band::Five };
        assert!(!format!("{:?}", Hotspot { access, ..Default::default() }).contains("secret"));
    }
}
