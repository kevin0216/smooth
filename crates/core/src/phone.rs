//! The card Phone Link keeps for the place beside Start: the phone, what has happened on it, and where a click leads.
//! It is meant for Windows and nobody is promised what is on it, so whatever cannot be read is left out.
use serde_json::Value;

/// opens Phone Link; no other address on a card is followed
pub const OPEN: &str = "ms-phone:";
/// so many of a kind, at most
const MOST: usize = 8;
/// letters of a picture, at most
const LARGE: usize = 4 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub phone: Option<Phone>,
    /// without one: where it is linked
    pub begin: Vec<Way>,
    /// files with the pictures on it. Those who show one know its number
    pub pictures: Vec<Vec<u8>>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phone {
    pub name: String,
    /// where a click on it leads
    pub to: Option<String>,
    /// in percent
    pub battery: Option<u32>,
    pub charging: bool,
    /// it does without some things, so that the battery lasts longer
    pub saving: bool,
    /// over the network and by Bluetooth, as far as the card shows them
    pub links: Vec<Link>,
    /// whether one of them is up
    pub near: bool,
    /// messages, calls and what else it is there for
    pub ways: Vec<Way>,
    /// what the list below is called, and what is there when it is empty
    pub heading: String,
    pub nothing: String,
    pub recent: Vec<Recent>,
    /// its wallpaper
    pub face: Option<usize>,
}
/// A connection, in the words of the card
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub words: String,
    pub over: Over,
    pub up: bool,
    /// where something can be done about it
    pub to: Option<String>,
}
/// what a connection goes over
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Over {
    /// a network, and the card does not say which one
    #[default]
    Network,
    Bluetooth,
    /// with the sign on the card, which tells how strong it is
    Wifi(char),
    Mobile(char),
}
/// A place in Phone Link
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Way {
    pub name: String,
    pub sign: Sign,
    pub to: String,
    /// there is something new
    pub new: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recent {
    pub title: String,
    pub lines: Vec<String>,
    pub sign: Sign,
    /// that is somebody's face
    pub person: bool,
    pub to: Option<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sign {
    #[default]
    None,
    /// of Segoe Fluent Icons
    Glyph(char),
    /// numbers of the pictures for light and for dark glass
    Picture(usize, usize),
}

impl Card {
    /// `None` if this is not a whole card, perhaps because it is being written
    pub fn read(text: &str) -> Option<Card> {
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let d = &v["$data"];
        let (mut card, device) = (Card::default(), &d["device"]);
        // While a phone waits to be set up there may be a name already, but nothing is known about it
        if device["indicators"].is_object() && words(&d["setupNeededText"]).is_empty() {
            card.phone = Some(card.phone(d, device));
        } else {
            let both = [("androidButtonLabel", "androidLaunchUrl"), ("iosButtonLabel", "iosLaunchUrl"), ("buttonLabel", "launchUrl"), ("getStartedLabel", "getStartedUrl")];
            card.begin = both.iter().filter_map(|(name, to)| Some(Way { name: some(&d[*name])?, to: address(&d[*to])?, ..Default::default() })).collect();
        }
        Some(card)
    }
    /// whether anything on it could be read
    pub fn known(&self) -> bool {
        self.phone.is_some() || !self.begin.is_empty()
    }

    fn phone(&mut self, d: &Value, device: &Value) -> Phone {
        let on = &device["indicators"];
        let battery = yes(&on["showBattery"]) || yes(&on["batteryIsActionable"]);
        // A connection that is not there is grey
        let grey = |of: &str| yes(&on[format!("{of}IsSubtle")]) || matches!(on[format!("{of}Color")].as_str(), Some("attention" | "warning"));
        let link = |(of, show): &(&str, &str)| {
            let (press, to) = (yes(&on[format!("{of}IsActionable")]), address(&on[format!("{of}LaunchUrl")]));
            let over = if *of == "bluetooth" { Over::Bluetooth } else { glyph(&on[format!("{of}Icon")]).map_or(Over::Network, network) };
            (press || yes(&on[*show])).then(|| Link { words: words(&on[format!("{of}Label")]), over, up: !grey(of), to: to.filter(|_| press) })
        };
        let links: Vec<_> = [("connectivity", "showConnectivity"), ("bluetooth", "showBluetooth")].iter().filter_map(link).collect();
        let near = if links.is_empty() { !(grey("connectivity") && grey("bluetooth")) } else { links.iter().any(|l| l.up) };
        let recent = &d["recentActivities"];
        Phone {
            name: words(&device["name"]),
            to: address(&device["deviceIconLaunchUrl"]),
            battery: percent(&on["batteryPercent"]).filter(|_| battery),
            charging: glyph(&on["batteryIcon"]).is_some_and(bolt),
            saving: glyph(&on["batteryIcon"]).is_some_and(leaf),
            links,
            near,
            ways: ["features", "actions"].iter().flat_map(|of| list(&d[*of])).filter_map(|w| self.way(w)).take(MOST).collect(),
            heading: words(&recent["title"]),
            nothing: words(&recent["placeholderText"]),
            recent: list(&recent["activities"]).iter().filter_map(|r| self.recent(r)).take(MOST).collect(),
            face: self.keep(&device["wallpaper"]["wallpaperUrl"]),
        }
    }
    fn way(&mut self, v: &Value) -> Option<Way> {
        let (name, to) = (some(&v["title"])?, address(&v["launchUrl"])?);
        Some(Way { name, sign: self.sign(v), to, new: yes(&v["isBadged"]) })
    }
    fn recent(&mut self, v: &Value) -> Option<Recent> {
        let mut lines: Vec<_> = [&v["title"], &v["description"]].into_iter().filter_map(some).collect();
        lines.extend(preview(&v["preview"]).filter(|p| lines.iter().all(|l| !l.contains(p.as_str()))));
        (!lines.is_empty()).then(|| Recent { title: lines.remove(0), lines, sign: self.sign(v), person: yes(&v["isPerson"]), to: address(&v["launchUrl"]) })
    }
    /// its picture, or else its glyph
    fn sign(&mut self, v: &Value) -> Sign {
        for (light, dark) in [("imageUrl", "imageUrl"), ("imageUrlLight", "imageUrlDark"), ("lightIconUrl", "darkIconUrl"), ("icon", "icon")] {
            let (l, d) = (self.keep(&v[light]), self.keep(&v[dark]));
            if let (Some(l), Some(d)) = (l.or(d), d.or(l)) {
                return Sign::Picture(l, d);
            }
        }
        glyph(&v["glyph"]).map_or(Sign::None, Sign::Glyph)
    }
    /// the number of a picture that is written into its address. Nothing is fetched from anywhere
    fn keep(&mut self, v: &Value) -> Option<usize> {
        let (_, text) = v.as_str().filter(|s| s.len() <= LARGE)?.strip_prefix("data:image/")?.split_once(";base64,")?;
        let file = bytes(text).filter(|b| !b.is_empty())?;
        Some(self.pictures.iter().position(|p| *p == file).unwrap_or_else(|| {
            self.pictures.push(file);
            self.pictures.len() - 1
        }))
    }
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
/// on one line
fn words(v: &Value) -> String {
    v.as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")
}
fn some(v: &Value) -> Option<String> {
    Some(words(v)).filter(|w| !w.is_empty())
}
fn yes(v: &Value) -> bool {
    v == true || v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("true"))
}
fn address(v: &Value) -> Option<String> {
    v.as_str().filter(|s| s.starts_with(OPEN) && !s.contains(char::is_control)).map(String::from)
}
/// `85%`, `%85` or just the number
fn percent(v: &Value) -> Option<u32> {
    let text = v.as_u64().map_or_else(|| words(v), |n| n.to_string());
    text.split(|c: char| !c.is_ascii_digit()).find(|n| !n.is_empty())?.parse().ok().filter(|n| *n <= 100)
}
fn glyph(v: &Value) -> Option<char> {
    v.as_str()?.chars().next().filter(|c| ('\u{e000}'..='\u{f8ff}').contains(c))
}
/// the batteries with a bolt, in the three forms they come in
fn bolt(c: char) -> bool {
    matches!(c, '\u{e85a}'..='\u{e862}' | '\u{e83e}' | '\u{ea93}' | '\u{ebab}'..='\u{ebb5}' | '\u{f5fd}'..='\u{f607}')
}
/// and those with a leaf
fn leaf(c: char) -> bool {
    matches!(c, '\u{e863}'..='\u{e86b}' | '\u{ea94}' | '\u{ea95}' | '\u{ebb6}'..='\u{ebc0}')
}
/// which network a sign stands for
fn network(c: char) -> Over {
    match c {
        '\u{e701}' | '\u{e872}'..='\u{e874}' | '\u{ec3c}'..='\u{ec3f}' => Over::Wifi(c),
        '\u{e86c}'..='\u{e870}' | '\u{ec37}'..='\u{ec3b}' => Over::Mobile(c),
        _ => Over::Network,
    }
}
/// What Start shows beside something that is pointed at. That is a card again, or the text of one
fn preview(v: &Value) -> Option<String> {
    match v.as_str() {
        Some(s) if s.trim_start().starts_with('{') => preview(&serde_json::from_str::<Value>(s).ok().filter(Value::is_object)?),
        Some(_) => some(v),
        None => some(&v["$data"]["previewBodyText"]),
    }
}
/// what somebody has written as Base64
fn bytes(text: &str) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut n) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let six = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        (bits, n) = (bits << 6 | six as u32, n + 6);
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(d: Value) -> Card {
        Card::read(&json!({ "type": "AdaptiveCard", "body": [{ "text": "${device.name}" }], "$data": d }).to_string()).unwrap()
    }
    fn linked() -> Value {
        json!({
            "device": {
                "name": "Ada's phone",
                "deviceIconLaunchUrl": "ms-phone:?ref=a",
                "wallpaper": { "wallpaperUrl": "data:image/png;base64,d2FsbA==" },
                "indicators": {
                    "showConnectivity": true, "connectivityIcon": "\u{e701}", "connectivityLabel": "Connected", "connectivityColor": "default", "connectivityIsSubtle": false,
                    "showBluetooth": true, "bluetoothLabel": "Bluetooth\nis off", "bluetoothIsSubtle": true, "bluetoothIsActionable": true, "bluetoothLaunchUrl": "ms-phone:?ref=b",
                    "showBattery": true, "batteryPercent": "85%", "batteryIcon": "\u{ebb3}"
                }
            },
            "features": [
                { "title": "Messages", "launchUrl": "ms-phone:messages", "lightIconUrl": "data:image/png;base64,bGlnaHQ=", "darkIconUrl": "data:image/png;base64,ZGFyaw==", "isBadged": true },
                { "title": "Apps", "launchUrl": "" },
                { "title": "Elsewhere", "launchUrl": "https://example.com" }
            ],
            "actions": [{ "title": "Send files", "glyph": "\u{e724}", "fontFamily": "Segoe Fluent Icons", "launchUrl": "ms-phone:send" }],
            "recentActivities": {
                "title": "Recent", "placeholderText": "Nothing new",
                "activities": [
                    { "title": "Ola", "description": "5 min", "preview": { "$data": { "previewBodyText": "See you at the harbour" } }, "imageUrl": "data:image/png;base64,ZmFjZQ==", "isPerson": true, "launchUrl": "ms-phone:messages?id=1" },
                    { "title": "", "description": "Missed call", "imageUrlLight": "data:image/png;base64,bGlnaHQ=", "imageUrlDark": "https://example.com/a.png", "launchUrl": "file:///C:/a.exe" },
                    { "title": " " }
                ]
            }
        })
    }

    #[test]
    fn a_phone_with_everything() {
        let card = read(linked());
        assert!(card.known() && card.begin.is_empty());
        let p = card.phone.unwrap();
        assert_eq!((p.name.as_str(), p.to.as_deref(), p.battery, p.charging, p.near), ("Ada's phone", Some("ms-phone:?ref=a"), Some(85), true, true));
        let link = |words: &str, over, up, to: Option<&str>| Link { words: words.into(), over, up, to: to.map(String::from) };
        assert_eq!(p.links, [link("Connected", Over::Wifi('\u{e701}'), true, None), link("Bluetooth is off", Over::Bluetooth, false, Some("ms-phone:?ref=b"))]);
        let way = |name: &str, sign, to: &str, new| Way { name: name.into(), sign, to: to.into(), new };
        assert_eq!(p.ways, [way("Messages", Sign::Picture(0, 1), "ms-phone:messages", true), way("Send files", Sign::Glyph('\u{e724}'), "ms-phone:send", false)]);
        assert_eq!((p.heading.as_str(), p.nothing.as_str()), ("Recent", "Nothing new"));
        let [a, b] = &p.recent[..] else { panic!("{:?}", p.recent) };
        assert_eq!((a.title.as_str(), &a.lines[..], a.sign, a.person), ("Ola", &["5 min".to_string(), "See you at the harbour".into()][..], Sign::Picture(2, 2), true));
        assert_eq!((b.title.as_str(), b.lines.len(), b.sign, &b.to), ("Missed call", 0, Sign::Picture(0, 0), &None), "one picture for both, and no way out of Phone Link");
        assert_eq!((card.pictures, p.face), (["light", "dark", "face", "wall"].map(|p| p.as_bytes().to_vec()).to_vec(), Some(3)));
    }

    #[test]
    fn a_phone_that_is_away() {
        let mut d = linked();
        let on = &mut d["device"]["indicators"];
        on["connectivityIsSubtle"] = "True".into();
        assert!(!read(d.clone()).phone.unwrap().near, "both are grey");
        // Phone Link may say so with a colour as well
        let on = &mut d["device"]["indicators"];
        (on["connectivityIsSubtle"], on["connectivityColor"]) = (false.into(), "attention".into());
        assert!(!read(d.clone()).phone.unwrap().near);
        let on = &mut d["device"]["indicators"];
        (on["showConnectivity"], on["showBluetooth"], on["bluetoothIsActionable"], on["showBattery"]) = (false.into(), false.into(), false.into(), false.into());
        let p = read(d.clone()).phone.unwrap();
        assert_eq!((p.links.len(), p.battery, p.near), (0, None, false));
        d["device"]["indicators"]["bluetoothIsSubtle"] = false.into();
        assert!(read(d).phone.unwrap().near, "with nothing said about it, it counts as here");
    }

    #[test]
    fn no_phone_yet() {
        let to = |d: Value| {
            let card = read(d);
            assert_eq!((card.phone, card.pictures.len()), (None, 0));
            card.begin.into_iter().map(|w| format!("{} {}", w.name, w.to)).collect::<Vec<_>>()
        };
        let both = json!({ "setupNeededText": "x", "androidButtonLabel": "Android", "androidLaunchUrl": "ms-phone:fre?a", "iosButtonLabel": "iPhone", "iosLaunchUrl": "ms-phone:fre?b", "device": { "wallpaper": {} } });
        assert_eq!(to(both), ["Android ms-phone:fre?a", "iPhone ms-phone:fre?b"]);
        assert_eq!(to(json!({ "title": "x", "buttonLabel": "Begin", "launchUrl": "ms-phone:fre" })), ["Begin ms-phone:fre"]);
        // One that waits to be set up has a name already
        let one = json!({ "setupNeededText": "x", "device": { "name": "Ada's phone", "indicators": {} }, "getStartedLabel": "Begin", "getStartedUrl": "ms-phone:fre" });
        assert_eq!(to(one), ["Begin ms-phone:fre"]);
        assert!(to(json!({ "androidButtonLabel": "Android", "androidLaunchUrl": "https://example.com" })).is_empty());
    }

    #[test]
    fn whatever_is_no_card() {
        assert_eq!([Card::read(""), Card::read("{\"type\": \"Adap")], [None, None]);
        for t in ["{}", "[]", "7", "\u{feff}{\"$data\": []}", "{\"$data\": {\"device\": {\"name\": \"x\"}}}"] {
            assert!(!Card::read(t).unwrap().known(), "{t}");
        }
    }

    #[test]
    fn numbers_and_letters() {
        let of = |v: Value| percent(&v);
        assert_eq!([of("85%".into()), of("%7".into()), of("100 %".into()), of(42.into())], [Some(85), Some(7), Some(100), Some(42)]);
        assert_eq!([of("".into()), of("101%".into()), of("full".into()), of(Value::Null), of("99999999999".into())], [None; 5]);
        assert_eq!(['\u{e85a}', '\u{e83e}', '\u{ebb5}', '\u{f600}'].map(bolt), [true; 4]);
        assert_eq!(['\u{e859}', '\u{e863}', '\u{ebaa}', '\u{f5fc}', '\u{e83f}'].map(bolt), [false; 5]);
        assert_eq!(['\u{e863}', '\u{ea95}', '\u{ebbb}', '\u{ebc0}'].map(leaf), [true; 4]);
        assert_eq!(['\u{e862}', '\u{e86c}', '\u{ebb5}', '\u{ebc1}'].map(leaf), [false; 4]);
        // A tick, as Phone Link has it beside Start, only says that there is a connection
        assert_eq!(['\u{e873}', '\u{e86f}', '\u{ec61}'].map(network), [Over::Wifi('\u{e873}'), Over::Mobile('\u{e86f}'), Over::Network]);
        for n in 0..9u8 {
            let some: Vec<u8> = (0..n).map(|i| i.wrapping_mul(97) ^ 0xf5).collect();
            assert_eq!(bytes(&crate::google::base64url(&some)), Some(some));
        }
        assert_eq!((bytes("aGk="), bytes("aG k=")), (Some(b"hi".to_vec()), None));
    }

    #[test]
    fn what_start_shows_beside_a_message() {
        let of = |v: Value| preview(&v);
        assert_eq!(of("a\n b".into()).as_deref(), Some("a b"));
        assert_eq!(of(r#"{"$data": {"previewBodyText": "a"}}"#.into()).as_deref(), Some("a"));
        assert_eq!([of("".into()), of("{oops".into()), of("{}".into()), of(Value::Null), of(7.into())], [const { None::<String> }; 5]);
    }
}
