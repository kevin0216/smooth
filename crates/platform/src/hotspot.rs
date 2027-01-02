//! the mobile hotspot of Windows
use crate::util::{answer, safely, thread};
use crate::Post;
use smooth_core::hotspot::{Access, Band, Guest, Hotspot, Obstacle};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::Result;
use windows::Networking::Connectivity::{ConnectionProfile, NetworkInformation};
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager as Manager, TetheringCapability as Capability, TetheringOperationStatus as Status, TetheringOperationalState as State, TetheringWiFiAuthenticationKind as Kind,
    TetheringWiFiBand,
};

pub const PAGE: &str = "ms-settings:network-mobilehotspot";

type Done = std::result::Result<(), Obstacle>;

#[derive(Clone, Debug)]
pub enum Cmd {
    /// see how it is, for Windows does not say when something changes
    Look,
    Switch(bool),
    Change(Access),
}

pub fn start(post: Post<Hotspot>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    thread("hotspot", move || {
        let mut next = None;
        while let Some(cmd) = next.take().or_else(|| rx.recv().ok()) {
            let mut failed = match cmd {
                Cmd::Look => None,
                Cmd::Switch(on) => tried(|| switch(on)),
                Cmd::Change(a) => tried(|| change(&a)),
            };
            // It may be on its way still
            for _ in 0..10 {
                let seen = safely(look);
                // Others only want to look too, or this is about to change
                next = rx.try_iter().find(|c| !matches!(c, Cmd::Look));
                let Some(mut now) = seen.filter(|_| next.is_none()) else { break };
                now.failed = failed.take();
                let busy = now.busy;
                post(now);
                if !busy {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    });
    tx
}

fn tried(change: impl FnOnce() -> Done) -> Option<Obstacle> {
    safely(change).unwrap_or(Err(Obstacle::Unknown)).err()
}

fn online() -> Option<ConnectionProfile> {
    NetworkInformation::GetInternetConnectionProfile().ok()
}
/// it belongs to the connection that is shared (when that is gone, any other can still switch it off)
fn manager() -> Option<Manager> {
    let of = |p: &ConnectionProfile| Manager::CreateFromConnectionProfile(p).ok();
    online().as_ref().and_then(of).or_else(|| NetworkInformation::GetConnectionProfiles().ok()?.into_iter().find_map(|p| of(&p)))
}

fn look() -> Hotspot {
    let able = |p: ConnectionProfile| Manager::GetTetheringCapabilityFromConnectionProfile(&p).map_or(Some(Obstacle::Unknown), barrier);
    let barred = online().map_or(Some(Obstacle::Offline), able);
    let Some(m) = manager() else { return Hotspot { barred, ..Default::default() } };
    let state = m.TetheringOperationalState().unwrap_or_default();
    let mut h = Hotspot { on: state == State::On, busy: state == State::InTransition, barred, room: m.MaxClientCount().unwrap_or(0), ..Default::default() };
    if let Ok(c) = m.GetCurrentAccessPointConfiguration() {
        let text = |s: Result<windows::core::HSTRING>| s.map(|s| s.to_string()).unwrap_or_default();
        h.access = Access { name: text(c.Ssid()), password: text(c.Passphrase()), band: BANDS.iter().find(|b| c.Band().is_ok_and(|x| x == b.1)).map(|b| b.0).unwrap_or_default() };
        // Older versions of Windows know nothing else than WPA2 here
        h.wpa3 = c.AuthenticationKind().is_ok_and(|k| k == Kind::Wpa3);
        h.bands = BANDS.iter().filter(|b| b.0 == Band::Auto || c.IsBandSupported(b.1).unwrap_or(false)).map(|b| b.0).collect();
    }
    if h.on {
        h.guests = guests(&m).unwrap_or_default();
    }
    h
}
fn guests(m: &Manager) -> Result<Vec<Guest>> {
    let guest = |c: windows::Networking::NetworkOperators::NetworkOperatorTetheringClient| -> Result<Guest> {
        let names: Vec<_> = c.HostNames()?.into_iter().filter_map(|n| Some(n.DisplayName().ok()?.to_string())).collect();
        Ok(Guest::new(&c.MacAddress()?.to_string(), &names))
    };
    Ok(m.GetTetheringClients()?.into_iter().filter_map(|c| guest(c).ok()).collect())
}

fn switch(on: bool) -> Done {
    let m = manager().ok_or(Obstacle::Offline)?;
    let end = answer(|f| if on { m.StartTetheringAsync()? } else { m.StopTetheringAsync()? }.when(f));
    match end.and_then(|r| r.Status()) {
        Ok(s) => trouble(s).map_or(Ok(()), Err),
        Err(_) => Err(Obstacle::Unknown),
    }
}
fn change(a: &Access) -> Done {
    let m = manager().ok_or(Obstacle::Offline)?;
    let on = m.TetheringOperationalState().is_ok_and(|s| s == State::On);
    let configure = || {
        let c = m.GetCurrentAccessPointConfiguration()?;
        c.SetSsid(&a.name.as_str().into())?;
        c.SetPassphrase(&a.password.as_str().into())?;
        if let Some(b) = BANDS.iter().find(|b| b.0 == a.band) {
            c.SetBand(b.1)?;
        }
        answer(|f| m.ConfigureAccessPointAsync(&c)?.when(f))
    };
    // Whoever is in has to come back with the new password anyway
    if on {
        switch(false)?;
    }
    let done = configure().map_err(|_| Obstacle::Unknown);
    if on {
        switch(true)?;
    }
    done
}

const BANDS: [(Band, TetheringWiFiBand); 4] =
    [(Band::Auto, TetheringWiFiBand::Auto), (Band::Two, TetheringWiFiBand::TwoPointFourGigahertz), (Band::Five, TetheringWiFiBand::FiveGigahertz), (Band::Six, TetheringWiFiBand::SixGigahertz)];

/// why a connection cannot be shared (None: it can)
fn barrier(c: Capability) -> Option<Obstacle> {
    match c {
        Capability::Enabled => None,
        Capability::DisabledByGroupPolicy => Some(Obstacle::Policy),
        // Some want their own app for it
        Capability::DisabledByOperator | Capability::DisabledByRequiredAppNotInstalled => Some(Obstacle::Provider),
        Capability::DisabledByHardwareLimitation | Capability::DisabledBySku | Capability::DisabledBySystemCapability => Some(Obstacle::Hardware),
        _ => Some(Obstacle::Unknown),
    }
}
/// why it could not be switched (None: it could)
fn trouble(s: Status) -> Option<Obstacle> {
    match s {
        Status::Success | Status::AlreadyOn => None,
        Status::WiFiDeviceOff => Some(Obstacle::WifiOff),
        Status::MobileBroadbandDeviceOff => Some(Obstacle::MobileOff),
        Status::EntitlementCheckTimeout | Status::EntitlementCheckFailure => Some(Obstacle::Provider),
        Status::NetworkLimitedConnectivity => Some(Obstacle::Offline),
        _ => Some(Obstacle::Unknown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks this computer"]
    fn what_this_computer_can_share() {
        for n in 1..=3 {
            let t = std::time::Instant::now();
            let h = look();
            // Neither the name nor the password are for a report
            println!("look {n} took {:?}: on {}, busy {}, barred {:?}, bands {:?}, only WPA3 {}, {} of {} guests", t.elapsed(), h.on, h.busy, h.barred, h.bands, h.wpa3, h.guests.len(), h.room);
            assert_eq!(h.access.flaw(), None, "Windows would not have such a name or password itself");
        }
    }
}
