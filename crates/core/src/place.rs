//! where this computer is, for weather that follows it
use crate::feeds::Town;
use serde_json::Value;
use std::time::Duration;

/// a point on the map as Windows tells it (it may be off by `within` metres)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub lat: f64,
    pub lon: f64,
    pub within: f64,
}
/// within so many metres the weather is the same
const NEAR: f64 = 3000.0;
/// and so far from its middle one may still be in a town
const TOWN: f64 = 40_000.0;
/// how long to leave Windows in peace, unless there is a reason to look
pub const PAUSE: Duration = Duration::from_secs(600);

impl Spot {
    /// None: there is no such point
    pub fn new(lat: f64, lon: f64, within: f64) -> Option<Spot> {
        (lat.abs() <= 90.0 && lon.abs() <= 180.0 && within >= 0.0).then_some(Spot { lat, lon, within })
    }
    /// in metres, on a ball as large as the earth
    fn way(&self, to: &Spot) -> f64 {
        let half = |a: f64, b: f64| ((b - a).to_radians() / 2.0).sin().powi(2);
        let h = half(self.lat, to.lat) + self.lat.to_radians().cos() * to.lat.to_radians().cos() * half(self.lon, to.lon);
        2.0 * 6_371_000.0 * h.sqrt().min(1.0).asin()
    }
    /// what others are told (for the weather, about a kilometre is exact enough)
    pub fn about(&self) -> (f64, f64) {
        let round = |v: f64| (v * 100.0).round() / 100.0;
        (round(self.lat), round(self.lon))
    }
    pub fn text(&self) -> String {
        let (lat, lon) = self.about();
        format!("{lat:.2}, {lon:.2}")
    }
    /// a page with a map of where that is
    pub fn map(&self) -> String {
        let (lat, lon) = self.about();
        format!("https://www.openstreetmap.org/?mlat={lat:.2}&mlon={lon:.2}#map=11/{lat:.2}/{lon:.2}")
    }
    /// where to ask for what is there (`town` reads the answer)
    pub fn question(&self) -> String {
        let (lat, lon) = self.about();
        // Of the languages it speaks, the search for towns understands this one best
        format!("https://photon.komoot.io/reverse?lat={lat:.2}&lon={lon:.2}&lang=en&limit=1&radius=10")
    }
    /// the town of these that this is in, the likeliest of them first
    pub fn inside<'a>(&self, towns: &'a [Town]) -> Option<&'a Town> {
        towns.iter().find(|t| Spot::new(t.lat, t.lon, 0.0).is_some_and(|middle| self.way(&middle) < TOWN))
    }
}

/// name of the town something is in, or of the land around if there is none
pub fn town(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    let p = &v["features"][0]["properties"];
    let own = if p["type"] == "city" { &p["name"] } else { &Value::Null };
    let name = [own, &p["city"], &p["county"]].into_iter().filter_map(Value::as_str).map(str::trim).find(|n| !n.is_empty());
    name.map(String::from)
}

/// what is known about where this computer is
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Here {
    /// nothing so far, but Windows was asked
    #[default]
    Asked,
    At(Spot),
    /// Windows wants to ask the user first
    Unasked,
    /// the user, or whoever looks after this computer, has said no
    Refused,
    /// Windows does not know either
    Unknown,
}
impl Here {
    /// what is known after another answer
    pub fn then(self, answer: Here) -> Here {
        match (self, answer) {
            // Where it was is a better guess than none
            (Here::At(_), Here::Unknown | Here::Asked) => self,
            // It is never found at quite the same point twice. That is no journey
            (Here::At(was), Here::At(now)) if was.way(&now) <= NEAR.max(now.within) => self,
            _ => answer,
        }
    }
    /// how soon to look again after this answer, besides whenever there is a reason to (`moved`: it is not where it was,
    /// `misses`: so often in a row Windows did not know, `seen`: the user has just been told that it does not say)
    pub fn again(self, moved: bool, misses: u32, seen: bool) -> Option<Duration> {
        match self {
            // Whoever travels may not have arrived yet
            Here::At(_) if moved => Some(PAUSE),
            // Right after the start Windows has not found any networks to go by. Where there are none, it never will
            Here::Unknown if misses < 6 => Some(Duration::from_secs(30 << misses)),
            // They may be about to say yes in the settings of Windows
            Here::Unasked | Here::Refused if seen => Some(Duration::from_secs(3)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(lat: f64, lon: f64, within: f64) -> Here {
        Here::At(Spot::new(lat, lon, within).unwrap())
    }

    #[test]
    fn as_the_crow_flies() {
        let way = |a: (f64, f64), b: (f64, f64)| Spot::new(a.0, a.1, 0.0).unwrap().way(&Spot::new(b.0, b.1, 0.0).unwrap());
        assert!((way((50.06, 19.94), (52.23, 21.01)) / 1000.0 - 252.0).abs() < 2.0, "from Kraków to Warsaw");
        assert!((way((0.0, 179.99), (0.0, -179.99)) - 2224.0).abs() < 5.0, "across the line where the date changes");
        assert!((way((90.0, 0.0), (-90.0, 0.0)) / 1000.0 - 20015.0).abs() < 1.0, "from one pole to the other");
        assert_eq!(way((50.06, 19.94), (50.06, 19.94)), 0.0);
    }

    #[test]
    fn only_a_journey_brings_other_weather() {
        let home = at(50.06, 19.94, 80.0);
        assert_eq!(Here::Asked.then(home), home);
        assert_eq!(home.then(at(50.07, 19.95, 80.0)), home, "around the corner");
        // About 13 km further
        let there = at(50.06, 20.12, 80.0);
        assert_eq!(home.then(there), there);
        assert_eq!(home.then(at(50.06, 20.12, 25_000.0)), home, "it can as well be at home");
        assert_eq!(at(50.06, 20.12, 25_000.0).then(home), home, "now it is known better");
        // Steps too short to count add up
        let walked = [19.96, 19.97, 19.98, 19.99].into_iter().fold(home, |h, lon| h.then(at(50.06, lon, 80.0)));
        assert_eq!(walked, at(50.06, 19.99, 80.0));
    }

    #[test]
    fn an_answer_that_says_nothing_takes_nothing_away() {
        let home = at(50.06, 19.94, 80.0);
        assert_eq!((home.then(Here::Unknown), Here::Asked.then(Here::Unknown)), (home, Here::Unknown));
        assert_eq!((home.then(Here::Refused), Here::Refused.then(home)), (Here::Refused, home));
    }

    #[test]
    fn it_looks_more_often_only_while_that_may_help() {
        let soon = |answer: Here, moved, misses, seen| answer.again(moved, misses, seen).map(|t| t.as_secs());
        let home = at(50.06, 19.94, 80.0);
        assert_eq!((soon(home, true, 0, false), soon(home, false, 0, true)), (Some(600), None), "on the way, and at home");
        assert_eq!([1, 2, 3, 4, 5, 6, 40].map(|n| soon(Here::Unknown, false, n, false)), [Some(60), Some(120), Some(240), Some(480), Some(960), None, None]);
        assert_eq!((soon(Here::Refused, false, 0, true), soon(Here::Refused, false, 0, false)), (Some(3), None));
    }

    #[test]
    fn others_learn_only_roughly_where_it_is() {
        let s = Spot::new(-33.856784, 151.215297, 20.0).unwrap();
        assert_eq!((s.about(), s.text().as_str()), ((-33.86, 151.22), "-33.86, 151.22"));
        assert_eq!(s.map(), "https://www.openstreetmap.org/?mlat=-33.86&mlon=151.22#map=11/-33.86/151.22");
        assert!([(f64::NAN, 0.0, 1.0), (91.0, 0.0, 1.0), (0.0, 181.0, 1.0), (0.0, 0.0, f64::NAN)].iter().all(|p| Spot::new(p.0, p.1, p.2).is_none()));
        assert_eq!(s.question(), "https://photon.komoot.io/reverse?lat=-33.86&lon=151.22&lang=en&limit=1&radius=10");
    }

    #[test]
    fn a_place_has_the_name_of_its_town() {
        let of = |properties: &str| town(&format!(r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","properties":{{{properties}}}}}]}}"#));
        let house = r#""type":"house","name":"Klasztor Dominikanów","locality":"Old Town","city":"Kraków","state":"Lesser Poland Voivodeship""#;
        assert_eq!(of(house).as_deref(), Some("Kraków"));
        assert_eq!(of(r#""type":"city","name":"Yakutsk","county":"Yakutsk Urban District""#).as_deref(), Some("Yakutsk"));
        assert_eq!(of(r#""type":"other","name":"Głęboki Żleb","city":" ","county":"Tatra County""#).as_deref(), Some("Tatra County"), "far from any town");
        assert_eq!((of(r#""type":"country","name":"Greenland""#), town(r#"{"features":[]}"#), town("<html>")), (None, None, None));
    }

    #[test]
    fn a_town_far_away_has_the_same_name() {
        let town = |name: &str, lat, lon| Town { name: name.into(), region: String::new(), lat, lon };
        let all = [town("Krakow", 44.76, -88.25), town("クラクフ", 50.06, 19.94), town("the airport", 50.08, 19.8)];
        let near = |lat, lon| Spot::new(lat, lon, 0.0).unwrap().inside(&all).map(|t| t.name.as_str());
        assert_eq!((near(50.07, 19.81), near(50.06, 21.0)), (Some("クラクフ"), None));
    }
}
