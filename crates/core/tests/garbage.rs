//! Every parser gets damaged versions of what it expects. None may panic or run for long: what
//! they read comes from the network, from other programs and from people.
use smooth_core::date::Date;
use smooth_core::*;

/// Small and repeatable (xorshift).
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn damage(seed: &str, d: &mut Dice) -> String {
    const BITS: &[&str] = &["€", "ż", "😀", "\u{0}", "\u{301}", "-", "9999999999999999999", "\"", ":", ";", "=", ",", "\n", "", " ", "0", "{", "[", "(", "^", "e", "."];
    let mut c: Vec<char> = seed.chars().collect();
    for _ in 0..1 + d.roll(4) {
        let at = d.roll(c.len() + 1);
        match d.roll(4) {
            0 => c.truncate(at),
            1 if at < c.len() => drop(c.remove(at)),
            2 if at < c.len() => {
                let to = (at + d.roll(12)).min(c.len());
                let piece: Vec<char> = c[at..to].to_vec();
                c.splice(at..at, piece);
            }
            _ => drop(c.splice(at..at, BITS[d.roll(BITS.len())].chars())),
        }
    }
    c.into_iter().collect()
}

fn feed(seeds: &[&str], mut f: impl FnMut(&str)) {
    let mut d = Dice(0x9E37_79B9_7F4A_7C15);
    for s in seeds {
        f(s);
        for _ in 0..4000 {
            f(&damage(s, &mut d));
        }
    }
}

#[test]
fn calendars() {
    let (from, to) = (Date::new(2026, 12, 1), Date::new(2027, 2, 1));
    feed(
        &[
            "BEGIN:VEVENT\nUID:a\nSUMMARY:Stand\\, up\nDTSTART;TZID=Europe/Warsaw:20261130T093000\nDTEND:20261130T100000Z\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,-1FR;UNTIL=20270101\nEXDATE:20261225T093000\nEND:VEVENT",
            "BEGIN:VEVENT\nSUMMARY:x\nDTSTART;VALUE=DATE:19900315\nDURATION:P1DT2H\nRRULE:FREQ=MONTHLY;COUNT=400;BYDAY=2TU\nRECURRENCE-ID:20261223T093000\nEND:VEVENT",
            "BEGIN:VEVENT\nDTSTART:20260101\nRRULE:FREQ=DAILY\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART:20240229\nRRULE:FREQ=YEARLY\nEND:VEVENT",
            "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:A\nBEGIN:STANDARD\nDTSTART:16010101T020000\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:19700308T020000\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nRDATE:20260308T020000\nEND:DAYLIGHT\nEND:VTIMEZONE\nBEGIN:VEVENT\nDTSTART;TZID=\"A\":20261130T093000\nRRULE:FREQ=WEEKLY;UNTIL=20270101T000000Z\nEND:VEVENT",
        ],
        |t| drop(ics::events(t, from, to, &|x| x + 3600)),
    );
    feed(
        &[
            r#"{"nextPageToken":"a","items":[{"id":"a@b.c","primary":true,"selected":true,"summary":"x","start":{"dateTime":"2026-12-28T10:00:00+08:00"},"end":{"dateTime":"2026-12-28T11:30:00Z"},"attendees":[{"self":true,"responseStatus":"declined"}]},{"start":{"date":"2026-12-28"},"end":{"date":"2026-12-31"}}]}"#,
            r#"{"error":{"code":403,"message":"off","errors":[{"reason":"accessNotConfigured"}],"details":[{"reason":"SERVICE_DISABLED"}]}}"#,
            r#"{"access_token":"a","refresh_token":"b","error":"invalid_grant","installed":{"client_id":"a","client_secret":"b","project_id":"c"}}"#,
            "GET /?state=s&code=4%2F0A%C5%BB+x&scope=https://www.googleapis.com/auth/calendar.readonly HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        ],
        |t| {
            let v = serde_json::from_str(t).unwrap_or_default();
            drop((google::events(&v, &|x| x + 3600), google::shown(&v), google::account(&v), google::next(&v)));
            drop((google::Key::read(t), google::back(t, "s"), google::trouble(403, t), google::reason(t), google::pass(t)));
        },
    );
}

#[test]
fn network_answers() {
    feed(&[r#"{"results":[{"name":"London","latitude":51.5,"longitude":-0.1,"country":"UK","admin1":"England"}]}"#], |t| drop(feeds::towns(t)));
    feed(
        &[
            r#"{"current":{"temperature_2m":1.5,"apparent_temperature":-2,"relative_humidity_2m":80,"wind_speed_10m":12,"weather_code":3,"is_day":1},"hourly":{"time":["2026-12-24T00:00"],"temperature_2m":[1],"weather_code":[61],"precipitation_probability":[40]},"daily":{"time":["2026-12-24"],"temperature_2m_min":[0],"temperature_2m_max":[4],"weather_code":[0]}}"#,
        ],
        |t| drop(feeds::weather(t)),
    );
    feed(&[r#"<td data-date="2026-12-24" id="c-1" data-level="2"></td><tool-tip for="c-1">13 contributions on December 24th.</tool-tip>"#], |t| drop(feeds::contributions(t)));
    feed(&["\"libraryfolders\"\n{\n \"0\"\n {\n  \"path\"\t\t\"C:\\\\Games\"\n }\n}"], |t| assert!(feeds::vdf(t, "path").len() < 100));
}

#[test]
fn releases() {
    feed(
        &[
            r##"{"tag_name":"v0.3.0","html_url":"https://github.com/fursonek/smooth/releases/tag/v0.3.0","body":"Hi\n## New\n- **a** [b](c) `d`\n  e","assets":[{"name":"smooth.exe","size":3000000,"digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","url":"https://api.github.com/repos/fursonek/smooth/releases/assets/1","browser_download_url":"https://github.com/fursonek/smooth/releases/download/v0.3.0/smooth.exe"}]}"##,
        ],
        |t| drop(release::read(t)),
    );
}

#[test]
fn plan_limits() {
    let look = |p: usage::Plan| {
        for w in &p.windows {
            let _ = (w.current(1_782_290_000), w.runs_out(1_782_290_000), w.gone(1_782_290_000));
        }
        let _ = p.main(Default::default(), 1_782_290_000);
    };
    feed(&[r#"{"rate_limits":{"five_hour":{"used_percentage":58.2,"resets_at":1782300000},"seven_day":{"used_percentage":34,"resets_at":1782900000}},"model":{"display_name":"x"}}"#], |t| {
        usage::claude(t, 1_782_290_000).into_iter().for_each(look)
    });
    feed(&[r#"{"version":2,"samples":[{"t":1782280000000,"org":"x","u":{"fh":9,"sd":28}},{"t":1782289000000,"org":"x","u":{"fh":12,"sd":28}}]}"#], |t| {
        usage::claude_app(t, 1_782_290_000).into_iter().for_each(look)
    });
    feed(
        &[
            r#"{"displayName":"Work","driver":"cursor","instanceId":"cursor_work","enabled":true,"usageLimits":{"checkedAt":"2026-12-24T21:05:33.309Z","windows":[{"label":"Overall","usedPercent":66.6,"resetsAt":"2027-01-16T12:10:54.000Z","windowDurationMins":44640}],"resetCredits":{"availableCount":1}}}"#,
            r#"[{"name":"Budget","windows":[{"label":"Tokens","used":40,"of":200,"resets_at":"2027-02-01T00:00:00+02:00","minutes":43200}]}]"#,
        ],
        |t| usage::own(t, "file", 0).into_iter().for_each(look),
    );
    feed(&[r#"<toast><visual><image placement="appLogoOverride" hint-crop="circle" src="file:///C%3A/a%C4%85.png"/></visual></toast>"#], |t| drop(smooth_core::toast::face(t)));
    feed(&[r#"<toast activationType="protocol" launch="ms-settings:a&amp;b"><visual/></toast>"#], |t| drop(smooth_core::toast::link(t)));
    feed(
        &[
            r#"{"timestamp":"2026-12-24T10:00:00Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":81.0,"window_minutes":300,"resets_at":1782300000},"secondary":{"used_percent":61.0,"window_minutes":10080,"resets_in_seconds":4000},"plan_type":"plus"}}}"#,
        ],
        |t| drop(usage::codex(t, 0)),
    );
}

#[test]
fn typed_text() {
    let today = Date::new(2026, 12, 24);
    feed(&["Dentist at 3 pm tomorrow", "Dentysta jutro o 15:30", "Obiad w czwartek 12.00", "1h 30m"], |t| {
        let _ = (quickadd::parse(t, today, today), quickadd::duration(t));
    });
    feed(&["2*(3+4)^2/sqrt(2)", "15% of 80", "-2^-3^2", "1,234.5+1,00,000"], |t| drop((calc::eval(t, false).map(calc::show), calc::eval(t, true))));
    feed(&["Your code is 482 913", "Kod: 4829-13, ważny 5 minut", "G-482913 is your verification code"], |t| drop(codes::find(t)));
    feed(&["yt lo fi", "github.com/x?a=b", "wiki Łódź"], |t| {
        let _ = (search::score(t, "Visual Studio Code"), search::score("code", t), search::shortcut(t), search::as_url(t), search::encode(t));
        let _ = (search::typos(t, "Visual Studio Code"), search::typos("vusual", t), search::patterns(t), search::inner_names(t));
    });
    feed(&[r#""C:\Program Files\a.exe" /x"#, "notepad.exe C:\\ż.txt", "%temp%/x", "~/Łódź", "shell:startup"], |t| drop((run::command(t).map(|c| (c.named(), c.plausible())), run::path(t))));
    let text = toml_of(&config::Config::default());
    feed(&[&text], |t| {
        let c = config::Config::parse(t);
        assert!(c.bar.order.contains(&config::Island::Apps) && (0.3..=0.95).contains(&c.look.tint));
    });
}

fn toml_of(c: &config::Config) -> String {
    let p = std::env::temp_dir().join(format!("smooth-garbage-{}.toml", std::process::id()));
    c.save(&p).unwrap();
    let t = std::fs::read_to_string(&p).unwrap();
    let _ = std::fs::remove_file(p);
    t
}

#[test]
fn text_fields() {
    use edit::{Move, TextBox};
    let mut d = Dice(7);
    let mut t = TextBox::new("zażółć 😀 gęślą\u{301} jaźń");
    for _ in 0..20_000 {
        let m = [Move::Left, Move::Right, Move::WordLeft, Move::WordRight, Move::Start, Move::End][d.roll(6)];
        match d.roll(6) {
            0 => t.insert(["a", "", "😀\u{301}", "x y\nz", "ż"][d.roll(5)]),
            1 => t.delete(m),
            2 => t.place(d.roll(60), d.roll(2) == 0),
            3 => t.select_all(),
            _ => t.go(m, d.roll(2) == 0),
        }
        let (a, b) = t.selection();
        assert!(a <= b && b <= t.len());
        let _ = (t.selected(), t.before(b));
    }
}

#[test]
fn answers_of_a_modem() {
    let field = |kind: u8, inside: &[u8]| [&[kind], &(inside.len() as u16).to_le_bytes()[..], inside].concat();
    let cell = [101, 0, 0xa1, 0xff, 0x6b, 0xfd, 0x76, 0xfe, 0, 0];
    let here = [&[0, 0, 0xf1, 0x10, 0x34, 0x12, 13, 3, 2, 1, 0x14, 5, 101, 0, 0, 0, 0, 0, 1][..], &cell].concat();
    let around = [&[0, 1, 0x22, 0x0b, 0, 0, 0, 1][..], &cell].concat();
    let nr = [0, 0xf1, 0x10, 0, 0x12, 0x34, 13, 3, 2, 1, 0, 0, 0, 0, 0xf4, 1, 0x97, 0xff, 0x49, 0xfc, 125, 0];
    let others = [1, 101, 0, 0x22, 0x0b, 3, 0, 0, 0, 126, 0, 1, 0, 0, 0, 1];
    let seeds = [
        [field(0x13, &here), field(0x14, &around), field(0x2e, &[0x80, 0xac, 9, 0]), field(0x2f, &nr)].concat(),
        [field(0x13, &[101, 0, 0x14, 5, 5, 0, 0, 0, 122, 0]), field(0x15, &others)].concat(),
        [field(0x14, &[0xde, 0xf6, 0xbd, 0xff, 0xa2, 0]), field(0x17, &[0xa1, 0xff, 120, 0]), field(0x18, &[0xf5, 0xff]), field(0x12, &others[1..])].concat(),
    ];
    // A letter for every byte
    let seeds = seeds.map(|b| b.into_iter().map(char::from).collect::<String>());
    feed(&seeds.each_ref().map(String::as_str), |t| {
        let damaged: Vec<u8> = t.chars().map(|c| c as u8).collect();
        let all = cellular::ask(|m| {
            // The question comes back with success and the fields behind it
            let (end, own) = if m[4] == 0 { (10, &[1, 2, 0, 3, 7][..]) } else { (11, &damaged[..]) };
            Some([&m[..end], &[0, 0, 2, 4, 0, 0, 0, 0, 0], own].concat())
        });
        drop((cellular::sum(&all), cellular::ask(|_| Some(damaged.clone())), cellular::network(t)));
    });
}
