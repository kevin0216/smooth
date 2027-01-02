//! The calendar of Windows: what programs and the accounts in its settings have put there.
use crate::util::{answer, to_local};
use smooth_core::date::{Date, DAY};
use smooth_core::ics::{meeting, Event};
use windows::core::*;
use windows::ApplicationModel::Appointments::*;
use windows::Foundation::{DateTime, TimeSpan};

/// as many as other calendars may have
const EVENTS: u32 = 20_000;
/// what Windows counts time in, and when that began
const TICKS: i64 = 10_000_000;
const BEGIN: i64 = 11_644_473_600;

/// Everything between two days. An error means that Windows does not let anybody read it
pub fn events(from: Date, to: Date) -> Result<Vec<Event>> {
    let store = answer(|f| AppointmentManager::RequestStoreAsync(AppointmentStoreAccessType::AllCalendarsReadOnly)?.when(f))?;
    let how = FindAppointmentsOptions::new()?;
    how.SetMaxCount(EVENTS)?;
    let wanted = how.FetchProperties()?;
    use AppointmentProperties as P;
    for p in [P::Subject(), P::Location(), P::StartTime(), P::Duration(), P::AllDay(), P::IsCanceledMeeting(), P::UserResponse(), P::OnlineMeetingLink(), P::Details()] {
        wanted.Append(&p?)?;
    }
    let (start, length) = (DateTime { UniversalTime: (from.days() * DAY + BEGIN) * TICKS }, TimeSpan { Duration: (to.days() - from.days()) * DAY * TICKS });
    let found = answer(|f| store.FindAppointmentsAsyncWithOptions(start, length, &how)?.when(f))?;
    Ok(found.into_iter().filter_map(|a| event(&a).ok().flatten()).collect())
}

fn event(a: &Appointment) -> Result<Option<Event>> {
    if a.IsCanceledMeeting()? || a.UserResponse()? == AppointmentParticipantResponse::Declined {
        return Ok(None);
    }
    let text = |s: HSTRING| s.to_string_lossy().trim().to_string();
    let all_day = a.AllDay()?;
    let (start, end) = span(to_local(a.StartTime()?.UniversalTime.div_euclid(TICKS) - BEGIN), a.Duration()?.Duration / TICKS, all_day);
    let place = text(a.Location()?);
    // Most invitations only have it in their text. Nothing is left out for want of a link
    let link = [Ok(place.clone()), a.OnlineMeetingLink().map(text), a.Details().map(text)].into_iter().flatten().find_map(|t| meeting(&t).map(String::from));
    Ok(Some(Event { title: text(a.Subject()?), place, start, end, all_day, link }))
}

/// Start and end. A whole day begins at midnight, also when it was midnight somewhere else
fn span(start: i64, length: i64, all_day: bool) -> (i64, i64) {
    let days = |t: i64| (t + DAY / 2).div_euclid(DAY) * DAY;
    if all_day {
        (days(start), days(start) + days(length).max(DAY))
    } else {
        (start, start + length.max(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_days_begin_at_midnight() {
        let d = Date::new(2026, 12, 28);
        assert_eq!(span(d.at(0), DAY, true), (d.at(0), d.add(1).at(0)));
        // Midnight by the clocks of Greenwich, seen from Taipei and from New York
        assert_eq!(span(d.at(8 * 60), 2 * DAY, true), (d.at(0), d.add(2).at(0)));
        assert_eq!(span(d.add(-1).at(19 * 60), 0, true), (d.at(0), d.add(1).at(0)));
        // Two days, one of them an hour shorter
        assert_eq!(span(d.at(0), 2 * DAY - 3600, true), (d.at(0), d.add(2).at(0)));
        assert_eq!((span(d.at(600), 1800, false), span(d.at(600), -5, false)), ((d.at(600), d.at(630)), (d.at(600), d.at(600))));
    }
    #[test]
    #[ignore = "reads the calendar of this computer"]
    fn how_much_there_is() {
        let today = Date::of(crate::util::local_now());
        let since = std::time::Instant::now();
        let all = events(today.add(-60), today.add(370)).unwrap();
        let count = |f: fn(&Event) -> bool| all.iter().filter(|e| f(e)).count();
        println!("{} events, {} of them all day, {} of them calls, {} ms", all.len(), count(|e| e.all_day), count(|e| e.link.is_some()), since.elapsed().as_millis());
    }
}
