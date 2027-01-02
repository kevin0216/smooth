//! The hotspot of a phone that is linked to this computer. Phone Link tells Windows about it, and Windows lists it among the
//! wireless networks although it is off. Other programs are not told, so this asks what fills that list. It is not documented, so
//! nothing is taken for granted: every interface is asked for by its number, and without them no phone is listed.
use crate::util::{reg_bytes, reg_keys, reg_text, reg_u32, thread};
use smooth_core::tether::{state, State, Tether, Wish};
use std::ffi::c_void;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows_collections::{IIterable, IVector};
use windows_core::imp::ConstBuffer;

/// what all of them begin with: `IInspectable`, which nothing can be built upon here
#[interface("af86e2e0-b12d-4c6a-9c5a-d7aa65101e90")]
unsafe trait IAny: IUnknown {
    fn ids(&self) -> HRESULT;
    fn class(&self) -> HRESULT;
    fn trust(&self) -> HRESULT;
}
// Out of `WindowsUdk.UI.Networking`, as far as it is needed. What has only a letter is there to keep the others in their places

/// `NetworkUIManager`
#[interface("6a3f08db-dfcc-5b86-9e20-6570ed34d319")]
unsafe trait IManagers: IAny {
    fn create(&self, user: *mut c_void, kinds: *mut c_void, radios: i32, out: *mut *mut c_void) -> HRESULT;
}
#[interface("20d4c09f-f889-5834-8a5b-1cf67c8cef3c")]
unsafe trait IManager: IAny {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn elements(&self, kind: i32, out: *mut *mut c_void) -> HRESULT;
}
/// `INetworkUIElement`, which is an adapter
#[interface("aad623d0-98dc-5cab-b354-825503b01853")]
unsafe trait IElement: IAny {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn start(&self, network: *mut c_void, by_hand: i32, roaming: i32, window: u64) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn k(&self) -> HRESULT;
    fn leave(&self) -> HRESULT;
    fn l(&self) -> HRESULT;
    fn m(&self) -> HRESULT;
    fn n(&self) -> HRESULT;
    fn hear(&self, handler: *mut c_void, token: *mut i64) -> HRESULT;
    fn ignore(&self, token: i64) -> HRESULT;
}
/// `NetworkUIElementAvailableNetworkChangedEventArgs`
#[interface("e3bcfbb8-e241-5661-9646-5867c513020d")]
unsafe trait IChange: IAny {}
/// `WiFiNetworkUIElement`
#[interface("7f29d5c4-12e2-59dd-8973-d11c0bf7cc55")]
unsafe trait IWireless: IAny {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn scan(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn networks(&self, out: *mut *mut c_void) -> HRESULT;
}
/// `AvailableNetwork`
#[interface("cafb4044-5617-5b4f-a5a8-2dc5b83a5a4f")]
unsafe trait INetwork: IAny {
    fn name(&self, out: *mut *mut c_void) -> HRESULT;
    fn a(&self) -> HRESULT;
    fn id(&self, out: *mut GUID) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn link(&self, out: *mut i32) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn kind(&self, out: *mut i32) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn by_itself(&self, out: *mut bool) -> HRESULT;
}
/// one of the kinds of connections that are listed
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Kind(i32);
impl TypeKind for Kind {
    type TypeKind = windows_core::CopyType;
}
const WIFI: Kind = Kind(0);

// Lists and events go by what is in them
impl RuntimeType for Kind {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(b"enum(WindowsUdk.UI.Networking.NetworkUIElementKind;i4)");
}
impl RuntimeType for IElement {
    const SIGNATURE: ConstBuffer = ConstBuffer::for_interface::<Self>();
}
impl RuntimeType for INetwork {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(b"rc(WindowsUdk.UI.Networking.AvailableNetwork;{cafb4044-5617-5b4f-a5a8-2dc5b83a5a4f})");
}
impl RuntimeType for IChange {
    const SIGNATURE: ConstBuffer = ConstBuffer::from_slice(b"rc(WindowsUdk.UI.Networking.NetworkUIElementAvailableNetworkChangedEventArgs;{e3bcfbb8-e241-5661-9646-5867c513020d})");
}

/// what one of these functions hands out
fn got<T: Interface>(ask: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T> {
    let mut p = std::ptr::null_mut();
    ask(&mut p).ok()?;
    if p.is_null() {
        return Err(Error::empty());
    }
    Ok(unsafe { T::from_raw(p) })
}

/// what programs have told Windows about the hotspots of phones
const OFFERED: &str = r"Software\Microsoft\WcmSvc\Tethering\Devices\AppInjected";
/// Is there a phone that could have one? Most computers need not look any further
pub fn offered() -> bool {
    !reg_keys(HKEY_CURRENT_USER, OFFERED).is_empty()
}
/// What they have told about one phone. `WindowsUdk` describes its signal and its battery as well, but no network in the list has them
#[derive(Debug, Default, PartialEq)]
struct Told {
    /// what its network is called
    ssid: String,
    bars: Option<u8>,
    battery: Option<u8>,
}
impl Told {
    /// what there is in this key about the one that is listed by this name
    fn about(name: &str, key: &str) -> Self {
        let read = |k: String| {
            let k = format!(r"{key}\{k}");
            let number = |what, most| reg_u32(HKEY_CURRENT_USER, &k, what).filter(|n| *n <= most).map(|n| n as u8);
            let ssid = String::from_utf8_lossy(&reg_bytes(HKEY_CURRENT_USER, &k, "SSID").unwrap_or_default()).into_owned();
            (reg_text(HKEY_CURRENT_USER, &k, "Name"), Self { ssid, bars: number("CellularBars", 5), battery: number("BatteryPercentage", 100) })
        };
        let mut all = reg_keys(HKEY_CURRENT_USER, key).into_iter().map(read);
        all.find(|(called, told)| called.as_deref() == Some(name) || told.ssid == name).unwrap_or_default().1
    }
}

/// one of the networks in the list, if it is the hotspot of a phone (of the others not even the name is read)
fn phone(n: &INetwork) -> Option<Tether> {
    let (mut kind, mut link, mut id, mut name) = (0, 0, GUID::zeroed(), HSTRING::new());
    unsafe {
        n.kind(&mut kind).ok().ok()?;
        n.link(&mut link).ok().ok()?;
        let state = state(kind, link)?;
        n.id(&mut id).ok().ok()?;
        // An empty text is a null pointer, so nothing is lost when this one is written over
        n.name(&mut name as *mut HSTRING as _).ok().ok()?;
        let name = name.to_string();
        let Told { ssid, bars, battery } = Told::about(&name, OFFERED);
        (!name.is_empty()).then(|| Tether { id: id.to_u128(), name, ssid, state, bars, battery })
    }
}

struct Adapter {
    element: IElement,
    wireless: IWireless,
    token: i64,
}
impl Adapter {
    fn new(element: IElement, own: Sender<Cmd>) -> Result<Self> {
        let hear = TypedEventHandler::<IElement, IChange>::new(move |_, _| {
            let _ = own.send(Cmd::Changed);
            Ok(())
        });
        let mut a = Self { wireless: element.cast()?, element, token: 0 };
        unsafe { a.element.hear(hear.as_raw(), &mut a.token).ok()? };
        Ok(a)
    }
    fn phones(&self) -> Vec<(INetwork, Tether)> {
        let all = got::<IVector<INetwork>>(|out| unsafe { self.wireless.networks(out) });
        all.map(|all| all.into_iter().filter_map(|n| phone(&n).map(|t| (n, t))).collect()).unwrap_or_default()
    }
    fn join(&self, n: &INetwork) -> Result<()> {
        // Whether Windows may join it unasked from now on is settled elsewhere, and stays as it is
        let mut by_itself = false;
        unsafe {
            n.by_itself(&mut by_itself).ok()?;
            self.element.start(n.as_raw(), !by_itself as i32, 0, 0).ok()
        }
    }
}
impl Drop for Adapter {
    fn drop(&mut self) {
        let _ = unsafe { self.element.ignore(self.token) };
    }
}

/// the list of Windows, for as long as somebody looks at it
struct List {
    adapters: Vec<Adapter>,
    /// when it has asked the phones last
    asked: Option<Instant>,
    _manager: IManager,
}
impl List {
    /// Asking wakes the phone, and it has the same answer for a while
    const OFTEN: Duration = Duration::from_secs(20);

    fn open(own: &Sender<Cmd>) -> Result<Self> {
        let all: IManagers = unsafe { RoGetActivationFactory(h!("WindowsUdk.UI.Networking.NetworkUIManager"))? };
        let kinds: IIterable<Kind> = vec![WIFI].into();
        // The last number means that the radios are none of its business
        let manager: IManager = got(|out| unsafe { all.create(std::ptr::null_mut(), kinds.as_raw(), 0, out) })?;
        let elements: IVector<IElement> = got(|out| unsafe { manager.elements(WIFI.0, out) })?;
        let adapters = elements.into_iter().map(|e| Adapter::new(e, own.clone())).collect::<Result<_>>()?;
        let mut list = Self { adapters, asked: None, _manager: manager };
        list.ask();
        Ok(list)
    }
    fn ask(&mut self) {
        if self.asked.is_none_or(|at| at.elapsed() >= Self::OFTEN) {
            self.asked = Some(Instant::now());
            for a in &self.adapters {
                let _ = unsafe { a.wireless.scan() };
            }
        }
    }
    fn phones(&self) -> Vec<Tether> {
        let mut out: Vec<Tether> = vec![];
        for (_, t) in self.adapters.iter().flat_map(Adapter::phones) {
            // Every adapter finds it
            if !out.iter().any(|o| o.id == t.id) {
                out.push(t);
            }
        }
        out
    }
    /// have the phone switch it on, and join it
    fn join(&self, id: u128) -> bool {
        self.adapters.iter().any(|a| a.phones().iter().any(|(n, t)| t.id == id && a.join(n).is_ok()))
    }
    fn leave(&self) {
        for a in self.adapters.iter().filter(|a| a.phones().iter().any(|(_, t)| t.state == State::Joined)) {
            let _ = unsafe { a.element.leave() };
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Somebody looks at the list, or nobody does any more.
    Watch(bool),
    /// Ask for news.
    Look,
    Join(u128),
    /// Somebody has chosen another network meanwhile.
    Never,
    Leave,
    Changed,
}
/// Nothing is asked and nothing is kept while nobody looks, unless one is being joined.
pub fn start(post: impl Fn(Vec<Tether>) + Send + 'static) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    thread("tether", move || {
        let (mut list, mut wish, mut watched, mut last) = (None::<List>, Wish::default(), false, None);
        loop {
            // Nobody tells that nothing comes of it
            let next = if wish.open() { rx.recv_timeout(Duration::from_secs(1)) } else { rx.recv().map_err(RecvTimeoutError::from) };
            let mut cmd = match next {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => Cmd::Changed,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            // After a scan there are many at once
            while cmd == Cmd::Changed {
                let Ok(c) = rx.try_recv() else { break };
                cmd = c;
            }
            if let Cmd::Watch(on) = cmd {
                watched = on;
            }
            if watched && list.is_none() {
                list = List::open(&own).ok();
                if list.is_none() {
                    post(vec![]);
                }
            }
            if let Some(l) = &mut list {
                let mut show = |l: &List, wish: &mut Wish| {
                    let mut all = l.phones();
                    wish.see(&mut all, Instant::now());
                    if last.as_ref() != Some(&all) {
                        post(all.clone());
                        last = Some(all);
                    }
                };
                match cmd {
                    Cmd::Look => l.ask(),
                    Cmd::Join(id) => {
                        if let Some(t) = l.phones().iter().find(|t| t.id == id) {
                            wish.begin(t, Instant::now());
                            // Before Windows begins, which may take a while
                            show(l, &mut wish);
                            if !l.join(id) {
                                wish.fail();
                            }
                        }
                    }
                    Cmd::Never => wish = Wish::default(),
                    Cmd::Leave => l.leave(),
                    Cmd::Watch(_) | Cmd::Changed => {}
                }
                show(l, &mut wish);
            }
            if !watched && !wish.open() {
                (list, last) = (None, None);
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::{reg_delete_tree, reg_set_bytes, reg_set_text, reg_set_u32};

    #[test]
    fn lists_have_the_numbers_windows_knows_them_by() {
        // Both are in `windowsudk.shellcommon.dll`, which makes them
        assert_eq!(<IVector<IElement>>::IID, GUID::from_u128(0xce3159fa_61ad_563b_8c40_739e1eca1fe6));
        assert_eq!(<IVector<INetwork>>::IID, GUID::from_u128(0xe98a6b07_76d5_5468_9923_a1ef8f0c8f7b));
    }
    #[test]
    fn signal_and_battery_are_what_the_phone_has_told() {
        let key = format!(r"Software\Smooth test {}", std::process::id());
        let tell = |k: &str, name: &str, ssid: &str, numbers: &[(&str, u32)]| {
            let k = format!(r"{key}\{k}");
            reg_set_text(HKEY_CURRENT_USER, &k, "Name", name).unwrap();
            reg_set_bytes(HKEY_CURRENT_USER, &k, "SSID", ssid.as_bytes()).unwrap();
            numbers.iter().for_each(|(what, n)| reg_set_u32(HKEY_CURRENT_USER, &k, what, *n).unwrap());
        };
        // All that is left of one that is out of reach
        tell("1", "", "", &[]);
        tell("2", "Anna's phone", "Anna", &[("CellularBars", 4), ("BatteryPercentage", 85)]);
        tell("3", "An old phone", "Attic", &[("CellularBars", 0), ("BatteryPercentage", 255)]);
        let [anna, network, old, other] = ["Anna's phone", "Anna", "An old phone", "Another phone"].map(|name| Told::about(name, &key));
        reg_delete_tree(HKEY_CURRENT_USER, &key);
        assert_eq!(anna, Told { ssid: "Anna".into(), bars: Some(4), battery: Some(85) });
        assert_eq!(network, anna, "once it is on, it may be listed by the name of its network");
        assert_eq!(old, Told { ssid: "Attic".into(), bars: Some(0), battery: None }, "no battery is fuller than full");
        assert_eq!(other, Told::default());
    }
}
