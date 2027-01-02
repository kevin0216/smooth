//! The calendar of a Google account: what has to be asked for, and what the answers mean.
use crate::date::{moment, Date, DAY};
use crate::ics::{meeting, Event, PLACE, TITLE};
use crate::search::encode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// the page of Google that makes a key for one person
pub const NEW_KEY: &str = "https://console.cloud.google.com/auth/overview/personal";
const SWITCH_ON: &str = "https://console.cloud.google.com/flows/enableapi?apiid=calendar-json.googleapis.com";
const SIGN_IN: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN: &str = "https://oauth2.googleapis.com/token";
pub const REVOKE: &str = "https://oauth2.googleapis.com/revoke";
const CALENDARS: &str = "https://www.googleapis.com/calendar/v3/users/me/calendarList";
const EVENTS: &str = "https://www.googleapis.com/calendar/v3/calendars";
/// to read calendars, not to change them
const SCOPE: &str = "https://www.googleapis.com/auth/calendar.readonly";
/// all that is read of an event
const FIELDS: &str = "nextPageToken,items(status,summary,location,start,end,eventType,attendees(self,responseStatus),conferenceData(entryPoints(uri)))";

/// What a program shows Google to be let in. Everybody has one of their own: a common one would have to be approved by Google
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    pub id: String,
    /// not really one in a program people have on their computers, but Google wants to see it
    pub secret: String,
    pub project: String,
    /// what somebody got for signing in, empty before that
    pub token: String,
    /// whose account it is
    pub name: String,
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().filter(|p| !p.1.is_empty()).map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}

impl Key {
    /// from the file Google offers for it, if it is that of a desktop app
    pub fn read(file: &str) -> Option<Key> {
        let v: Value = serde_json::from_str(file).ok()?;
        let of = |k: &str| v["installed"][k].as_str().unwrap_or_default().to_string();
        Some(Key { id: of("client_id"), secret: of("client_secret"), project: of("project_id"), ..Default::default() }).filter(|k| !k.id.is_empty())
    }
    /// The page to sign in on. It leads `back` to an address on this computer. `state` proves that somebody comes from there, and
    /// `proof` is the sum of what `trade` has to know
    pub fn page(&self, back: &str, state: &str, proof: &str) -> String {
        let ask = [("client_id", &*self.id), ("redirect_uri", back), ("response_type", "code"), ("scope", SCOPE), ("state", state), ("code_challenge", proof), ("code_challenge_method", "S256")];
        format!("{SIGN_IN}?{}", form(&ask))
    }
    /// the form that turns the code from that page into a token
    pub fn trade(&self, code: &str, known: &str, back: &str) -> String {
        form(&[("client_id", &self.id), ("client_secret", &self.secret), ("code", code), ("code_verifier", known), ("grant_type", "authorization_code"), ("redirect_uri", back)])
    }
    /// the form that lets the program in again
    pub fn again(&self) -> String {
        form(&[("client_id", &self.id), ("client_secret", &self.secret), ("grant_type", "refresh_token"), ("refresh_token", &self.token)])
    }
    /// the form that ends it
    pub fn leave(&self) -> String {
        form(&[("token", &self.token)])
    }
    /// where the calendar is switched on for it
    pub fn switch_on(&self) -> String {
        [SWITCH_ON, &form(&[("project", &self.project)])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("&")
    }
}

/// bytes as text that needs no encoding in addresses
pub fn base64url(b: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let three = |c: &[u8]| (0..3).fold(0, |n, i| n << 8 | *c.get(i).unwrap_or(&0) as usize);
    // Three bytes make four letters, and what is left at the end one more than it has bytes
    b.chunks(3).flat_map(|c| (0..=c.len()).map(move |i| LETTERS[three(c) >> (18 - 6 * i) & 63] as char)).collect()
}
fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let sign = (b[i] == b'%').then(|| u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()).flatten();
        out.push(sign.unwrap_or(if b[i] == b'+' { b' ' } else { b[i] }));
        i += if sign.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What the browser brings back.
#[derive(Clone, Debug, PartialEq)]
pub enum Back {
    Code(String),
    /// why there is none
    Refused(String),
}
/// Reads what the browser asks this computer for. Only who knows `state` comes from the page to sign in on
pub fn back(request: &str, state: &str) -> Option<Back> {
    let (_, asked) = request.strip_prefix("GET /")?.split_whitespace().next()?.split_once('?')?;
    let of = |k: &str| asked.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == k).map(|p| decode(p.1));
    if of("state")? != state {
        return None;
    }
    Some(of("code").filter(|c| !c.is_empty()).map_or_else(|| Back::Refused(of("error").unwrap_or_default()), Back::Code))
}

/// Why there are no events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// somebody has to sign in, perhaps again
    Ended,
    /// the calendar is not switched on for this key
    Off,
    /// this one is not there, or not for this account
    Missing,
    /// it may work the next time
    Later,
}
/// What an answer means that is not what was asked for.
pub fn trouble(status: u32, answer: &str) -> Trouble {
    let v: Value = serde_json::from_str(answer).unwrap_or_default();
    let e = &v["error"];
    let because = |r: &str| [&e["errors"], &e["details"]].iter().filter_map(|l| l.as_array()).flatten().any(|x| x["reason"] == r);
    match status {
        // Who gives out tokens says it in one word, the calendar at length
        400 | 401 | 403 if e.is_string() => Trouble::Ended,
        403 if because("accessNotConfigured") || because("SERVICE_DISABLED") => Trouble::Off,
        403 if because("insufficientPermissions") => Trouble::Ended,
        403 if because("rateLimitExceeded") || because("userRateLimitExceeded") || because("quotaExceeded") => Trouble::Later,
        403 | 404 | 410 => Trouble::Missing,
        _ => Trouble::Later,
    }
}
/// The same in the words of Google.
pub fn reason(answer: &str) -> String {
    let v: Value = serde_json::from_str(answer).unwrap_or_default();
    let said = [&v["error_description"], &v["error"]["message"], &v["error"]];
    said.iter().find_map(|s| s.as_str()).unwrap_or_default().chars().take(TITLE).collect()
}

/// What lets the program in for an hour, and what does so later, if that is new.
pub fn pass(answer: &str) -> Option<(String, Option<String>)> {
    let v: Value = serde_json::from_str(answer).ok()?;
    let of = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(String::from);
    Some((of("access_token")?, of("refresh_token")))
}

/// Answers come page by page. This is what the next one is called
pub fn next(answer: &Value) -> Option<String> {
    answer["nextPageToken"].as_str().filter(|s| !s.is_empty()).map(String::from)
}
fn items(answer: &Value) -> impl Iterator<Item = &Value> {
    answer["items"].as_array().into_iter().flatten()
}

/// where the calendars of the account are listed
pub fn calendars_at(page: &str) -> String {
    format!("{CALENDARS}?{}", form(&[("maxResults", "250"), ("fields", "nextPageToken,items(id,primary,selected)"), ("pageToken", page)]))
}
/// those that are ticked in Google Calendar
pub fn shown(calendars: &Value) -> Vec<String> {
    items(calendars).filter(|c| c["selected"] == true).filter_map(|c| c["id"].as_str().map(String::from)).collect()
}
/// whose they are: the first one is called like the account
pub fn account(calendars: &Value) -> Option<String> {
    items(calendars).find(|c| c["primary"] == true)?["id"].as_str().map(String::from)
}

/// where the events of one calendar between two days are, repeated ones each time they happen
pub fn events_at(calendar: &str, from: Date, to: Date, page: &str) -> String {
    let at = |d: Date| format!("{}T00:00:00Z", d.key());
    // Of all the guests only the owner of the calendar matters
    let ask = [("singleEvents", "true"), ("maxAttendees", "1"), ("maxResults", "2500"), ("timeMin", &at(from)), ("timeMax", &at(to)), ("fields", FIELDS), ("pageToken", page)];
    format!("{EVENTS}/{}/events?{}", encode(calendar), form(&ask))
}
pub fn events(answer: &Value, to_local: &dyn Fn(i64) -> i64) -> Vec<Event> {
    items(answer).filter_map(|e| event(e, to_local)).collect()
}
fn event(e: &Value, to_local: &dyn Fn(i64) -> i64) -> Option<Event> {
    let declined = e["attendees"].as_array().into_iter().flatten().any(|a| a["self"] == true && a["responseStatus"] == "declined");
    // Where somebody works that day is not an appointment
    if declined || e["status"] == "cancelled" || e["eventType"] == "workingLocation" {
        return None;
    }
    let text = |k: &str, most: usize| e[k].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect();
    let at = |k: &str| match e[k]["date"].as_str() {
        Some(d) => Date::parse(d).map(|d| (d.days() * DAY, true)),
        None => moment(e[k]["dateTime"].as_str()?).map(|t| (to_local(t), false)),
    };
    let (start, all_day) = at("start")?;
    let end = at("end").map_or(start, |e| e.0).max(start);
    let calls = e["conferenceData"]["entryPoints"].as_array().into_iter().flatten().filter_map(|p| p["uri"].as_str());
    let link = e["location"].as_str().into_iter().chain(calls).find_map(meeting).map(String::from);
    Some(Event { title: text("summary", TITLE), place: text("location", PLACE), start, end, all_day, link })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn key() -> Key {
        let file = r#"{"installed":{"client_id":"12-ab.apps.googleusercontent.com","project_id":"my-app","auth_uri":"https://accounts.google.com/o/oauth2/auth","client_secret":"GOCSPX-x","redirect_uris":["http://localhost"]}}"#;
        Key::read(file).unwrap()
    }
    #[test]
    fn a_key_is_that_of_a_desktop_app() {
        assert_eq!((key().id.as_str(), key().secret.as_str(), key().project.as_str()), ("12-ab.apps.googleusercontent.com", "GOCSPX-x", "my-app"));
        for wrong in ["", "{}", "[]", r#"{"web":{"client_id":"a","client_secret":"b"}}"#, r#"{"type":"service_account","client_id":"1"}"#, r#"{"installed":{"client_id":5}}"#] {
            assert_eq!(Key::read(wrong), None, "{wrong}");
        }
    }
    #[test]
    fn asks_to_read_and_for_nothing_else() {
        let page = key().page("http://127.0.0.1:5000", "abc", "xyz");
        assert_eq!(
            page,
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=12-ab.apps.googleusercontent.com&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000&response_type=code\
             &scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcalendar.readonly&state=abc&code_challenge=xyz&code_challenge_method=S256"
        );
        assert!(!page.contains("GOCSPX"), "the page has no use for it");
    }
    #[test]
    fn forms_leave_out_what_nobody_has() {
        let k = Key { secret: String::new(), token: "1//a b".into(), ..key() };
        assert_eq!(k.again(), "client_id=12-ab.apps.googleusercontent.com&grant_type=refresh_token&refresh_token=1%2F%2Fa%20b");
        assert_eq!(k.leave(), "token=1%2F%2Fa%20b");
        let first = key().trade("4/0A", "known", "http://127.0.0.1:5000");
        assert_eq!(first, "client_id=12-ab.apps.googleusercontent.com&client_secret=GOCSPX-x&code=4%2F0A&code_verifier=known&grant_type=authorization_code&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000");
        assert!(key().switch_on().ends_with("?apiid=calendar-json.googleapis.com&project=my-app"));
        assert!(Key::default().switch_on().ends_with("?apiid=calendar-json.googleapis.com"));
    }
    #[test]
    fn bytes_become_letters_for_addresses() {
        for (b, s) in [(&b""[..], ""), (b"f", "Zg"), (b"fo", "Zm8"), (b"foo", "Zm9v"), (b"foob", "Zm9vYg"), (&[0xfb, 0xff, 0xfe], "-__-")] {
            assert_eq!(base64url(b), s);
        }
        // The example of the standard this follows (RFC 7636)
        let sum = [19, 211, 30, 150, 26, 26, 216, 236, 47, 22, 177, 12, 76, 152, 46, 8, 118, 168, 120, 173, 109, 241, 68, 86, 110, 225, 137, 74, 203, 112, 249, 195];
        assert_eq!(base64url(&sum), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
    #[test]
    fn the_browser_brings_the_code_back() {
        let ok = |r: &str| back(r, "s-1");
        assert_eq!(ok("GET /?state=s-1&code=4%2F0AX-b_c&scope=https://www.googleapis.com/auth/calendar.readonly HTTP/1.1\r\nHost: 127.0.0.1\r\n"), Some(Back::Code("4/0AX-b_c".into())));
        assert_eq!(ok("GET /?error=access_denied&state=s-1 HTTP/1.1"), Some(Back::Refused("access_denied".into())));
        for other in ["GET /favicon.ico HTTP/1.1", "GET / HTTP/1.1", "GET /?code=4 HTTP/1.1", "GET /?state=s-2&code=4 HTTP/1.1", "POST /?state=s-1&code=4 HTTP/1.1", "", "GET /"] {
            assert_eq!(ok(other), None, "{other}");
        }
        assert_eq!(decode("a%2Fb+c%C5%BB%zz%4"), "a/b cŻ%zz%4");
    }
    #[test]
    fn a_sign_in_can_end() {
        let ended = r#"{"error": "invalid_grant", "error_description": "Token has been expired or revoked."}"#;
        assert_eq!((trouble(400, ended), reason(ended).as_str()), (Trouble::Ended, "Token has been expired or revoked."));
        assert_eq!(trouble(401, r#"{"error": "invalid_client"}"#), Trouble::Ended);
        assert_eq!(trouble(503, r#"{"error": "backend_error"}"#), Trouble::Later);
        assert_eq!(pass(ended), None);
        assert_eq!(pass(r#"{"access_token": "ya29.a", "expires_in": 3599, "refresh_token": "1//b", "token_type": "Bearer"}"#), Some(("ya29.a".into(), Some("1//b".into()))));
        assert_eq!(pass(r#"{"access_token": "ya29.a", "expires_in": 3599}"#), Some(("ya29.a".into(), None)));
    }
    #[test]
    fn knows_a_calendar_that_is_not_switched_on() {
        let off = json!({"error": {"code": 403, "message": "Google Calendar API has not been used in project 12 before or it is disabled.",
            "errors": [{"domain": "usageLimits", "reason": "accessNotConfigured"}], "details": [{"@type": "x", "links": []}, {"reason": "SERVICE_DISABLED"}]}});
        assert_eq!(trouble(403, &off.to_string()), Trouble::Off);
        assert_eq!(trouble(403, r#"{"error": {"details": [{"reason": "SERVICE_DISABLED"}]}}"#), Trouble::Off);
        assert!(reason(&off.to_string()).starts_with("Google Calendar API has not been used"));
        let busy = r#"{"error": {"code": 403, "errors": [{"reason": "rateLimitExceeded"}]}}"#;
        assert_eq!((trouble(403, busy), trouble(429, busy), trouble(500, "<html>"), reason("")), (Trouble::Later, Trouble::Later, Trouble::Later, String::new()));
        let not_yours = r#"{"error": {"code": 403, "errors": [{"reason": "forbidden"}]}}"#;
        assert_eq!((trouble(403, not_yours), trouble(404, "")), (Trouble::Missing, Trouble::Missing), "one calendar less, and the others stay");
    }
    #[test]
    fn shows_the_calendars_that_are_ticked() {
        let v = json!({"nextPageToken": "p2", "items": [
            {"id": "ola@example.com", "primary": true, "selected": true}, {"id": "old@example.com"}, {"id": "en.polish#holiday@group.v.calendar.google.com", "selected": true}, {"selected": true}]});
        let c = shown(&v);
        assert_eq!((c.len(), account(&v).as_deref(), next(&v).as_deref()), (2, Some("ola@example.com"), Some("p2")));
        let at = events_at(&c[1], Date::new(2026, 12, 1), Date::new(2027, 1, 1), "");
        assert!(at.starts_with("https://www.googleapis.com/calendar/v3/calendars/en.polish%23holiday%40group.v.calendar.google.com/events?singleEvents=true&"), "{at}");
        assert!(at.contains("&timeMin=2026-12-01T00%3A00%3A00Z&timeMax=2027-01-01T00%3A00%3A00Z&") && !at.contains("pageToken"));
        assert!(events_at("a", Date::new(2026, 12, 1), Date::new(2027, 1, 1), "CjQ=").ends_with("&pageToken=CjQ%3D"));
        assert!(calendars_at("").ends_with("items%28id%2Cprimary%2Cselected%29") && calendars_at("p2").ends_with("&pageToken=p2"));
        assert_eq!((shown(&Value::Null), account(&Value::Null), next(&Value::Null)), (vec![], None, None));
    }
    #[test]
    fn events_by_the_clock_here() {
        let d = Date::new(2026, 12, 28);
        let v = json!({"items": [
            {"status": "confirmed", "summary": " Design\nreview ", "location": "Small room", "start": {"dateTime": "2026-12-28T10:00:00+08:00", "timeZone": "Asia/Taipei"}, "end": {"dateTime": "2026-12-28T11:30:00+08:00"}},
            {"summary": "Trip", "start": {"date": "2026-12-28"}, "end": {"date": "2026-12-31"}, "eventType": "outOfOffice"},
            {"start": {"dateTime": "2026-12-28T05:00:00Z"}, "end": {}}]});
        // An hour ahead of UTC
        let all = events(&v, &|t| t + 3600);
        let event = |title: &str, place: &str, start, end, all_day| Event { title: title.into(), place: place.into(), start, end, all_day, link: None };
        assert_eq!(all[0], event("Design review", "Small room", d.at(3 * 60), d.at(4 * 60 + 30), false));
        assert_eq!(all[1], event("Trip", "", d.at(0), d.add(3).at(0), true));
        assert_eq!(all[2], event("", "", d.at(6 * 60), d.at(6 * 60), false), "a time that is taken, and nothing else is known");
    }
    #[test]
    fn a_video_call_is_one_click_away() {
        let link = |more: Value| {
            let mut e = json!({"summary": "x", "start": {"date": "2026-12-28"}});
            more.as_object().unwrap().iter().for_each(|(k, v)| e[k] = v.clone());
            events(&json!({"items": [e]}), &|t| t)[0].link.clone()
        };
        let calls = json!({"entryPoints": [{"uri": "tel:+48-12-345-67-89"}, {"uri": "https://meet.google.com/abc-defg-hij"}]});
        assert_eq!(link(json!({"conferenceData": calls})).as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        let both = json!({"location": "Room 5, https://us02web.zoom.us/j/123", "conferenceData": calls});
        assert_eq!(link(both).as_deref(), Some("https://us02web.zoom.us/j/123"), "what somebody has written there comes first");
        assert_eq!((link(json!({"location": "https://example.com/map"})), link(json!({}))), (None, None));
    }
    #[test]
    fn leaves_out_what_does_not_take_place() {
        let at = json!({"dateTime": "2026-12-28T10:00:00Z"});
        let with = |more: Value| {
            let mut e = json!({"summary": "x", "start": at, "end": at});
            more.as_object().unwrap().iter().for_each(|(k, v)| e[k] = v.clone());
            events(&json!({"items": [e]}), &|t| t).len()
        };
        assert_eq!(with(json!({"attendees": [{"self": true, "responseStatus": "declined"}]})), 0);
        assert_eq!(with(json!({"attendees": [{"self": true, "responseStatus": "accepted"}, {"responseStatus": "declined"}]})), 1);
        assert_eq!((with(json!({"status": "cancelled"})), with(json!({"eventType": "workingLocation"})), with(json!({"start": {}}))), (0, 0, 0));
        assert_eq!((with(json!({"status": "tentative"})), with(json!({"eventType": "birthday"}))), (1, 1));
    }
}
