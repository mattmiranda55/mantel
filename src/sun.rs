//! When the sun rises and sets, and what the moon looks like, worked out without the network.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// How high the middle of the sun is as its edge touches the horizon, which the air makes look higher.
const HORIZON: f64 = -0.833;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub latitude: f64,
    pub longitude: f64,
}

impl Place {
    pub fn new(latitude: f64, longitude: f64) -> Result<Self, String> {
        if (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude) {
            Ok(Self {
                latitude,
                longitude,
            })
        } else {
            Err("latitude goes from -90 to 90 and longitude from -180 to 180".into())
        }
    }
}

/// The sun on one date. Near the poles it doesn't rise and set every day.
#[derive(Debug, PartialEq)]
pub struct Day {
    pub rise: Option<Timestamp>,
    pub set: Option<Timestamp>,
    /// Whether the sun is up as the date starts.
    pub starts_up: bool,
}

/// The time in Julian centuries since the start of 2000.
fn centuries(at: Timestamp) -> f64 {
    (at.as_millisecond() as f64 / 86_400_000.0 - 10_957.5) / 36_525.0
}

/// How high the sun is, in degrees, by NOAA's equations:
/// https://gml.noaa.gov/grad/solcalc/calcdetails.html
fn height(place: Place, at: Timestamp) -> f64 {
    let t = centuries(at);
    let mean_longitude = (280.46646 + t * (36_000.76983 + t * 0.0003032)).to_radians();
    let anomaly = (357.52911 + t * (35_999.05029 - t * 0.0001537)).to_radians();
    let eccentricity = 0.016708634 - t * (0.000042037 + t * 0.0000001267);
    let center = anomaly.sin() * (1.914602 - t * (0.004817 + t * 0.000014))
        + (2.0 * anomaly).sin() * (0.019993 - t * 0.000101)
        + (3.0 * anomaly).sin() * 0.000289;
    let node = (125.04 - 1934.136 * t).to_radians();
    let longitude = mean_longitude + (center - 0.00569 - 0.00478 * node.sin()).to_radians();
    let tilt = 23.439291 - t * 0.0130042 + 0.00256 * node.cos();
    let tilt = tilt.to_radians();
    let declination = (tilt.sin() * longitude.sin()).asin();

    // How far a sundial is from the clock, as an angle.
    let y = (tilt / 2.0).tan().powi(2);
    let sundial = y * (2.0 * mean_longitude).sin() - 2.0 * eccentricity * anomaly.sin()
        + 4.0 * eccentricity * y * anomaly.sin() * (2.0 * mean_longitude).cos()
        - 0.5 * y * y * (4.0 * mean_longitude).sin()
        - 1.25 * eccentricity * eccentricity * (2.0 * anomaly).sin();
    let day = at.as_millisecond().rem_euclid(86_400_000) as f64 / 86_400_000.0;
    let from_noon = (day * 360.0 - 180.0 + place.longitude).to_radians() + sundial;

    let latitude = place.latitude.to_radians();
    let height =
        latitude.sin() * declination.sin() + latitude.cos() * declination.cos() * from_noon.cos();
    height.asin().to_degrees()
}

pub fn is_up(place: Place, at: Timestamp) -> bool {
    height(place, at) > HORIZON
}

/// The second when the sun comes up or goes down, between two times where it does.
fn crossing(place: Place, mut from: Timestamp, mut to: Timestamp) -> Timestamp {
    let up = is_up(place, from);
    while to.as_second() - from.as_second() > 1 {
        let middle = from + SignedDuration::from_secs((to.as_second() - from.as_second()) / 2);
        if is_up(place, middle) == up {
            from = middle;
        } else {
            to = middle;
        }
    }
    to
}

/// The next time after `at` when the sun comes up or goes down, before `end`.
pub fn next_crossing(place: Place, at: Timestamp, end: Timestamp) -> Option<Timestamp> {
    let step = SignedDuration::from_mins(5);
    let mut from = at;
    while from < end {
        let to = (from + step).min(end);
        if is_up(place, from) != is_up(place, to) {
            return Some(crossing(place, from, to));
        }
        from = to;
    }
    None
}

/// The sun on a date in a time zone.
pub fn day(place: Place, date: Date, zone: &TimeZone) -> Result<Day, jiff::Error> {
    let start = date.to_zoned_datetime(zone.clone())?.timestamp();
    let end = date
        .tomorrow()?
        .to_zoned_datetime(zone.clone())?
        .timestamp();
    let mut day = Day {
        rise: None,
        set: None,
        starts_up: is_up(place, start),
    };
    let mut from = start;
    while let Some(at) = next_crossing(place, from, end) {
        let which = if is_up(place, at) {
            &mut day.rise
        } else {
            &mut day.set
        };
        which.get_or_insert(at);
        from = at;
    }
    Ok(day)
}

/// How far the moon has gone from the sun, in degrees: 0 is new, 90 the first quarter and 180 full.
/// From chapter 48 of Meeus's Astronomical Algorithms.
pub fn moon(at: Timestamp) -> f64 {
    let t = centuries(at);
    let from_sun = 297.8501921 + t * (445_267.1114034 - t * 0.0018819);
    let sun = 357.5291092 + t * 35_999.0502909;
    let moon = 134.9633964 + t * (477_198.8675055 + t * 0.0087414);
    let sin = |degrees: f64| degrees.to_radians().sin();
    let along = from_sun + 6.289 * sin(moon) - 2.1 * sin(sun)
        + 1.274 * sin(2.0 * from_sun - moon)
        + 0.658 * sin(2.0 * from_sun)
        + 0.214 * sin(2.0 * moon)
        + 0.11 * sin(from_sun);
    along.rem_euclid(360.0)
}

/// Which of the eight phases the moon has on a date, from 0 for new to 7 for the crescent before the
/// next. New, full and the quarters are on the date they fall on.
pub fn moon_phase(date: Date, zone: &TimeZone) -> Result<usize, jiff::Error> {
    let start = moon(date.to_zoned_datetime(zone.clone())?.timestamp());
    let end = moon(
        date.tomorrow()?
            .to_zoned_datetime(zone.clone())?
            .timestamp(),
    );
    let quarter = |angle: f64| (angle / 90.0) as usize % 4;
    Ok(if quarter(start) == quarter(end) {
        quarter(start) * 2 + 1
    } else {
        quarter(end) * 2
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WASHINGTON: (f64, f64, &str) = (38.8895, -77.0353, "America/New_York");
    const PARIS: (f64, f64, &str) = (48.8584, 2.2945, "Europe/Paris");
    const SYDNEY: (f64, f64, &str) = (-33.84, 151.21, "Australia/Sydney");
    const TROMSO: (f64, f64, &str) = (69.6492, 18.9553, "Europe/Oslo");
    const FAIRBANKS: (f64, f64, &str) = (64.84, -147.72, "America/Anchorage");

    fn on(place: (f64, f64, &str), date: &str) -> (Day, TimeZone) {
        let zone = TimeZone::get(place.2).unwrap();
        let place = Place::new(place.0, place.1).unwrap();
        (day(place, date.parse().unwrap(), &zone).unwrap(), zone)
    }

    fn check(place: (f64, f64, &str), date: &str, rise: &str, set: &str) {
        let (day, zone) = on(place, date);
        for (at, expected) in [(day.rise, rise), (day.set, set)] {
            let at = at.unwrap().to_zoned_datetime(zone.clone());
            let expected = format!("{date}T{expected}[{}]", place.2);
            let expected: jiff::ZonedDateTime = expected.parse().unwrap();
            let off = at.duration_since(&expected).as_secs().abs();
            assert!(off <= 120, "{at} is not {expected}");
        }
    }

    #[test]
    fn the_sun_rises_and_sets_when_others_say() {
        check(WASHINGTON, "2026-12-24", "07:24", "16:51");
        check(WASHINGTON, "2027-06-21", "05:43", "20:37");
        check(SYDNEY, "2026-12-10", "05:37", "19:58");
        check(SYDNEY, "2027-06-21", "07:00", "16:54");
        check(TROMSO, "2027-10-31", "08:05", "14:50");
        // Summer time starts in Paris on the 28th.
        check(PARIS, "2027-03-27", "06:40", "19:14");
        check(PARIS, "2027-03-28", "07:38", "20:15");
        // The sun sets after midnight, so this date starts with the sunset of the day before.
        let (day, _) = on(FAIRBANKS, "2027-06-21");
        assert!(day.starts_up && day.set < day.rise);
        check(FAIRBANKS, "2027-06-21", "02:57", "00:47");
    }

    #[test]
    fn near_the_poles_some_days_have_no_sunrise() {
        let stays = |date: &str| {
            let (day, _) = on(TROMSO, date);
            (day.rise.is_none() && day.set.is_none()).then_some(day.starts_up)
        };
        assert_eq!([stays("2027-05-15"), stays("2027-07-30")], [None, None]);
        assert_eq!(stays("2027-05-20"), Some(true));
        assert_eq!(stays("2027-06-21"), Some(true));
        assert_eq!(stays("2026-12-24"), Some(false));
        assert_eq!([stays("2026-11-24"), stays("2027-01-18")], [None, None]);
        // At the pole there is no noon to go by.
        let pole = (90.0, 0.0, "UTC");
        assert!(on(pole, "2027-06-21").0.starts_up);
        assert!(!on(pole, "2026-12-21").0.starts_up);
    }

    #[test]
    fn the_moon_has_its_phase_on_the_right_date() {
        let phase = |date: &str| moon_phase(date.parse().unwrap(), &TimeZone::UTC).unwrap();
        // From the U.S. Naval Observatory's list, in UTC.
        for (date, expected) in [
            ("2026-12-09", 0),
            ("2026-12-17", 2),
            ("2026-12-24", 4),
            ("2026-12-30", 6),
            ("2027-01-07", 0),
            ("2027-01-15", 2),
            ("2027-01-22", 4),
            ("2027-01-29", 6),
            ("2027-02-06", 0),
            ("2027-02-14", 2),
            ("2027-02-20", 4),
            ("2027-02-28", 6),
            ("2027-03-08", 0),
            ("2027-03-15", 2),
            ("2027-03-22", 4),
        ] {
            assert_eq!(phase(date), expected, "{date}");
        }
        assert_eq!([phase("2027-01-08"), phase("2027-01-16")], [1, 3]);
        assert_eq!([phase("2027-01-23"), phase("2027-01-06")], [5, 7]);
        // Where the date is another, so is the phase's.
        let zone = TimeZone::get("Asia/Tokyo").unwrap();
        assert_eq!(moon_phase("2027-01-08".parse().unwrap(), &zone).unwrap(), 0);
    }
}
