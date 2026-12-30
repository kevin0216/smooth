//! Connection, Wi-Fi networks, Bluetooth, mobile data, airplane mode.
use crate::util::answer;
use crate::Post;
use smooth_core::mobile::{sum_up, Line, Mobile};
use smooth_core::wifi::{self, Login, Method};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Registry::{RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET};

/// what somebody has to have to join a network
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Wants {
    #[default]
    Nothing,
    Password,
    /// a name and a password of their own, in companies and schools
    Login,
    /// a certificate, or something else only Windows can ask for
    Other,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub wants: Wants,
    /// people who are with one of its providers get in everywhere (also called Hotspot 2.0)
    pub passpoint: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}
/// a network that is being joined
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Joining {
    pub ssid: String,
    /// it takes so long that Windows may be asking something
    pub asks: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub online: bool,
    /// Name of the connection; the network's name on Wi-Fi, the provider's on mobile data.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// None: this computer has no modem
    pub mobile: Option<Mobile>,
    /// None: it has no radio at all
    pub airplane: Option<bool>,
    pub networks: Vec<Wifi>,
    pub scanning: bool,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    pub joining: Option<Joining>,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for Wi-Fi networks.
    Scan,
    Scanned(Instant),
    /// List paired Bluetooth devices.
    Devices,
    WifiPower(bool),
    BluetoothPower(bool),
    MobilePower(bool),
    Airplane(bool),
    Connect(String, Option<Login>),
    /// See whether joining this network has worked; so many looks are left, and whether to forget on failure.
    Check(String, u8, bool),
    /// see whether signing in, begun then, is still going on
    Wait(Instant),
    /// it has come to an end, and this is whether it has worked
    Joined(Instant, bool),
    Disconnect,
}

fn radios() -> Vec<Radio> {
    answer(|f| Radio::GetRadiosAsync()?.when(f)).map(|v| v.into_iter().collect()).unwrap_or_default()
}
fn radio(all: &[Radio], kind: RadioKind) -> Option<&Radio> {
    all.iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}
/// hear when one of them is switched, for as long as they are kept
fn listen(all: &[Radio], own: &Sender<Cmd>) {
    for r in [RadioKind::WiFi, RadioKind::Bluetooth, RadioKind::MobileBroadband].into_iter().filter_map(|k| radio(all, k)) {
        let send = own.clone();
        let _ = r.StateChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
    }
}
/// switch one of them, and say whether it let itself be switched
fn power(kind: RadioKind, on: bool) -> bool {
    let _ = answer(|f| Radio::RequestAccessAsync()?.when(f));
    let to = if on { RadioState::On } else { RadioState::Off };
    radio(&radios(), kind).is_some_and(|r| answer(|f| r.SetStateAsync(to)?.when(f)).is_ok_and(|s| s == RadioAccessStatus::Allowed))
}

/// where Windows keeps airplane mode
const AIRPLANE: &str = r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState";
fn airplane() -> bool {
    crate::util::reg_u32(HKEY_LOCAL_MACHINE, AIRPLANE, "") == Some(1)
}
/// has it been switched a moment ago?
pub(crate) fn airplane_lately() -> bool {
    crate::util::reg_changed(HKEY_LOCAL_MACHINE, AIRPLANE).is_some_and(|at| crate::util::now() - at <= SWITCHING.as_secs() as i64)
}
/// hear when it is switched, by whatever means
fn watch_airplane(own: Sender<Cmd>) {
    crate::util::thread("airplane", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(AIRPLANE), None, KEY_NOTIFY, &mut k).is_err() {
            return;
        }
        // Does not return before something has changed
        while RegNotifyChangeKeyValue(k, false, REG_NOTIFY_CHANGE_LAST_SET, None, false).is_ok() && own.send(Cmd::Refresh).is_ok() {}
        let _ = RegCloseKey(k);
    });
}
/// the switch for all radios at once (not documented, so nothing is taken for granted)
#[interface("db3afbfb-08e6-46c6-aa70-bf9a34c30ab7")]
unsafe trait IRadioManager: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn allow(&self, radios: BOOL) -> HRESULT;
}
const MANAGER: GUID = GUID::from_u128(0x581333f6_28db_41be_bc7a_ff201f12f3f6);
/// how long the radios may take
const SWITCHING: Duration = Duration::from_secs(3);
fn fly(on: bool) -> Result<()> {
    unsafe { CoCreateInstance::<_, IRadioManager>(&MANAGER, None, CLSCTX_ALL)?.allow((!on).into()).ok() }
}

fn status(n: &mut Net) {
    (n.online, n.name, n.wireless, n.bars) = (false, String::new(), false, 0);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    n.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = if p.IsWwanConnectionProfile().unwrap_or(false) {
        // Windows may name such a connection after the number of the SIM, which is nobody's business
        n.mobile.as_ref().map(|m| m.name.clone()).unwrap_or_default()
    } else {
        p.ProfileName().map(|s| s.to_string()).unwrap_or_default()
    };
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
}

/// state of the modem (None: there is none)
fn mobile(all: &[Radio]) -> Option<Mobile> {
    let on = radio(all, RadioKind::MobileBroadband)?.State().is_ok_and(|s| s == RadioState::On);
    let used = NetworkInformation::GetInternetConnectionProfile().and_then(|p| p.IsWwanConnectionProfile()).unwrap_or(false);
    let lines: Vec<_> = NetworkInformation::GetConnectionProfiles().map(|all| all.into_iter().filter_map(|p| line(&p)).collect()).unwrap_or_default();
    Some(sum_up(on, used, &lines))
}
/// one of its connections (None: it goes through something else)
fn line(p: &ConnectionProfile) -> Option<Line> {
    use WwanNetworkRegistrationState as State;
    if !p.IsWwanConnectionProfile().ok()? {
        return None;
    }
    let d = p.WwanConnectionProfileDetails().ok()?;
    let state = d.GetNetworkRegistrationState().unwrap_or_default();
    Some(Line {
        names: p.GetNetworkNames().map(|all| all.into_iter().map(|n| n.to_string()).collect()).unwrap_or_default(),
        provider: d.HomeProviderId().map(|id| id.to_string()).unwrap_or_default(),
        registered: matches!(state, State::Home | State::Roaming | State::Partner),
        roaming: state == State::Roaming,
        class: d.GetCurrentDataClass().map_or(0, |c| c.0),
        bars: p.GetSignalBars().and_then(|b| b.Value()).ok(),
        connected: p.GetNetworkConnectivityLevel().is_ok_and(|l| l != NetworkConnectivityLevel::None),
    })
}

struct Entry {
    wifi: Wifi,
    /// how well its profile fits among several: whether it is in use, and at home there
    fits: (bool, bool),
    auth: DOT11_AUTH_ALGORITHM,
    cipher: DOT11_CIPHER_ALGORITHM,
}
/// a network about to be joined
struct Plan {
    profile: String,
    signs_in: bool,
    /// nobody knew it before, so it goes again if this does not work
    forget: bool,
}
struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let ifaces = std::slice::from_raw_parts((*l).InterfaceInfo.as_ptr(), (*l).dwNumberOfItems as usize);
            let picked = ifaces
                .iter()
                .find(|i| i.isState == wlan_interface_state_connected)
                .or_else(|| ifaces.iter().find(|i| i.isState != wlan_interface_state_not_ready))
                .or_else(|| ifaces.first())
                .map(|i| i.InterfaceGuid);
            WlanFreeMemory(l as _);
            picked.map(|interface| {
                w.interface = interface;
                w
            })
        }
    }
    fn entries(&self) -> std::result::Result<Vec<Entry>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out = merged(std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize));
            WlanFreeMemory(l as _);
            for e in &mut out {
                e.wifi.wants = wants(e.auth, e.wifi.secure);
                // What has been saved may be about a certificate
                if e.wifi.known && e.wifi.wants == Wants::Login && self.method(&e.wifi.profile).is_none() {
                    e.wifi.wants = Wants::Other;
                }
            }
            out.sort_by_key(|e| (!e.wifi.connected, !e.wifi.known, std::cmp::Reverse(e.wifi.signal)));
            Ok(out)
        }
    }
    fn read(&self, net: &mut Net) {
        match self.list() {
            Ok(l) => (net.networks, net.blocked) = (l, false),
            Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        self.entries().map(|v| v.into_iter().map(|e| e.wifi).collect())
    }
    /// save what is needed to join a network (`login`: what somebody has typed for it)
    fn prepare(&self, ssid: &str, login: Option<&Login>) -> Option<Plan> {
        let entries = self.entries().unwrap_or_default();
        // Gone since the list was shown.
        let e = entries.iter().find(|e| e.wifi.ssid == ssid)?;
        let signs_in = signs_in(e.auth);
        let plan = |profile: &str, forget| Plan { profile: profile.into(), signs_in, forget };
        match login {
            // Whom Windows trusts there is part of what it has saved, so that has to stay
            Some(l) if e.wifi.known && signs_in => self.sign_in(&e.wifi.profile, l, self.method(&e.wifi.profile)?).then(|| plan(&e.wifi.profile, false)),
            Some(l) => {
                let method = if e.wifi.passpoint { Method::Ttls } else { Method::Peap };
                let saved = self.save(profile_for(ssid, l, method, e.auth, e.cipher)?, true);
                if saved && signs_in && !self.sign_in(ssid, l, method) {
                    self.forget(ssid);
                    return None;
                }
                saved.then(|| plan(ssid, !e.wifi.known))
            }
            None if e.wifi.known => Some(plan(&e.wifi.profile, false)),
            None if !e.wifi.secure => self.save(profile_for(ssid, &Login::default(), Method::Peap, e.auth, e.cipher)?, false).then(|| plan(ssid, false)),
            None => None,
        }
    }
    fn connect(&self, p: &Plan) -> bool {
        let name = HSTRING::from(&p.profile);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        let started = unsafe { WlanConnect(self.handle, &self.interface, &c, None) } == 0;
        if !started && p.forget {
            self.forget(&p.profile);
        }
        started
    }
    fn save(&self, profile: String, replace: bool) -> bool {
        let mut why = 0;
        unsafe { WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(profile), None, replace, None, &mut why) == 0 }
    }
    /// keep a name and a password for a saved network (they are for whoever uses this computer now, the network is for all)
    fn sign_in(&self, profile: &str, l: &Login, m: Method) -> bool {
        let login = HSTRING::from(wifi::credentials(l, m));
        unsafe { WlanSetProfileEapXmlUserData(self.handle, &self.interface, &HSTRING::from(profile), WLAN_SET_EAPHOST_FLAGS(0), &login, None) == 0 }
    }
    /// how a saved network takes a name and a password, if it does
    fn method(&self, profile: &str) -> Option<Method> {
        wifi::takes_login(&self.profile(profile)?)
    }
    fn profile(&self, name: &str) -> Option<String> {
        unsafe {
            let mut p = PWSTR::null();
            if WlanGetProfile(self.handle, &self.interface, &HSTRING::from(name), None, &mut p, None, None) != 0 || p.is_null() {
                return None;
            }
            let text = p.to_string();
            WlanFreeMemory(p.0 as _);
            text.ok()
        }
    }
    fn forget(&self, profile: &str) {
        unsafe {
            WlanDeleteProfile(self.handle, &self.interface, &HSTRING::from(profile), None);
        }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}

// WlanScan returns before Windows has a new list. Keep the handle until the
// answer, without holding up requests to join a network or switch Wi-Fi off.
struct Scan {
    // Dropped first: WlanCloseHandle waits for callbacks using `notice`.
    wlan: Wlan,
    notice: Arc<Notice>,
}
struct Notice {
    interface: GUID,
    until: Instant,
    tx: Sender<Cmd>,
}
unsafe extern "system" fn scanned(data: *mut L2_NOTIFICATION_DATA, context: *mut std::ffi::c_void) {
    let (Some(d), Some(n)) = (unsafe { data.as_ref() }, unsafe { context.cast::<Notice>().as_ref() }) else { return };
    if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM || d.InterfaceGuid != n.interface {
        return;
    }
    let code = WLAN_NOTIFICATION_ACM(d.NotificationCode as i32);
    if code == wlan_notification_acm_scan_complete || code == wlan_notification_acm_scan_fail {
        let _ = n.tx.send(Cmd::Scanned(n.until));
    }
}
impl Scan {
    fn start(wlan: Wlan, tx: Sender<Cmd>) -> Option<Self> {
        let notice = Arc::new(Notice { interface: wlan.interface, until: Instant::now() + Duration::from_secs(4), tx });
        let scan = Self { wlan, notice };
        let w = &scan.wlan;
        unsafe {
            // If notifications are unavailable the deadline still gives us one fresh read.
            WlanRegisterNotification(w.handle, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(scanned), Some(Arc::as_ptr(&scan.notice).cast()), None, None);
            (WlanScan(w.handle, &w.interface, None, None, None) == 0).then_some(scan)
        }
    }
    fn next(rx: &Receiver<Cmd>, until: Option<Instant>) -> Option<Cmd> {
        let Some(until) = until else { return rx.recv().ok() };
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => Some(Cmd::Scanned(until)),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

/// signing in to a network: Windows may ask something first, such as whether to trust it, and waits for the answer as long as it
/// likes, so only Windows knows when it is over
struct Join {
    // Dropped first, like the one of `Scan`.
    wlan: Wlan,
    plan: Plan,
    ssid: String,
    end: Arc<End>,
}
struct End {
    interface: GUID,
    profile: String,
    since: Instant,
    begun: AtomicBool,
    tx: Sender<Cmd>,
}
unsafe extern "system" fn progress(data: *mut L2_NOTIFICATION_DATA, context: *mut std::ffi::c_void) {
    let (Some(d), Some(e)) = (unsafe { data.as_ref() }, unsafe { context.cast::<End>().as_ref() }) else { return };
    let whole = std::mem::offset_of!(WLAN_CONNECTION_NOTIFICATION_DATA, strProfileXml) <= d.dwDataSize as usize && !d.pData.is_null();
    let code = WLAN_NOTIFICATION_ACM(d.NotificationCode as i32);
    let about = [wlan_notification_acm_connection_start, wlan_notification_acm_connection_complete, wlan_notification_acm_connection_attempt_fail];
    if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM || d.InterfaceGuid != e.interface || !about.contains(&code) || !whole {
        return;
    }
    let c = d.pData.cast::<WLAN_CONNECTION_NOTIFICATION_DATA>();
    let (name, reason) = unsafe { ((*c).strProfileName, (*c).wlanReasonCode) };
    if crate::util::text(&name) != e.profile {
        return;
    }
    if code == wlan_notification_acm_connection_start {
        e.begun.store(true, Relaxed);
    } else if e.begun.load(Relaxed) {
        // What came before is about an earlier attempt
        let _ = e.tx.send(Cmd::Joined(e.since, code == wlan_notification_acm_connection_complete && reason == WLAN_REASON_CODE_SUCCESS));
    }
}
impl Join {
    /// after this long somebody may have to answer something
    const PATIENCE: Duration = Duration::from_secs(5);
    /// Windows itself does not wait that long
    const LONGEST: Duration = Duration::from_secs(600);

    fn start(wlan: Wlan, ssid: &str, login: Option<&Login>, tx: Sender<Cmd>) -> Option<Self> {
        let plan = wlan.prepare(ssid, login)?;
        let end = Arc::new(End { interface: wlan.interface, profile: plan.profile.clone(), since: Instant::now(), begun: AtomicBool::new(false), tx });
        let j = Self { wlan, plan, ssid: ssid.into(), end };
        if j.plan.signs_in {
            unsafe { WlanRegisterNotification(j.wlan.handle, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(progress), Some(Arc::as_ptr(&j.end).cast()), None, None) };
        }
        j.wlan.connect(&j.plan).then_some(j)
    }
    /// has it come to an end unnoticed? (somebody may have chosen another network in Windows meanwhile)
    fn over(&self) -> Option<bool> {
        let now = self.wlan.list().ok().and_then(|l| l.into_iter().find(|w| w.connected));
        now.map(|w| w.ssid == self.ssid).or((self.end.since.elapsed() > Self::LONGEST).then_some(false))
    }
    /// it has not worked, or nobody wants it any more (a wrong password must not stay)
    fn undo(self) {
        if self.plan.forget {
            self.wlan.forget(&self.plan.profile);
        }
    }
}

/// the networks around, each of them once
fn merged(all: &[WLAN_AVAILABLE_NETWORK]) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    for n in all {
        let s = &n.dot11Ssid;
        let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
        if ssid.is_empty() {
            continue;
        }
        let is = |flag| n.dwFlags & flag != 0;
        let w = Wifi {
            ssid,
            signal: n.wlanSignalQuality,
            secure: n.bSecurityEnabled.as_bool(),
            wants: Wants::Nothing,
            passpoint: is(WLAN_AVAILABLE_NETWORK_HOTSPOT2_ENABLED),
            known: is(WLAN_AVAILABLE_NETWORK_HAS_PROFILE),
            connected: is(WLAN_AVAILABLE_NETWORK_CONNECTED),
            profile: crate::util::text(&n.strProfileName),
        };
        let fits = (w.connected, !is(WLAN_AVAILABLE_NETWORK_HOTSPOT2_ROAMING));
        match out.iter_mut().find(|o| o.wifi.ssid == w.ssid) {
            Some(o) => {
                if (!o.wifi.secure && w.secure) || (w.secure == o.wifi.secure && w.signal > o.wifi.signal) {
                    o.auth = n.dot11DefaultAuthAlgorithm;
                    o.cipher = n.dot11DefaultCipherAlgorithm;
                }
                o.wifi.signal = o.wifi.signal.max(w.signal);
                o.wifi.known |= w.known;
                // Two different ones can have the same name. Better to ask for a password in vain.
                o.wifi.secure |= w.secure;
                o.wifi.passpoint |= w.passpoint;
                // It is there once for every provider that gets somebody in. The one in use counts, then one who does not
                // need another for it, which may cost something
                if !w.profile.is_empty() && (o.wifi.profile.is_empty() || fits > o.fits) {
                    (o.wifi.profile, o.fits) = (w.profile, fits);
                }
                o.wifi.connected |= w.connected;
            }
            None => out.push(Entry { wifi: w, fits, auth: n.dot11DefaultAuthAlgorithm, cipher: n.dot11DefaultCipherAlgorithm }),
        }
    }
    out
}

fn wants(auth: DOT11_AUTH_ALGORITHM, secure: bool) -> Wants {
    match auth {
        _ if !secure => Wants::Nothing,
        DOT11_AUTH_ALGO_RSNA_PSK | DOT11_AUTH_ALGO_WPA_PSK | DOT11_AUTH_ALGO_WPA3_SAE => Wants::Password,
        DOT11_AUTH_ALGO_RSNA | DOT11_AUTH_ALGO_WPA | DOT11_AUTH_ALGO_WPA3_ENT => Wants::Login,
        _ => Wants::Other,
    }
}
/// does everybody sign in to such networks with something of their own?
fn signs_in(auth: DOT11_AUTH_ALGORITHM) -> bool {
    [DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3_ENT, DOT11_AUTH_ALGO_WPA3_ENT_192].contains(&auth)
}

/// what Windows saves about a network
fn profile_for(ssid: &str, login: &Login, method: Method, auth: DOT11_AUTH_ALGORITHM, cipher: DOT11_CIPHER_ALGORITHM) -> Option<String> {
    let password = &login.password;
    let enc = if cipher == DOT11_CIPHER_ALGO_TKIP { "TKIP" } else { "AES" };
    let (auth_name, enc_name, mode, has_key) = match auth {
        DOT11_AUTH_ALGO_80211_OPEN => ("open", "none", "manual", false),
        DOT11_AUTH_ALGO_WPA3_SAE => ("WPA3SAE", "AES", "auto", true),
        DOT11_AUTH_ALGO_RSNA_PSK => ("WPA2PSK", enc, "auto", true),
        DOT11_AUTH_ALGO_WPA_PSK => ("WPAPSK", enc, "auto", true),
        DOT11_AUTH_ALGO_RSNA => ("WPA2", enc, "auto", true),
        DOT11_AUTH_ALGO_WPA => ("WPA", enc, "auto", true),
        DOT11_AUTH_ALGO_WPA3_ENT => ("WPA3ENT", "AES", "auto", true),
        _ => return None,
    };
    if has_key && password.is_empty() {
        return None;
    }
    // 64 hexadecimal digits are the key itself, which is what a passphrase is turned into. WPA3 knows only passwords.
    let raw = auth != DOT11_AUTH_ALGO_WPA3_SAE && password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit());
    let kind = if raw { "networkKey" } else { "passPhrase" };
    let signs_in = signs_in(auth);
    let key = match has_key {
        // Windows keeps the password apart from this, together with the name it belongs to
        true if signs_in => wifi::sign_in(method, &login.user),
        true => format!("<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", wifi::escape(password)),
        false => String::new(),
    };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let s = wifi::escape(ssid);
    Some(format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security><authEncryption><authentication>{auth_name}</authentication><encryption>{enc_name}</encryption><useOneX>{signs_in}</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"))
}

fn paired() -> Vec<Bluetooth> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let ask = |selector: Result<HSTRING>| -> Result<Vec<Bluetooth>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone()].into();
        let selector = selector?;
        let all = answer(|f| DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector, &props)?.when(f))?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let on = d.Properties().ok()?.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                Some(Bluetooth { name: d.Name().ok()?.to_string(), connected: on, battery: None })
            })
            .collect())
    };
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    for d in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match out.iter_mut().find(|o| o.name == d.name) {
            Some(o) => o.connected |= d.connected,
            None => out.push(d),
        }
    }
    // Battery levels hang on a driver-level device with a similar name.
    if out.iter().any(|d| d.connected) {
        let levels = || -> Result<Vec<(String, u8)>> {
            let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone()].into();
            let of_bluetooth = h!("System.Devices.DeviceInstanceId:~<\"BTH\"");
            let all = answer(|f| DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(of_bluetooth, &props, DeviceInformationKind::Device)?.when(f))?;
            Ok(all
                .into_iter()
                .filter_map(|d| {
                    let v = d.Properties().ok()?.Lookup(BATTERY).ok()?.cast::<windows::Foundation::IReference<u8>>().ok()?.Value().ok()?;
                    Some((d.Name().ok()?.to_string(), v))
                })
                .collect())
        };
        for (name, v) in levels().unwrap_or_default() {
            if let Some(d) = out.iter_mut().find(|d| d.connected && name.starts_with(&d.name)) {
                d.battery = Some(v.min(100));
            }
        }
    }
    out.retain(|d| !d.name.is_empty());
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

/// between two looks at a network that is being joined
const LOOK: Duration = Duration::from_millis(1500);

pub fn start(post: Post<Net>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let changed = NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        });
        crate::util::patiently(|| NetworkInformation::NetworkStatusChanged(&changed));
        watch_airplane(own.clone());
        let mut all: Vec<Radio> = vec![];
        let mut asked: Option<(bool, Instant)> = None;
        let mut net = Net::default();
        let mut pending: Option<Scan> = None;
        let mut join: Option<Join> = None;
        let (mut asking, may_ask) = (false, Arc::new(AtomicBool::new(false)));
        let mut last = None;
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan);
            let devices = matches!(cmd, Cmd::Devices);
            match cmd {
                Cmd::Scanned(until) => {
                    // An answer can arrive just after its timeout, even during another scan.
                    if let Some(done) = pending.take_if(|s| s.notice.until == until) {
                        done.wlan.read(&mut net);
                    }
                }
                Cmd::WifiPower(on) if power(RadioKind::WiFi, on) => {}
                Cmd::BluetoothPower(on) if power(RadioKind::Bluetooth, on) => {}
                Cmd::MobilePower(on) if power(RadioKind::MobileBroadband, on) => {}
                Cmd::Airplane(on) if fly(on).is_ok() => {
                    // The radios go one by one, and until the last has gone Windows may say otherwise
                    asked = Some((on, Instant::now() + SWITCHING));
                    later(&own, SWITCHING + Duration::from_millis(50), Cmd::Refresh);
                }
                // The interface has shown it as done already
                Cmd::WifiPower(_) | Cmd::BluetoothPower(_) | Cmd::MobilePower(_) | Cmd::Airplane(_) => last = None,
                Cmd::Connect(ssid, login) => {
                    (net.failed, net.joining) = (None, None);
                    join.take().into_iter().for_each(Join::undo);
                    match Wlan::open().and_then(|w| Join::start(w, &ssid, login.as_ref(), own.clone())) {
                        Some(j) => {
                            net.joining = Some(Joining { ssid: ssid.clone(), asks: false });
                            if j.plan.signs_in {
                                later(&own, Join::PATIENCE, Cmd::Wait(j.end.since));
                                join = Some(j);
                            } else {
                                later(&own, LOOK, Cmd::Check(ssid, 10, j.plan.forget));
                            }
                        }
                        None => net.failed = Some(ssid),
                    }
                    later(&own, Duration::from_millis(2500), Cmd::Scan);
                }
                Cmd::Check(ssid, left, forget_on_fail) => {
                    if let Some(w) = Wlan::open() {
                        let on = w.list().is_ok_and(|l| l.iter().any(|w| w.ssid == ssid && w.connected));
                        let wanted = net.joining.as_ref().is_some_and(|j| j.ssid == ssid);
                        if !on && wanted && left > 0 {
                            later(&own, LOOK, Cmd::Check(ssid, left - 1, forget_on_fail));
                        } else {
                            // A wrong password must not stay, or nobody would be asked for the right one.
                            if !on && forget_on_fail {
                                w.forget(&ssid);
                            }
                            if wanted {
                                net.joining = None;
                                net.failed = (!on).then_some(ssid);
                            }
                            later(&own, Duration::ZERO, Cmd::Scan);
                        }
                    }
                }
                Cmd::Wait(since) => {
                    if let Some(j) = join.as_ref().filter(|j| j.end.since == since) {
                        if let Some(worked) = j.over() {
                            let _ = own.send(Cmd::Joined(since, worked));
                        } else {
                            net.joining = Some(Joining { ssid: j.ssid.clone(), asks: true });
                            later(&own, Join::PATIENCE, Cmd::Wait(since));
                        }
                    }
                }
                Cmd::Joined(since, worked) => {
                    if let Some(j) = join.take_if(|j| j.end.since == since) {
                        net.joining = None;
                        if !worked {
                            net.failed = Some(j.ssid.clone());
                            j.undo();
                        }
                        later(&own, Duration::ZERO, Cmd::Scan);
                    }
                }
                Cmd::Disconnect => unsafe {
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                    net.joining = None;
                    join.take().into_iter().for_each(Join::undo);
                },
                _ => {}
            }
            // Another one may have come, and one that was gone for a moment is another one, too. Those from before are kept
            // until now: Windows takes much longer to list them for somebody who has none
            let now = radios();
            listen(&now, &own);
            all = now;
            net.mobile = mobile(&all);
            status(&mut net);
            let on = |k| radio(&all, k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            asked = asked.filter(|a| a.1 > Instant::now());
            let flying = asked.map_or_else(airplane, |a| a.0);
            // A radio that is off may be gone from the list, but the way back must not go with it
            let any = net.airplane.is_some() || net.wifi.is_some() || net.bluetooth.is_some() || net.mobile.is_some();
            net.airplane = (any || flying).then_some(flying);
            if net.wifi != Some(true) {
                (pending, net.joining) = (None, None);
                join.take().into_iter().for_each(Join::undo);
            } else if scan && !may_ask.load(Relaxed) {
                // The first time, Windows lets us wait until somebody has decided whether we may see the networks. Everything
                // else goes on meanwhile
                if !std::mem::replace(&mut asking, true) {
                    let (may_ask, own) = (may_ask.clone(), own.clone());
                    crate::util::thread("networks", move || {
                        drop(Wlan::open().map(|w| w.list()));
                        may_ask.store(true, Relaxed);
                        let _ = own.send(Cmd::Scan);
                    });
                }
            } else if scan && pending.is_none() {
                if let Some(w) = Wlan::open() {
                    w.read(&mut net);
                    if !net.blocked {
                        pending = Scan::start(w, own.clone());
                    }
                }
            }
            net.scanning = pending.is_some() || (asking && !may_ask.load(Relaxed));
            if devices {
                net.devices = if net.bluetooth == Some(true) { paired() } else { vec![] };
            }
            if last.as_ref() != Some(&net) {
                last = Some(net.clone());
                post(net.clone());
            }
            let Some(c) = Scan::next(&rx, pending.as_ref().map(|s| s.notice.until)) else { break };
            cmd = c;
            // Whatever comes next looks at everything as well
            while matches!(cmd, Cmd::Refresh) {
                let Ok(c) = rx.try_recv() else { break };
                cmd = c;
            }
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, wait: Duration, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(user: &str, password: &str) -> Login {
        Login { user: user.into(), password: password.into() }
    }
    fn profile_for(ssid: &str, password: &str, auth: DOT11_AUTH_ALGORITHM, cipher: DOT11_CIPHER_ALGORITHM) -> Option<String> {
        super::profile_for(ssid, &login("anna@example.com", password), Method::Peap, auth, cipher)
    }

    /// networks of companies and schools, and what Windows calls their security
    const COMPANIES: [(DOT11_AUTH_ALGORITHM, &str); 3] = [(DOT11_AUTH_ALGO_RSNA, "WPA2"), (DOT11_AUTH_ALGO_WPA, "WPA"), (DOT11_AUTH_ALGO_WPA3_ENT, "WPA3ENT")];

    #[test]
    fn read_again_only_when_our_adapter_finishes_scanning() {
        let (tx, rx) = channel();
        let n = Notice { interface: GUID::from_u128(1), until: Instant::now(), tx };
        let notify = |interface, code: WLAN_NOTIFICATION_ACM| {
            let mut data = L2_NOTIFICATION_DATA { NotificationSource: WLAN_NOTIFICATION_SOURCE_ACM, NotificationCode: code.0 as u32, InterfaceGuid: interface, ..Default::default() };
            unsafe { scanned(&mut data, std::ptr::from_ref(&n).cast_mut().cast()) };
        };
        notify(GUID::from_u128(2), wlan_notification_acm_scan_complete);
        notify(n.interface, wlan_notification_acm_connection_complete);
        assert!(rx.try_recv().is_err());
        for code in [wlan_notification_acm_scan_complete, wlan_notification_acm_scan_fail] {
            notify(n.interface, code);
            assert!(matches!(rx.try_recv(), Ok(Cmd::Scanned(t)) if t == n.until));
        }
    }

    #[test]
    fn a_missing_notification_leaves_other_requests_free_and_still_updates_the_list() {
        let (tx, rx) = channel();
        tx.send(Cmd::Disconnect).unwrap();
        assert!(matches!(Scan::next(&rx, Some(Instant::now() + Duration::from_secs(4))), Some(Cmd::Disconnect)));
        let until = Instant::now();
        assert!(matches!(Scan::next(&rx, Some(until)), Some(Cmd::Scanned(t)) if t == until));
    }
    #[test]
    fn open_profile() {
        let p = profile_for("open", "", DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_NONE).unwrap();
        assert!(
            p.contains("<authentication>open</authentication>") && p.contains("<encryption>none</encryption>") && p.contains("<connectionMode>manual</connectionMode>") && !p.contains("sharedKey")
        );
    }
    #[test]
    fn wpa2_and_wpa_profiles() {
        let wpa2_aes = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            wpa2_aes.contains("<authentication>WPA2PSK</authentication>")
                && wpa2_aes.contains("<encryption>AES</encryption>")
                && wpa2_aes.contains("<connectionMode>auto</connectionMode>")
                && wpa2_aes.contains("<keyMaterial>secret</keyMaterial>")
        );
        let wpa2_tkip = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa2_tkip.contains("<authentication>WPA2PSK</authentication>") && wpa2_tkip.contains("<encryption>TKIP</encryption>"));
        let wpa_aes = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(wpa_aes.contains("<authentication>WPAPSK</authentication>") && wpa_aes.contains("<encryption>AES</encryption>"));
        let wpa_tkip = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa_tkip.contains("<authentication>WPAPSK</authentication>") && wpa_tkip.contains("<encryption>TKIP</encryption>"));
    }
    #[test]
    fn wpa3_sae_profile() {
        let p = profile_for("modern", "secret", DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            p.contains("<authentication>WPA3SAE</authentication>") && p.contains("<encryption>AES</encryption>") && p.contains("<connectionMode>auto</connectionMode>") && p.contains("<sharedKey>")
        );
    }
    #[test]
    fn a_key_in_hexadecimal_is_no_passphrase() {
        let kind = |key: &str, auth| {
            let p = profile_for("home", key, auth, DOT11_CIPHER_ALGO_CCMP).unwrap();
            p.split("<keyType>").nth(1).and_then(|t| t.split('<').next()).unwrap().to_string()
        };
        let key = "0123456789abcdefABCDEF0123456789".repeat(2);
        for auth in [DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK] {
            assert_eq!(kind(&key, auth), "networkKey");
            // The longest passphrase has 63 characters, and those may be digits too.
            assert_eq!(kind(&key[1..], auth), "passPhrase");
            assert_eq!(kind("secret", auth), "passPhrase");
        }
        // There a password can have any length, and Windows refuses anything else.
        assert_eq!(kind(&key, DOT11_AUTH_ALGO_WPA3_SAE), "passPhrase");
    }
    #[test]
    fn names_cannot_break_the_profile() {
        let p = profile_for("a<b>&\"c", "p&<w\">", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w&quot;&gt;</keyMaterial>"));
    }
    #[test]
    fn companies_get_a_sign_in_instead_of_a_password() {
        for (auth, name) in COMPANIES {
            let p = profile_for("corp", "secret", auth, DOT11_CIPHER_ALGO_CCMP).unwrap();
            assert!(p.contains(&format!("<authentication>{name}</authentication><encryption>AES</encryption><useOneX>true</useOneX>")), "{p}");
            assert!(p.contains(&wifi::sign_in(Method::Peap, "")) && !p.contains("secret") && !p.contains("sharedKey"), "the password is kept apart: {p}");
            let p = super::profile_for("corp", &login("anna@example.com", "secret"), Method::Ttls, auth, DOT11_CIPHER_ALGO_CCMP).unwrap();
            assert!(p.contains(&wifi::sign_in(Method::Ttls, "anna@example.com")) && !p.contains("anna"), "{p}");
        }
        assert!(profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap().contains("<useOneX>false</useOneX>"));
    }
    /// what Windows tells about a network
    fn around(ssid: &str, profile: &str, signal: u32, flags: u32) -> WLAN_AVAILABLE_NETWORK {
        let mut n = WLAN_AVAILABLE_NETWORK { wlanSignalQuality: signal, bSecurityEnabled: true.into(), dot11DefaultAuthAlgorithm: DOT11_AUTH_ALGO_RSNA, dwFlags: flags, ..Default::default() };
        n.dot11Ssid.uSSIDLength = ssid.len() as u32;
        n.dot11Ssid.ucSSID[..ssid.len()].copy_from_slice(ssid.as_bytes());
        profile.encode_utf16().enumerate().for_each(|(i, c)| n.strProfileName[i] = c);
        n
    }
    const SAVED: u32 = WLAN_AVAILABLE_NETWORK_HAS_PROFILE;
    const PASSPOINT: u32 = WLAN_AVAILABLE_NETWORK_HOTSPOT2_ENABLED;
    #[test]
    fn passpoint_networks_are_told_apart() {
        let all = merged(&[around("Airport", "", 60, PASSPOINT), around("Office", "", 90, WLAN_AVAILABLE_NETWORK_INTERWORKING_SUPPORTED), around("", "", 99, 0)]);
        let seen: Vec<_> = all.iter().map(|e| (e.wifi.ssid.as_str(), e.wifi.passpoint, e.wifi.known)).collect();
        assert_eq!(seen, [("Airport", true, false), ("Office", false, false)], "and one without a name is none");
    }
    #[test]
    fn of_several_providers_the_nearest_gets_somebody_in() {
        let saved = PASSPOINT | SAVED;
        let (home, away) = (saved | WLAN_AVAILABLE_NETWORK_HOTSPOT2_DOMAIN, saved | WLAN_AVAILABLE_NETWORK_HOTSPOT2_ROAMING);
        let picked = |all: &[(&str, u32)]| {
            let all: Vec<_> = all.iter().map(|(profile, flags)| around("Airport", profile, 60, *flags)).collect();
            let mut all = merged(&all);
            assert_eq!(all.len(), 1, "it is one network");
            all.remove(0).wifi
        };
        assert_eq!(picked(&[("Far", away), ("Near", home)]).profile, "Near");
        assert_eq!(picked(&[("Near", home), ("Far", away)]).profile, "Near");
        assert_eq!(picked(&[("One", home), ("Two", home)]).profile, "One", "Windows has its own order");
        let used = picked(&[("Near", home), ("Far", away | WLAN_AVAILABLE_NETWORK_CONNECTED)]);
        assert_eq!((used.profile.as_str(), used.connected, used.known, used.passpoint), ("Far", true, true, true), "this is how it is now");
        assert_eq!(picked(&[("", PASSPOINT), ("Far", away)]).profile, "Far", "better than none");
    }
    #[test]
    fn only_what_we_can_save_is_asked_for() {
        let all = (0..=12).chain([-1]).map(DOT11_AUTH_ALGORITHM);
        for auth in all {
            let ours = profile_for("any", "secret", auth, DOT11_CIPHER_ALGO_CCMP).is_some();
            let asked = matches!(wants(auth, true), Wants::Password | Wants::Login);
            // Nobody has to type anything for an open one
            assert_eq!(asked, ours && auth != DOT11_AUTH_ALGO_80211_OPEN, "{auth:?}");
            assert_eq!(wants(auth, true) == Wants::Login, COMPANIES.iter().any(|c| c.0 == auth), "{auth:?}");
            assert_eq!(wants(auth, false), Wants::Nothing);
        }
        assert_eq!(wants(DOT11_AUTH_ALGO_WPA3_ENT_192, true), Wants::Other, "certificates only");
        assert_eq!(wants(DOT11_AUTH_ALGO_80211_OPEN, true), Wants::Other, "WEP, which looks like an open one");
    }
    #[test]
    fn nothing_is_saved_without_a_password() {
        let homes = [DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3_SAE];
        for auth in homes.into_iter().chain(COMPANIES.map(|c| c.0)) {
            assert!(profile_for("home", "", auth, DOT11_CIPHER_ALGO_CCMP).is_none());
        }
    }
    #[test]
    fn only_the_end_of_our_own_attempt_counts() {
        let (tx, rx) = channel();
        let e = End { interface: GUID::from_u128(1), profile: "corp".into(), since: Instant::now(), begun: AtomicBool::new(false), tx };
        let notify = |interface, code: WLAN_NOTIFICATION_ACM, name: &str, reason, size: usize| {
            let mut about = WLAN_CONNECTION_NOTIFICATION_DATA { wlanReasonCode: reason, ..Default::default() };
            name.encode_utf16().enumerate().for_each(|(i, c)| about.strProfileName[i] = c);
            let mut data = L2_NOTIFICATION_DATA {
                NotificationSource: WLAN_NOTIFICATION_SOURCE_ACM,
                NotificationCode: code.0 as u32,
                InterfaceGuid: interface,
                dwDataSize: size as u32,
                pData: std::ptr::from_mut(&mut about).cast(),
            };
            unsafe { progress(&mut data, std::ptr::from_ref(&e).cast_mut().cast()) };
        };
        let (start, complete, fail) = (wlan_notification_acm_connection_start, wlan_notification_acm_connection_complete, wlan_notification_acm_connection_attempt_fail);
        let whole = size_of::<WLAN_CONNECTION_NOTIFICATION_DATA>();
        let cancelled = WLAN_REASON_CODE_USER_CANCELLED;
        notify(e.interface, fail, "corp", cancelled, whole);
        assert!(rx.try_recv().is_err(), "the attempt before this one");
        notify(e.interface, start, "corp", 0, whole);
        notify(GUID::from_u128(2), fail, "corp", cancelled, whole);
        notify(e.interface, fail, "home", cancelled, whole);
        notify(e.interface, fail, "corp", cancelled, 8);
        assert!(rx.try_recv().is_err(), "another adapter, another network, and nothing one could read");
        for (code, reason, worked) in [(complete, 0, true), (complete, cancelled, false), (fail, cancelled, false)] {
            notify(e.interface, code, "corp", reason, whole);
            assert!(matches!(rx.try_recv(), Ok(Cmd::Joined(t, w)) if t == e.since && w == worked));
        }
    }
    #[test]
    #[ignore = "saves networks nobody has, and forgets them again"]
    fn windows_takes_what_we_save() {
        let w = Wlan::open().expect("a computer with Wi-Fi");
        for (auth, name) in COMPANIES {
            for (method, user) in [(Method::Peap, r"OFFICE\anna & co"), (Method::Ttls, "anna & co@example.com"), (Method::Ttls, "anna")] {
                let (ssid, login) = (format!("Smooth <test> & {name}"), login(user, " <secret> "));
                let saved = w.save(super::profile_for(&ssid, &login, method, auth, DOT11_CIPHER_ALGO_CCMP).unwrap(), false);
                let signed_in = w.sign_in(&ssid, &login, method);
                let again = w.method(&ssid);
                w.forget(&ssid);
                println!("{name} with {method:?}: saved {saved}, signed in {signed_in}, read {again:?}");
                assert!(saved && signed_in && again == Some(method), "{name} with {method:?}");
                assert!(w.profile(&ssid).is_none(), "nothing stays behind");
            }
        }
    }
}
