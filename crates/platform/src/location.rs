//! where this computer is, as far as Windows knows and tells
use crate::util::answer_within;
use smooth_core::place::{Here, Spot};
use std::time::Duration;
use windows::core::{h, Result};
use windows::Devices::Geolocation::*;
use windows::Foundation::TimeSpan;
use windows::Security::Authorization::AppCapabilityAccess::*;
use windows::Win32::Foundation::E_ACCESSDENIED;

/// Windows asks the user once for every program (`ask`: this is a good moment for that)
pub fn look(ask: bool) -> Here {
    find(ask).unwrap_or_else(|e| if e.code() == E_ACCESSDENIED { Here::Refused } else { Here::Unknown })
}

fn find(ask: bool) -> Result<Here> {
    use AppCapabilityAccessStatus as May;
    // Looking this up never brings the question up
    match AppCapability::CreateWithProcessIdForUser(None, h!("location"), std::process::id())?.CheckAccess()? {
        May::Allowed => {}
        May::UserPromptRequired if ask => match answer_within(Duration::from_secs(300), |f| Geolocator::RequestAccessAsync()?.when(f)) {
            Ok(GeolocationAccessStatus::Allowed) => {}
            Ok(_) => return Ok(Here::Refused),
            // Nobody has said no
            Err(_) => return Ok(Here::Unasked),
        },
        May::UserPromptRequired => return Ok(Here::Unasked),
        _ => return Ok(Here::Refused),
    }
    let seconds = |s: i64| TimeSpan { Duration: s * 10_000_000 };
    // Without being told how exact to be, it does what takes little power
    let finder = Geolocator::new()?;
    let found = answer_within(Duration::from_secs(70), |f| finder.GetGeopositionAsyncWithAgeAndTimeout(seconds(60), seconds(60))?.when(f))?.Coordinate()?;
    let at = found.Point()?.Position()?;
    Ok(Spot::new(at.Latitude, at.Longitude, found.Accuracy()?).map_or(Here::Unknown, Here::At))
}
