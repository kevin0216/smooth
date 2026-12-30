//! Small helpers shared by the other modules.
use crate::Post;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(h: isize) -> HWND {
    HWND(h as _)
}
pub fn id(h: HWND) -> isize {
    h.0 as isize
}
/// Text of a fixed-size, zero-terminated buffer.
pub fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}
/// Take over a string allocated by COM.
pub fn take(p: PWSTR) -> String {
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// fill in `%windir%` and the like
pub fn expand(s: &str) -> String {
    let mut b = vec![0u16; 32_768];
    unsafe { ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut b)) };
    text(&b)
}

/// `%LOCALAPPDATA%\Smooth`, or `SMOOTH_HOME` for tests and portable use.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("SMOOTH_HOME") {
        return p.into();
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(smooth_core::APP)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
const EPOCH: i64 = 11_644_473_600;
/// Seconds of local time for a moment in UTC, daylight saving included.
pub fn to_local(utc: i64) -> i64 {
    unsafe {
        let t = ((utc + EPOCH) * 10_000_000) as u64;
        let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
        let (mut s, mut l, mut out) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        if FileTimeToSystemTime(&ft, &mut s).is_err() || SystemTimeToTzSpecificLocalTime(None, &s, &mut l).is_err() || SystemTimeToFileTime(&l, &mut out).is_err() {
            return utc;
        }
        since_epoch(out)
    }
}
fn since_epoch(t: FILETIME) -> i64 {
    ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as i64 / 10_000_000 - EPOCH
}
pub fn local_now() -> i64 {
    to_local(now())
}

pub fn reg_u32(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) }.is_ok().then_some(v)
}
pub fn reg_bytes(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    unsafe {
        let mut n = 0u32;
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, None, Some(&mut n)).ok().ok()?;
        let mut v = vec![0u8; n as usize];
        RegGetValueW(root, &path, &name, RRF_RT_ANY, None, Some(v.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        v.truncate(n as usize);
        Some(v)
    }
}
/// The names of the keys under a key.
pub fn reg_keys(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            // No key has a longer name.
            let (mut b, mut n) = ([0u16; 256], 256);
            while RegEnumKeyExW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = 256;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
/// when something in a key was last changed (as in `now`)
pub fn reg_changed(root: HKEY, path: &str) -> Option<i64> {
    let (mut k, mut at) = (HKEY::default(), FILETIME::default());
    unsafe {
        RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).ok().ok()?;
        let r = RegQueryInfoKeyW(k, None, None, None, None, None, None, None, None, None, None, Some(&mut at));
        let _ = RegCloseKey(k);
        r.is_ok().then(|| since_epoch(at))
    }
}
pub fn reg_text(root: HKEY, path: &str, name: &str) -> Option<String> {
    let b = reg_bytes(root, path, name)?;
    Some(text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()))
}
/// Live host backdrop blur requires Windows 11 (build 22000+).
pub fn win11() -> bool {
    reg_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.parse::<u32>().ok()).is_some_and(|b| b >= 22000)
}
pub fn reg_set_text(root: HKEY, path: &str, name: &str, value: &str) -> Result<()> {
    let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2).ok() }
}
pub fn reg_set_u32(root: HKEY, path: &str, name: &str, value: u32) -> Result<()> {
    unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name), REG_DWORD.0, Some(&value as *const _ as _), 4).ok() }
}
pub fn reg_delete(root: HKEY, path: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name));
    }
}

/// Removes a key and everything in it.
pub fn reg_delete_tree(root: HKEY, path: &str) {
    unsafe {
        let _ = RegDeleteTreeW(root, &HSTRING::from(path));
    }
}
/// The old eight-letter form of a path, which has no spaces; the path itself where there is none.
pub fn short_path(p: &std::path::Path) -> String {
    let mut b = [0u16; 1024];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(p.as_os_str()), Some(&mut b)) } as usize;
    let long = p.to_string_lossy();
    if n == 0 || n >= b.len() || !long.contains(' ') {
        long.into_owned()
    } else {
        text(&b[..n])
    }
}

/// Whether decimals are written with a comma, as the region settings of Windows have it.
pub fn decimal_comma() -> bool {
    reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sDecimal").is_some_and(|d| d == ",")
}

/// Choices the user made in Windows that the shell follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemLook {
    pub dark: bool,
    pub transparency: bool,
    pub animations: bool,
    pub h24: bool,
    /// The language Windows is in, one of `i18n::locales`.
    pub language: &'static str,
    /// The accent colour of Windows as `0xrrggbb`. Programs with moving wallpapers can keep it in step with the picture.
    pub accent: Option<u32>,
}
/// The language Windows shows itself in, such as `pl-PL`. The region is set on its own there and says nothing about it.
fn ui_language() -> String {
    language_name(unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() })
}
pub(crate) fn language_name(id: u16) -> String {
    let mut name = [0u16; 85];
    unsafe { windows::Win32::Globalization::LCIDToLocaleName(id as u32, Some(&mut name), 0) };
    text(&name)
}
/// The languages of the keyboards the user can switch between.
pub fn typed_languages() -> Vec<String> {
    let mut all = [windows::Win32::UI::Input::KeyboardAndMouse::HKL::default(); 32];
    let n = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(Some(&mut all)) };
    all.iter().take(n.max(0) as usize).map(|k| language_name(k.0 as usize as u16)).collect()
}
pub fn system_look() -> SystemLook {
    const P: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    unsafe {
        let mut anim = BOOL(1);
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anim as *mut _ as _), Default::default());
        let h24 = reg_text(HKEY_CURRENT_USER, r"Control Panel\International", "sShortTime").is_none_or(|f| f.contains('H'));
        SystemLook {
            dark: reg_u32(HKEY_CURRENT_USER, P, "SystemUsesLightTheme") != Some(1),
            transparency: reg_u32(HKEY_CURRENT_USER, P, "EnableTransparency") != Some(0),
            animations: anim.as_bool(),
            h24,
            language: smooth_core::i18n::detect(&ui_language()),
            // Kept as 0xaabbggrr.
            accent: reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\DWM", "AccentColor").map(|c| c.swap_bytes() >> 8),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: isize,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub primary: bool,
}
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<Monitor>);
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, &mut i as *mut _ as _).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let r = i.monitorInfo.rcMonitor;
                out.push(Monitor {
                    id: m.0 as isize,
                    name: text(&i.szDevice),
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                    scale: dx as f32 / 96.0,
                    primary: i.monitorInfo.dwFlags & 1 != 0,
                });
            }
            true.into()
        }
    }
    let mut v: Vec<Monitor> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|m| (!m.primary, m.x, m.y));
    v
}
pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
/// Whether a key was pressed since this was last asked, whoever has the keyboard.
pub fn pressed(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) != 0 }
}
pub fn monitor_at(x: i32, y: i32) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST).0 as isize }
}

/// Open anything the shell can open: a path, a link, `ms-settings:` pages.
pub fn open(target: &str) -> bool {
    run(target, "", false)
}
pub fn run(target: &str, args: &str, admin: bool) -> bool {
    let dir = std::path::Path::new(target).parent().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    unsafe {
        let r = ShellExecuteW(None, if admin { w!("runas") } else { w!("open") }, &HSTRING::from(target), &HSTRING::from(args), &HSTRING::from(dir), SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}
/// Start a program that was typed as in the Run box, which means in the personal folder. If `quiet`, Windows leaves it to
/// the caller to say what went wrong
pub fn run_typed(program: &str, args: &str, admin: bool, quiet: bool) -> Result<()> {
    let [program, args, home] = [program, &expand(args), &std::env::var("USERPROFILE").unwrap_or_default()].map(HSTRING::from);
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | if quiet { SEE_MASK_FLAG_NO_UI } else { 0 },
        // Not everything that can be started calls it "open"
        lpVerb: if admin { w!("runas") } else { PCWSTR::null() },
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: PCWSTR(home.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut i) }
}
/// Open a file with the program that changes such files.
pub fn edit(path: &str) -> bool {
    unsafe { ShellExecuteW(None, w!("edit"), &HSTRING::from(path), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}
/// Show a file selected in its folder.
pub fn reveal(path: &str) {
    run("explorer.exe", &format!("/select,\"{path}\""), false);
}

/// Bring a window to the front and give it the keyboard.
pub fn foreground(w: HWND) {
    unsafe {
        // Windows grants the right to do so to whoever sent the last input. While some games run it takes no input from
        // programs; then only the way Alt+Tab goes is open.
        let nothing = [INPUT { r#type: INPUT_MOUSE, ..Default::default() }];
        if SendInput(&nothing, size_of::<INPUT>() as i32) == 1 {
            let _ = SetForegroundWindow(w);
        } else {
            SwitchToThisWindow(w, true);
        }
    }
}

pub fn thread(name: &str, f: impl FnOnce() + Send + 'static) {
    let r = std::thread::Builder::new().name(name.into()).stack_size(512 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        f();
    });
    if let Err(e) = r {
        eprintln!("cannot start a thread: {e}");
    }
}

/// Do something that others depend on. If it goes wrong, that is noted like every other panic, and the next time may be better.
pub fn safely<T>(f: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

/// something to be done elsewhere
pub type Job = Box<dyn FnOnce() + Send>;
/// a thread that does what it is given, one after the other. If something goes wrong with one of them, the others are done all the same
pub fn worker(name: &str) -> Sender<Job> {
    let (tx, rx) = channel::<Job>();
    thread(name, move || {
        for job in rx {
            safely(job);
        }
    });
    tx
}

/// nobody can see anything: the screens are off, or the session is locked
pub static UNSEEN: AtomicBool = AtomicBool::new(false);
/// how long to wait before looking again at something that does not say when it changes
pub fn pace(ms: u64) -> Duration {
    Duration::from_millis(if UNSEEN.load(Relaxed) { ms * 8 } else { ms })
}

/// a thread that looks whenever it is asked to, and once for several requests
pub fn looker<T: 'static>(name: &str, look: impl Fn() -> T + Send + 'static, post: Post<T>) -> Sender<()> {
    let (tx, rx) = channel();
    thread(name, move || {
        while rx.recv().is_ok() {
            while rx.try_recv().is_ok() {}
            if let Some(seen) = safely(&look) {
                post(seen);
            }
        }
    });
    tx
}

/// wait for word from another thread, but not for longer than that
pub fn wait<T>(rx: &Receiver<T>, time: Duration) -> Option<T> {
    let since = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(v) => return Some(v),
            Err(RecvTimeoutError::Timeout) if since.elapsed() < time => unsafe {
                // It may be waiting for one of our windows itself. This lets them answer, and nothing else
                let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            },
            Err(_) => return None,
        }
    }
}

/// what a program that has panicked ends with (the guard starts it again)
pub const PANIC: u32 = 101;

/// the window of the interface that hears about everything
pub static HOST: AtomicIsize = AtomicIsize::new(0);
/// whether the interface has not looked at anything for seconds, although something is waiting for it
pub fn stuck() -> bool {
    let h = HOST.load(Relaxed);
    h != 0 && unsafe { IsHungAppWindow(hwnd(h)) }.as_bool()
}

/// an answer of Windows that takes its time, as in `answer(|f| Radio::GetRadiosAsync()?.when(f))`. A service that hangs
/// never gives one, and must not keep the thread that has asked
pub fn answer<T: 'static>(ask: impl FnOnce(Box<dyn FnOnce(Result<T>) + Send>) -> Result<()>) -> Result<T> {
    answer_within(Duration::from_secs(15), ask)
}
/// the same for what may take longer than usual
pub fn answer_within<T: 'static>(time: Duration, ask: impl FnOnce(Box<dyn FnOnce(Result<T>) + Send>) -> Result<()>) -> Result<T> {
    struct Sent<T>(T);
    // Our threads and the one that brings the answer share their objects, see `thread`
    unsafe impl<T> Send for Sent<T> {}
    let (tx, rx) = channel();
    ask(Box::new(move |r| drop(tx.send(Sent(r)))))?;
    rx.recv_timeout(time).map_or_else(|_| Err(ERROR_TIMEOUT.into()), |r| r.0)
}

/// ask again for about a minute (Smooth is there before some services of Windows are)
pub fn patiently<T>(ask: impl Fn() -> Result<T>) -> Option<T> {
    [0, 1, 2, 4, 8, 16, 32].into_iter().find_map(|s| {
        std::thread::sleep(Duration::from_secs(s));
        ask().ok()
    })
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024u32);
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// SHA-256 in small hexadecimal letters; empty if Windows cannot say.
pub fn sha256(b: &[u8]) -> String {
    digest(b).iter().flatten().map(|b| format!("{b:02x}")).collect()
}
/// the bytes of the same
pub fn digest(b: &[u8]) -> Option<[u8; 32]> {
    use windows::Win32::Security::Cryptography::*;
    let mut sum = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut sum) }.is_ok().then_some(sum)
}
/// bytes nobody can guess
pub fn random() -> Result<[u8; 32]> {
    use windows::Win32::Security::Cryptography::*;
    let mut b = [0u8; 32];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?;
    Ok(b)
}
/// lock something up, so that only the same account of Windows can read it again
pub fn seal(b: &[u8]) -> Result<Vec<u8>> {
    use windows::Win32::Security::Cryptography::*;
    boxed(b, |from, to| unsafe { CryptProtectData(from, w!("Smooth"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, to) })
}
pub fn unseal(b: &[u8]) -> Result<Vec<u8>> {
    use windows::Win32::Security::Cryptography::*;
    boxed(b, |from, to| unsafe { CryptUnprotectData(from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, to) })
}
type Blob = windows::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB;
fn boxed(b: &[u8], f: impl FnOnce(&Blob, &mut Blob) -> Result<()>) -> Result<Vec<u8>> {
    let mut to = Blob::default();
    f(&Blob { cbData: b.len() as u32, pbData: b.as_ptr() as _ }, &mut to)?;
    unsafe {
        let out = if to.cbData == 0 { vec![] } else { std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec() };
        LocalFree(Some(HLOCAL(to.pbData as _)));
        Ok(out)
    }
}
pub fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Seconds since the last key press or mouse move.
pub fn idle_seconds() -> u32 {
    unsafe {
        let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let _ = GetLastInputInfo(&mut i);
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) / 1000
    }
}

pub fn user_name() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    unsafe {
        let (mut b, mut n) = ([0u16; 256], 256u32);
        if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) && n > 0 {
            return text(&b);
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}
/// the account picture as a file, if there is one (Windows keeps it in many sizes)
pub fn user_picture() -> Option<String> {
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::*;
    let key = unsafe {
        // Room for the longest name an account can have
        let (mut token, mut user, mut n, mut sid) = (HANDLE::default(), [0u64; 12], 0, PWSTR::null());
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let read = GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr() as _), size_of_val(&user) as u32, &mut n);
        let _ = CloseHandle(token);
        read.ok()?;
        ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut sid).ok()?;
        let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\{}", sid.display());
        LocalFree(Some(HLOCAL(sid.0 as _)));
        key
    };
    // Which sizes there are depends on the version of Windows
    [192, 208, 240, 448, 96].iter().filter_map(|px| reg_text(HKEY_LOCAL_MACHINE, &key, &format!("Image{px}"))).find(|p| std::path::Path::new(p).is_file())
}

pub mod session {
    //! Lock, sleep, sign out, restart, shut down.
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Power::*;
    use windows::Win32::System::Shutdown::*;
    use windows::Win32::System::Threading::*;

    pub fn lock() {
        unsafe {
            let _ = LockWorkStation();
        }
    }
    pub fn sign_out() {
        unsafe {
            let _ = ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    fn allow() -> Result<()> {
        unsafe {
            let mut t = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t)?;
            let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut p.Privileges[0].Luid)?;
            p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let r = AdjustTokenPrivileges(t, false, Some(&p), 0, None, None);
            let _ = CloseHandle(t);
            r
        }
    }
    pub fn sleep() {
        let _ = allow();
        std::thread::spawn(|| unsafe { SetSuspendState(false, false, false) });
    }
    pub fn restart() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_REBOOT | EWX_RESTARTAPPS, SHTDN_REASON_FLAG_PLANNED);
        }
    }
    pub fn shut_down() {
        let _ = allow();
        unsafe {
            let _ = ExitWindowsEx(EWX_POWEROFF | EWX_HYBRID_SHUTDOWN, SHTDN_REASON_FLAG_PLANNED);
        }
    }
}

/// Hand memory that was freed, but kept at hand by the heaps, back to the system.
pub fn give_back() {
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::SystemServices::*;
    let how = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    unsafe {
        let _ = HeapSetInformation(None, HeapOptimizeResources, Some(&how as *const _ as _), size_of_val(&how));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_looks_goes_on_after_a_look_that_went_wrong() {
        use std::sync::{atomic::AtomicU32, Arc, Mutex};
        let (tx, rx) = channel();
        let (n, tx) = (AtomicU32::new(0), Mutex::new(tx));
        let look = move || match n.fetch_add(1, Relaxed) {
            0 => panic!("on purpose"),
            n => n,
        };
        let ask = looker("test", look, Arc::new(move |n| tx.lock().unwrap().send(n).unwrap()));
        ask.send(()).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        ask.send(()).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(1));
    }
    #[test]
    fn an_answer_arrives_or_says_why_not() {
        let known = std::env::temp_dir().canonicalize().unwrap();
        let folder = |p: &str| super::answer(|f| windows::Storage::StorageFolder::GetFolderFromPathAsync(&p.into())?.when(f));
        assert!(folder(known.to_string_lossy().trim_start_matches(r"\\?\")).is_ok());
        assert!(folder(r"C:\There is no such folder").is_err());
    }
    #[test]
    fn knows_the_language_of_windows() {
        let name = super::ui_language();
        assert!(name.len() >= 2 && name.is_ascii(), "{name}");
    }
    #[test]
    fn sums() {
        assert_eq!(super::sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    #[test]
    fn what_is_locked_up_can_only_be_read_with_the_lock() {
        let (secret, sealed) = (b"nobody should read this", super::seal(b"nobody should read this").unwrap());
        assert!(!sealed.windows(6).any(|w| w == &secret[..6]));
        assert_eq!(super::unseal(&sealed).unwrap(), secret);
        assert_eq!(super::unseal(&super::seal(b"").unwrap()).unwrap(), b"");
        let mut broken = sealed.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(super::unseal(&broken).is_err() && super::unseal(secret).is_err() && super::unseal(b"").is_err());
        assert_ne!(super::random().unwrap(), super::random().unwrap());
    }
}
