//! Fetching documents, and new versions of the program, and talking to services one has signed in with.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::{ERROR_FILE_TOO_LARGE, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    get_up_to(url, LIMIT)
}
/// The same for what may be longer.
pub fn get_up_to(url: &str, limit: usize) -> Result<String> {
    fetch(url, limit, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Only the part of a page that its own scripts would ask for, where a site tells them apart
pub fn part(url: &str) -> Result<String> {
    fetch_as(url, "X-Requested-With: XMLHttpRequest\r\n", LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// What is longer than `limit` bytes is an error: a part of it could be taken for the whole. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    fetch_as(url, "", limit, so_far)
}
fn fetch_as(url: &str, headers: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let r = Request::new(url, w!("GET"))?;
    match r.send(headers, "")? {
        200 => r.read(limit, so_far),
        code => Err(Error::new(status(code), format!("HTTP {code}"))),
    }
}
/// What a server says, whatever that is: its status and the text. With a `form` it is told something first. A `pass` is meant for this
/// server alone, so nobody is followed to another one
pub fn ask(url: &str, pass: Option<&str>, form: Option<&str>) -> Result<(u32, String)> {
    converse(url, pass, form.map(|f| ("application/x-www-form-urlencoded", f)), None).map(|a| (a.code, a.text))
}
/// what a server that is asked again and again answers
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub code: u32,
    pub text: String,
    /// when that has changed last, in words to be repeated the next time
    pub changed: Option<String>,
    /// for how many seconds it wants to be left alone
    pub rest: Option<u64>,
}
/// The same with a text of any kind, and only for what has changed `since` then
pub fn converse(url: &str, pass: Option<&str>, tell: Option<(&str, &str)>, since: Option<&str>) -> Result<Answer> {
    exchange(if tell.is_some() { w!("POST") } else { w!("GET") }, url, pass, tell, since)
}
/// Has a server put this text, which is JSON, in the place of what is there, or without a text remove that
pub fn change(url: &str, pass: &str, to: Option<&str>) -> Result<Answer> {
    exchange(if to.is_some() { w!("PUT") } else { w!("DELETE") }, url, Some(pass), to.map(|t| ("application/json", t)), None)
}
fn exchange(verb: PCWSTR, url: &str, pass: Option<&str>, tell: Option<(&str, &str)>, since: Option<&str>) -> Result<Answer> {
    if pass.is_some_and(|p| !p.bytes().all(|b| b.is_ascii_graphic())) || since.is_some_and(|s| !s.bytes().all(|b| b.is_ascii_graphic() || b == b' ')) {
        return Err(E_INVALIDARG.into());
    }
    let r = Request::new(url, verb)?;
    unsafe { WinHttpSetOption(Some(r.request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()))? };
    let headers = [("Authorization: Bearer", pass), ("Content-Type:", tell.map(|t| t.0)), ("If-Modified-Since:", since)];
    let headers: String = headers.iter().filter_map(|(k, v)| Some(format!("{k} {}\r\n", (*v)?))).collect();
    let code = r.send(&headers, tell.map_or("", |t| t.1))?;
    let (changed, rest) = (r.header(w!("Last-Modified")), r.header(w!("X-Poll-Interval")).and_then(|s| s.parse().ok()));
    Ok(Answer { code, text: String::from_utf8_lossy(&r.read(LIMIT, |_| {})?).into_owned(), changed, rest })
}

/// closed in this order
struct Request {
    request: Handle,
    _server: Handle,
    _session: Handle,
}
impl Request {
    fn new(url: &str, verb: PCWSTR) -> Result<Request> {
        let wide: Vec<u16> = url.encode_utf16().collect();
        // A length of 0 tells WinHTTP to look for a terminating NUL, which wide does not have.
        if wide.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        unsafe { WinHttpCrackUrl(&wide, 0, &mut u)? };
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: the host pointer lies inside wide, which outlives this block.
        let (host, after) = unsafe {
            let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
            (HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize)), after)
        };
        let path = HSTRING::from_wide(&request_path(&wide[after..]));
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        unsafe {
            let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
            // No compression: with it, reading fails on some machines, and the documents are small.
            let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
            let r = Handle::new(WinHttpOpenRequest(c.0, verb, &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
            Ok(Request { request: r, _server: c, _session: s })
        }
    }
    /// what it is answered with
    fn send(&self, headers: &str, body: &str) -> Result<u32> {
        let (r, headers) = (self.request.0, headers.encode_utf16().collect::<Vec<_>>());
        let (mut code, mut n) = (0u32, 4u32);
        unsafe {
            WinHttpSendRequest(r, (!headers.is_empty()).then_some(&headers[..]), (!body.is_empty()).then_some(body.as_ptr() as _), body.len() as u32, body.len() as u32, 0)?;
            WinHttpReceiveResponse(r, std::ptr::null_mut())?;
            WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        }
        Ok(code)
    }
    /// something the answer says about itself
    fn header(&self, name: PCWSTR) -> Option<String> {
        let mut b = [0u16; 128];
        let mut n = size_of_val(&b) as u32;
        unsafe { WinHttpQueryHeaders(self.request.0, WINHTTP_QUERY_CUSTOM, name, Some(b.as_mut_ptr() as _), &mut n, std::ptr::null_mut()) }.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize / 2]))
    }
    fn read(&self, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            unsafe { WinHttpReadData(self.request.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)? };
            if n == 0 {
                break;
            }
            if out.len() + n as usize > limit {
                return Err(ERROR_FILE_TOO_LARGE.into());
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
        assert!(ask("http://example.com/a", Some("a"), None).is_err());
        assert!(ask("https://example.com/a", Some("a\r\nCookie: b"), None).is_err(), "nothing else gets in with a pass");
        assert!(converse("https://example.com/a", None, None, Some("Wed\r\nCookie: b")).is_err());
        assert!(change("http://example.com/a", "a", None).is_err() && change("https://example.com/a", "a\r\nCookie: b", Some("{}")).is_err());
    }
    #[test]
    #[ignore = "goes online"]
    fn a_server_tells_when_something_has_changed() {
        let a = converse("https://www.iana.org/robots.txt", None, None, None).unwrap();
        assert!(a.code == 200 && a.text.contains("User-agent"), "{}", a.code);
        let again = converse("https://www.iana.org/robots.txt", None, None, a.changed.as_deref()).unwrap();
        assert_eq!((again.code, again.text.as_str(), a.changed.is_some()), (304, "", true));
    }
    #[test]
    #[ignore = "goes online"]
    fn a_refusal_is_an_answer_too() {
        let (code, text) = ask("https://oauth2.googleapis.com/token", None, Some("client_id=a&client_secret=b&grant_type=refresh_token&refresh_token=c")).unwrap();
        assert!(code == 401 && text.contains("invalid_client"), "{code} {text}");
        let (code, text) = ask("https://www.googleapis.com/calendar/v3/users/me/calendarList", Some("a"), None).unwrap();
        assert!(code == 401 && text.contains("authError"), "{code} {text}");
    }
}
