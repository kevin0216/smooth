//! Signing in with Google, and asking for the calendars of that account. The password stays between the browser and Google. What the
//! browser brings back is kept in the folder of Smooth, locked up by Windows.
use crate::acts::At;
use crate::app::{file, App, Tick};
use crate::jobs::{Link, Msg, CALENDARS};
use crate::state::{Act, Google, Sign, Source};
use crate::views::topic;
use serde_json::Value;
use smooth_core::date::Date;
use smooth_core::google::{self as say, Back, Key, Trouble};
use smooth_core::i18n::{language_code, tr};
use smooth_core::ics::Event;
use smooth_core::store::write_atomic;
use smooth_platform::{util, web};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::w;

/// how long somebody may take to sign in
const PATIENCE: Duration = Duration::from_secs(5 * 60);
/// more calendars than anybody has, and more pages than one of them
const MOST: usize = 100;
/// When its calendar was switched on, it takes Google some minutes to notice. In milliseconds, the next one last
const SOON: [u64; 4] = [240_000, 120_000, 60_000, 30_000];

/// Goes on whenever somebody signs in or out. What was begun before that must not leave anything behind
static TURN: Mutex<u64> = Mutex::new(0);
fn turn() -> MutexGuard<'static, u64> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}
fn next_turn() -> u64 {
    let mut t = turn();
    *t += 1;
    *t
}

fn place() -> PathBuf {
    file("google.key")
}
/// the answers of last time, for when nobody can be asked
fn copy() -> PathBuf {
    file("calendars").join("google.json")
}
fn read(p: &Path) -> Option<Key> {
    serde_json::from_slice(&util::unseal(&std::fs::read(p).ok()?).ok()?).ok()
}
fn keep(p: &Path, k: &Key) -> Result<(), String> {
    let sealed = util::seal(&serde_json::to_vec(k).map_err(|e| e.to_string())?).map_err(|e| e.message())?;
    write_atomic(p, &sealed).map_err(|e| e.to_string())
}
/// how things were when Smooth ended
pub fn known() -> Google {
    match read(&place()) {
        None => Google::None,
        Some(k) if k.token.is_empty() => Google::Key,
        Some(k) => Google::In(k.name),
    }
}

/// what the calendars that are ticked have between two days, page by page, and whose they are
fn fetch(key: &Key, (from, to): (Date, Date)) -> Result<(Vec<Value>, String), Trouble> {
    let said = |r: windows::core::Result<(u32, String)>| match r {
        Ok((200, text)) => Ok(text),
        Ok((status, text)) => Err(say::trouble(status, &text)),
        Err(_) => Err(Trouble::Later),
    };
    let (pass, _) = said(web::ask(say::TOKEN, None, Some(&key.again()))).and_then(|t| say::pass(&t).ok_or(Trouble::Later))?;
    let pages = |at: &dyn Fn(&str) -> String| -> Result<Vec<Value>, Trouble> {
        let (mut all, mut page) = (vec![], Some(String::new()));
        while let Some(p) = page.filter(|_| all.len() < MOST) {
            let v = said(web::ask(&at(&p), Some(&pass), None)).and_then(|t| serde_json::from_str(&t).map_err(|_| Trouble::Later))?;
            page = say::next(&v);
            all.push(v);
        }
        Ok(all)
    };
    let calendars = pages(&say::calendars_at)?;
    let mut events = vec![];
    for c in calendars.iter().flat_map(say::shown).take(MOST) {
        match pages(&|page| say::events_at(&c, from, to, page)) {
            Err(Trouble::Missing) => {}
            v => events.extend(v?),
        }
    }
    Ok((events, calendars.iter().find_map(say::account).unwrap_or_default()))
}
fn events(pages: &[Value]) -> Vec<Event> {
    pages.iter().flat_map(|p| say::events(p, &util::to_local)).collect()
}

/// Look for what the account has between two days. If it does not answer, what it had the last time stays
pub fn look(link: &Link, days: (Date, Date)) {
    if let Some(key) = read(&place()).filter(|k| !k.token.is_empty()) {
        let begun = *turn();
        let found = fetch(&key, days);
        done(link, key, begun, found);
    }
}
fn done(link: &Link, mut key: Key, begun: u64, found: Result<(Vec<Value>, String), Trouble>) {
    let now = turn();
    if *now != begun {
        return;
    }
    let (events, state) = match found {
        Ok((pages, name)) => {
            let _ = serde_json::to_vec(&pages).map(|b| write_atomic(&copy(), &b));
            if key.name != name {
                key.name = name;
                let _ = keep(&place(), &key);
            }
            (events(&pages), Google::In(key.name))
        }
        Err(why) => {
            let last: Vec<Value> = std::fs::read(copy()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            let state = match why {
                Trouble::Ended => Google::Ended,
                Trouble::Off => Google::Off,
                Trouble::Missing | Trouble::Later => Google::In(key.name),
            };
            (events(&last), state)
        }
    };
    link.send(Msg::Events(CALENDARS.now(), Source::Google, Some(events)));
    link.send(Msg::Google(state));
}

/// Let somebody sign in with the browser. It comes back to an address that is only there until then, and only on this computer
fn sign_in(link: &Link, mut key: Key, before: Google) {
    let (link, begun) = (link.clone(), next_turn());
    util::thread("google", move || {
        let mut browser = None;
        let got = token(&key, &mut browser, &|| *turn() == begun).and_then(|t| {
            // Somebody may have stopped it in the meantime
            let now = turn();
            if *now != begun {
                return Err(String::new());
            }
            key.token = t;
            keep(&place(), &key)
        });
        let (title, text, more) = match got {
            Ok(()) => {
                let found = fetch(&key, crate::jobs::days());
                let off = matches!(found, Err(Trouble::Off)).then(|| (tr("Switch it on"), key.switch_on()));
                done(&link, key, begun, found);
                (tr("Signed in"), if off.is_some() { tr("The Google Calendar API is switched off for this key") } else { tr("This page can be closed now") }.into(), off)
            }
            Err(why) => {
                if *turn() == begun {
                    link.send(Msg::Google(before));
                }
                (tr("That did not work"), why, None)
            }
        };
        if let Some(mut b) = browser {
            tell(&mut b, "200 OK", &page(title, &text, more));
        }
    });
}

/// what Google gives for signing in, or why there is nothing
fn token(key: &Key, browser: &mut Option<TcpStream>, on: &dyn Fn() -> bool) -> Result<String, String> {
    let letters = || util::random().map(|b| say::base64url(&b)).map_err(|e| e.message());
    let here = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let back = format!("http://127.0.0.1:{}", here.local_addr().map_err(|e| e.to_string())?.port());
    let (state, known) = (letters()?, letters()?);
    let proof = util::digest(known.as_bytes()).map(|d| say::base64url(&d)).unwrap_or_default();
    util::open(&key.page(&back, &state, &proof));
    let (b, answer) = wait_for(&here, &state, on).ok_or_else(String::new)?;
    *browser = Some(b);
    let code = match answer {
        Back::Code(c) => c,
        Back::Refused(why) => return Err(why),
    };
    let (status, text) = web::ask(say::TOKEN, None, Some(&key.trade(&code, &known, &back))).map_err(|e| e.message())?;
    match say::pass(&text) {
        Some((_, Some(token))) if status == 200 => Ok(token),
        _ => Err(say::reason(&text)),
    }
}

/// The browser, as soon as it comes back, and what it brings. It may ask for a small picture first
fn wait_for(here: &TcpListener, state: &str, on: &dyn Fn() -> bool) -> Option<(TcpStream, Back)> {
    here.set_nonblocking(true).ok()?;
    let since = Instant::now();
    while on() && since.elapsed() < PATIENCE {
        let Ok((mut b, _)) = here.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        match say::back(&hear(&mut b), state) {
            Some(answer) => return Some((b, answer)),
            None => tell(&mut b, "404 Not Found", ""),
        }
    }
    None
}
fn hear(b: &mut TcpStream) -> String {
    let moment = Some(Duration::from_secs(2));
    let _ = b.set_nonblocking(false).and_then(|_| b.set_read_timeout(moment)).and_then(|_| b.set_write_timeout(moment));
    let (mut all, mut part) = (vec![], [0u8; 2048]);
    while all.len() < 32 * 1024 && !all.windows(4).any(|w| w == b"\r\n\r\n") {
        match b.read(&mut part) {
            Ok(n) if n > 0 => all.extend_from_slice(&part[..n]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&all).into_owned()
}
fn tell(b: &mut TcpStream, status: &str, page: &str) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", page.len());
    let _ = b.write_all(head.as_bytes()).and_then(|_| b.write_all(page.as_bytes())).and_then(|_| b.flush());
}
/// what the browser shows in the end
fn page(title: &str, text: &str, link: Option<(&str, String)>) -> String {
    let plain = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let link = link.map(|(name, to)| format!("<p><a href=\"{}\">{}</a></p>", plain(&to), plain(name))).unwrap_or_default();
    format!(
        "<!doctype html><html lang=\"{}\"><meta charset=\"utf-8\"><title>{}</title><style>:root{{color-scheme:light dark}}body{{font:16px/1.6 \"Segoe UI Variable Text\",\"Segoe UI\",sans-serif;\
         display:grid;place-content:center;min-height:90vh;margin:0 24px;text-align:center}}h1{{font-size:28px;font-weight:600;margin:0}}</style><h1>{}</h1><p>{}</p>{link}</html>",
        language_code(),
        smooth_core::APP,
        plain(title),
        plain(text)
    )
}

/// let somebody choose the file Google has made
fn choose(link: &Link) {
    let link = link.clone();
    util::thread("google", move || {
        let Some(path) = crate::pick::file(tr("Key from Google"), w!("*.json")) else { return };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        link.send(match Key::read(text.trim_start_matches('\u{feff}')) {
            Some(k) => Msg::GoogleKey(k),
            None => Msg::Say(tr("This is not the key of a desktop app").into(), path.rsplit('\\').next().unwrap_or_default().into()),
        });
    });
}

impl App {
    pub fn google(&mut self, what: Sign, at: At) {
        match what {
            Sign::Choose => {
                self.close(false);
                choose(&self.link);
            }
            Sign::In => {
                if let Some(k) = read(&place()) {
                    self.ask_google(k);
                }
            }
            Sign::SwitchOn => {
                self.look_soon();
                self.act(Act::Url(read(&place()).unwrap_or_default().switch_on()), at);
            }
            Sign::Stop => {
                next_turn();
                self.st.google = known();
            }
            Sign::Out | Sign::Forget => {
                next_turn();
                let old = read(&place()).filter(|k| !k.token.is_empty());
                let key = old.clone().map(|k| Key { token: String::new(), name: String::new(), ..k });
                let kept = what == Sign::Out && key.is_some_and(|k| keep(&place(), &k).is_ok());
                if !kept {
                    let _ = std::fs::remove_file(place());
                }
                let _ = std::fs::remove_file(copy());
                if let Some(k) = old {
                    util::thread("google", move || drop(web::ask(say::REVOKE, None, Some(&k.leave()))));
                }
                self.st.google = known();
                self.st.events_from(Source::Google, vec![]);
            }
        }
        self.dirty |= topic::VIEW | topic::AGENDA;
    }
    /// The key is there. The rest happens in the browser
    fn ask_google(&mut self, k: Key) {
        self.expect();
        self.close(false);
        let before = std::mem::replace(&mut self.st.google, Google::Asking);
        // Whoever stops a second attempt has not lost the first one
        sign_in(&self.link, k, if before == Google::Asking { known() } else { before });
        self.dirty |= topic::VIEW;
    }
    pub fn new_google_key(&mut self, k: Key) {
        match keep(&place(), &k) {
            Ok(()) => {
                self.st.google = Google::Key;
                self.ask_google(k);
            }
            Err(e) => self.say(tr("That did not work"), &e),
        }
    }
    fn look_soon(&mut self) {
        self.calendars_again = SOON.to_vec();
        self.look_again();
    }
    fn look_again(&mut self) {
        if let Some(ms) = self.calendars_again.pop() {
            self.later(Tick::Calendars, ms);
        }
    }
    /// how it went, in the browser or half an hour later
    pub fn google_is(&mut self, now: Google) {
        let before = std::mem::replace(&mut self.st.google, now);
        match (&before, &self.st.google) {
            (Google::Asking, Google::In(name)) => self.say(tr("Signed in"), &name.clone()),
            (b, Google::Ended) if *b != Google::Ended => self.say(tr("Google wants you to sign in again"), ""),
            (Google::Asking, Google::Off) => self.look_soon(),
            (_, Google::Off) => self.look_again(),
            _ => {}
        }
        self.dirty |= topic::VIEW | topic::AGENDA;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(port: u16, what: &str) -> String {
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        s.write_all(format!("{what} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes()).unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).unwrap();
        all
    }
    #[test]
    fn the_browser_comes_back_with_the_code() {
        let here = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = here.local_addr().unwrap().port();
        let browser = std::thread::spawn(move || {
            // One that says nothing, one for the picture, and one from somebody else
            drop(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap());
            assert!(get(port, "GET /favicon.ico").starts_with("HTTP/1.1 404"));
            assert!(get(port, "GET /?state=other&code=1").starts_with("HTTP/1.1 404"));
            get(port, "GET /?state=s&code=4%2Fx")
        });
        let (mut b, answer) = wait_for(&here, "s", &|| true).unwrap();
        assert_eq!(answer, Back::Code("4/x".into()));
        tell(&mut b, "200 OK", &page("Signed in", "a < b & \"c\"", Some(("On", "https://x.y/?a=1&b=2".into()))));
        drop(b);
        let seen = browser.join().unwrap();
        assert!(seen.starts_with("HTTP/1.1 200 OK\r\n") && seen.contains("<h1>Signed in</h1><p>a &lt; b &amp; &quot;c&quot;</p><p><a href=\"https://x.y/?a=1&amp;b=2\">On</a></p>"), "{seen}");
        let length: usize = seen.split("Content-Length: ").nth(1).unwrap().split("\r\n").next().unwrap().parse().unwrap();
        assert_eq!(length, seen.split("\r\n\r\n").nth(1).unwrap().len());
    }
    #[test]
    fn nobody_waits_for_a_browser_that_is_not_wanted_any_more() {
        let here = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let (since, left) = (Instant::now(), std::cell::Cell::new(3));
        assert!(wait_for(&here, "s", &|| left.replace(left.get() - 1) > 0).is_none());
        assert!(since.elapsed() < Duration::from_secs(5));
    }
    #[test]
    fn a_key_is_kept_where_others_cannot_read_it() {
        let p = std::env::temp_dir().join(format!("smooth-google-{}.key", std::process::id()));
        let k = Key { id: "12-ab".into(), secret: "GOCSPX-x".into(), token: "1//secret".into(), name: "ola@example.com".into(), ..Default::default() };
        keep(&p, &k).unwrap();
        let raw = String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned();
        assert!(!raw.contains("secret") && !raw.contains("ola@") && !raw.contains("GOCSPX"));
        assert_eq!(read(&p), Some(k));
        std::fs::write(&p, "something else").unwrap();
        assert_eq!(read(&p), None);
        std::fs::remove_file(&p).unwrap();
        assert_eq!(read(&p), None);
    }
}
