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
    feed(&[r#"{"results":[{"name":"London","latitude":51.5,"longitude":-0.1,"country":"UK","admin1":"England"}]}"#], |t| drop(feeds::towns(t, "London")));
    feed(
        &[
            r#"{"current":{"time":"2026-12-24T11:15","temperature_2m":1.5,"apparent_temperature":-2,"relative_humidity_2m":80,"wind_speed_10m":12,"weather_code":3,"is_day":1},"hourly":{"time":["2026-12-24T00:00"],"temperature_2m":[1],"weather_code":[61],"precipitation_probability":[40]},"daily":{"time":["2026-12-24"],"temperature_2m_min":[0],"temperature_2m_max":[4],"weather_code":[0],"sunrise":["2026-12-24T07:40"],"sunset":["2026-12-24T15:29"]}}"#,
        ],
        |t| assert!(feeds::weather(t).is_none_or(|w| w.hours(0).len() <= 7 && w.sun().is_none_or(|s| s.1 < 1440))),
    );
    feed(&[r#"{"current":{"european_aqi":44,"us_aqi":63}}"#], |t| assert!(feeds::air(t).is_none_or(|v| v.iter().all(|v| v.is_finite()))));
    feed(&[r#"<td data-date="2026-12-24" id="c-1" data-level="2"></td><tool-tip for="c-1">13 contributions on December 24th.</tool-tip>"#], |t| drop(feeds::contributions(t)));
    feed(
        &[
            r#"{"data":{"viewer":{"login":"ada","name":"Ada","contributionsCollection":{"contributionCalendar":{"weeks":[{"contributionDays":[{"date":"2026-12-29","contributionCount":13,"contributionLevel":"THIRD_QUARTILE"}]}]}},"open":{"nodes":[{"number":7,"title":"x","state":"OPEN","isDraft":true,"createdAt":"2026-12-29T10:00:00Z","updatedAt":"2026-12-29T10:00:00Z","closedAt":null,"repository":{"nameWithOwner":"ada/engine"}}]},"closed":{"nodes":[{"number":6,"title":"y","state":"MERGED","isDraft":false,"createdAt":"2026-12-27T10:00:00Z","updatedAt":"2026-12-29T10:00:00Z","closedAt":"2026-12-28T10:00:00+01:00","repository":{"nameWithOwner":"ada/engine"}}]}}}}"#,
            r#"[{"unread":true,"reason":"mention","updated_at":"2026-12-30T09:00:00Z","repository":{"full_name":"ada/engine"},"subject":{"title":"x","url":"https://api.github.com/repos/ada/engine/pulls/5","latest_comment_url":"https://api.github.com/repos/ada/engine/issues/comments/9","type":"PullRequest"}}]"#,
            r#"{"login":"ada","name":"Ada Nowak"}"#,
            r#"{"data":{"viewer":{"login":"ada","d2026_12_30":{"totalCommitContributions":2,"totalPullRequestContributions":1,"totalIssueContributions":0,"totalPullRequestReviewContributions":4}}}}"#,
            r#"<div class="TimelineItem-body"><span>Created 1,234 commits in 2 repositories</span><div class="TimelineItem-body">Reviewed 11 pull requests<div class="TimelineItem-body">Opened their first issue"#,
        ],
        |t| {
            for p in github::Overview::read(t).unwrap_or_default().pulls {
                let _ = p.counts(1_798_500_000);
                assert!(p.page().starts_with("https://github.com/"));
            }
            drop((github::News::read(t), github::full_name(t), github::Kinds::read(t, "ada")));
            assert!(github::Kinds::on_page(t).is_none_or(|k| k.sum() >= k.commits));
        },
    );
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
fn copilot_sessions() {
    feed(
        &[
            r#"{"type":"assistant.message","data":{"content":"x","toolRequests":[{"name":"view"}]},"id":"a","agentId":"b"}"#,
            r#"{"type":"tool.execution_start","data":{"toolCallId":"q","toolName":"ask_user"},"id":"c"}"#,
        ],
        |t| {
            let mut s = copilot::Session::new(true);
            t.lines().for_each(|l| s.read(l));
            let _ = (s.phase(true), s.phase(false));
        },
    );
    feed(&["name: |-\n  Dark theme\ncwd: C:\\notes\nrepository: 'me/notes'", "name: \"a\\n\"\ncwd: '"], |t| drop(copilot::about(t)));
}

#[test]
fn plan_limits() {
    let look = |p: usage::Plan| {
        for w in &p.windows {
            let _ = (w.current(1_782_290_000), w.runs_out(1_782_290_000), w.gone(1_782_290_000));
        }
        let _ = p.main(Default::default(), 1_782_290_000);
        let money = p.balance.into_iter().chain(p.windows.iter().filter_map(|w| w.money(0.3)));
        money.for_each(|m| assert!(m.text().len() < 60));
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
            r#"[{"name":"Budget","windows":[{"label":"Tokens","used":40,"of":200,"resets_at":"2027-02-01T00:00:00+02:00","minutes":43200,"currency":"USD"}],"balance":12.5,"currency":"EUR"}]"#,
            r#"{"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"110.00"}]}"#,
            r#"{"data":{"total_credits":100.5,"total_usage":25.75}}"#,
            r#"{"status":"SUCCESS","command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"5h","remaining_fraction":0.76,"reset_time":"2026-12-26T17:53:51Z"}]}]}}}"#,
        ],
        |t| usage::own(t, "file", 0).into_iter().for_each(look),
    );
    feed(
        &[
            r#"{"usage_report":{"rate_limits":{"limits":[{"group":"session","percent":32,"resets_at":"2026-12-24T21:05:33+00:00","scope":null},{"group":"weekly","percent":7,"scope":{"model":{"display_name":"Opus"}}}]}}}"#,
            r#"{"usage_report":{"rate_limits":{"limits":[],"extra_usage":{"is_enabled":true,"monthly_limit":100000,"used_credits":25000,"utilization":25.0,"currency":"USD"}}}}"#,
        ],
        |t| {
            if let usage::Report::Limits(p) = usage::claude_report(t, 0) {
                look(p)
            }
        },
    );
    feed(
        &[
            r#"{"rateLimits":{"limitId":"codex","primary":{"usedPercent":19,"windowDurationMins":300,"resetsAt":1782300000},"individualLimit":{"unit":"usd","used":"12.5","limit":"50","resetsAt":1782300000}}}"#,
        ],
        |t| {
            if let Ok(usage::Report::Limits(p)) = serde_json::from_str(t).map(|v| usage::codex_report(&v, 0)) {
                look(p)
            }
        },
    );
    feed(
        &[
            r#"{"version":1,"series":{"local|claude|me|fableWeekly":{"windowMinutes":10080,"points":[[1782280000000,1,1782300000000]]},"local|antigravity|default|3p-5h":{"points":[[1782280000000,34.5,null]]}}}"#,
        ],
        |t| usage::orca(t).into_iter().for_each(look),
    );
    feed(&[r#"<toast><visual><image placement="appLogoOverride" hint-crop="circle" src="file:///C%3A/a%C4%85.png"/></visual></toast>"#], |t| drop(smooth_core::toast::face(t)));
    feed(&[r#"<toast><visual><text>a</text><text placement="attribution">www.a.example</text></visual></toast>"#], |t| drop((smooth_core::toast::lines(t, &[]), smooth_core::toast::source(t, &[]))));
    feed(&[r#"<toast activationType="protocol" launch="ms-settings:a&amp;b"><visual/></toast>"#], |t| drop(smooth_core::toast::click(t)));
    feed(&[r#"<Application Id="App"><a:ToastNotificationActivation ToastActivatorCLSID="849d5497-0c74-4be8-a4e0-6f1b2a4f2c11"/></Application>"#], |t| drop(smooth_core::toast::listener(t, "App")));
    feed(
        &[
            r#"{"timestamp":"2026-12-24T10:00:00Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":81.0,"window_minutes":300,"resets_at":1782300000},"secondary":{"used_percent":61.0,"window_minutes":10080,"resets_in_seconds":4000},"plan_type":"plus"}}}"#,
        ],
        |t| drop(usage::codex(t, 0)),
    );
}

#[test]
fn notification_controls() {
    feed(
        &[
            r#"<toast scenario="reminder"><visual><text><![CDATA[Meet & greet]]></text></visual><actions><action activationType="system" arguments="dismiss"/></actions></toast>"#,
            r#"<!-- <toast launch="old"/> --><toast launch="new"/>"#,
            r#"<?xml version="1.0"?><badge value="7"/>"#,
        ],
        |xml| drop((toast::asks(xml), toast::click_named(xml, "abc"), toast::badge(xml))),
    );
}

#[test]
fn cards_of_phone_link() {
    feed(
        &[
            r#"{"$data":{"device":{"name":"a","wallpaper":{"wallpaperUrl":"data:image/png;base64,aGk="},"indicators":{"showBattery":true,"batteryPercent":"85%","batteryIcon":"","showConnectivity":true,"connectivityLabel":"b","connectivityIsActionable":"true","connectivityLaunchUrl":"ms-phone:"}},"features":[{"title":"c","launchUrl":"ms-phone:c","glyph":"","lightIconUrl":"data:image/png;base64,aGk="}],"recentActivities":{"activities":[{"title":"d","description":"e","preview":"{\"$data\":{\"previewBodyText\":\"f\"}}"}]}}}"#,
            r#"{"$data":{"setupNeededText":"a","androidButtonLabel":"b","androidLaunchUrl":"ms-phone:fre","device":{"name":"c"}}}"#,
        ],
        |t| {
            let card = phone::Card::read(t).unwrap_or_default();
            // Whatever has a picture finds it, and nothing leads elsewhere
            let p = card.phone.unwrap_or_default();
            let signs = p.ways.iter().map(|w| w.sign).chain(p.recent.iter().map(|r| r.sign));
            assert!(signs.chain(p.face.map(|f| phone::Sign::Picture(f, f))).all(|s| !matches!(s, phone::Sign::Picture(l, d) if l.max(d) >= card.pictures.len())));
            assert!(card.begin.iter().chain(&p.ways).map(|w| &w.to).chain(&p.to).all(|to| to.starts_with(phone::OPEN)));
        },
    );
}

#[test]
fn typed_text() {
    let today = Date::new(2026, 12, 24);
    i18n::set_typed(&["ja", "ko", "vi", "es", "fr"].map(String::from));
    feed(
        &[
            "Dentist at 3 pm tomorrow",
            "Dentysta jutro o 15:30",
            "Obiad w czwartek 12.00",
            "1h 30m",
            "Dentist on Tuesday, the 5th of January 2027",
            "Trip 2027-05-05",
            "2028年1月5日に歯医者",
            "1월 5일 오후 3시",
            "Nha sĩ ngày 5 tháng 1 năm 2028",
            "5 de enero",
        ],
        |t| {
            let _ = (quickadd::parse(t, today, today), quickadd::duration(t));
        },
    );
    feed(&["tomorrow + 90 days", "24.12. - 2026-01-01", "friday - today"], |t| {
        let _ = quickadd::sum(t, today);
    });
    feed(&["2*(3+4)^2/sqrt(2)", "15% of 80", "-2^-3^2", "1,234.5+1,00,000"], |t| {
        drop((calc::eval(t, false, false).map(|v| calc::show(v, false)), calc::eval(t, true, true).map(|v| calc::show(v, true))))
    });
    feed(&["Your code is 482 913", "Kod: 4829-13, ważny 5 minut", "G-482913 is your verification code"], |t| drop(codes::find(t)));
    feed(&["yt lo fi", "github.com/x?a=b", "wiki Łódź"], |t| {
        let _ = (search::score(t, "Visual Studio Code"), search::score("code", t), search::shortcut(t), search::as_url(t), search::encode(t));
        let _ = (search::typos(t, "Visual Studio Code"), search::typos("vusual", t), search::patterns(t), search::inner_names(t));
    });
    feed(&[r#""C:\Program Files\a.exe" /x"#, "notepad.exe C:\\ż.txt", "%temp%/x", "~/Łódź", "shell:startup"], |t| drop((run::command(t).map(|c| (c.named(), c.plausible())), run::path(t))));
    let text = toml_of(&config::Config::default());
    feed(&[&text], |t| {
        let c = config::Config::parse(t);
        assert!(c.bar.zone(config::Island::Apps).is_some() && (0.3..=0.95).contains(&c.look.tint));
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
