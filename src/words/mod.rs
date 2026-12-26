//! Every word that mantel draws. What the services send themselves stays as they wrote it.

mod de;
mod en;
mod es;
mod fr;
mod it;
mod nl;
mod pt;

use crate::mistakes::unknown;
use de::DE;
pub use en::EN;
use es::ES;
use fr::FR;
use it::IT;
use jiff::ZonedDateTime;
use jiff::civil::{Date, DateTime, Time};
use nl::NL;
use pt::PT;

/// The words of a language. `{}` stands for a number, a day, a time or a name.
#[derive(Clone, Copy)]
pub struct Words {
    /// What `language` calls it.
    pub code: &'static str,
    /// In English, for the assistant.
    pub language: &'static str,

    /// From Monday on, in full and short.
    pub weekdays: [(&'static str, &'static str); 7],
    /// In full and short.
    pub months: [(&'static str, &'static str); 12],
    pub am: &'static str,
    pub pm: &'static str,
    /// The usual way to write a whole date, and a short one, in strftime's codes.
    pub date: &'static str,
    pub short_date: &'static str,

    pub today: &'static str,
    pub tomorrow: &'static str,
    pub until: &'static str,

    pub no_events: &'static str,
    /// An event without a name.
    pub untitled: &'static str,
    pub no_games: &'static str,

    pub just_now: &'static str,
    pub minutes_ago: Count,
    pub hours_ago: Count,
    pub days_ago: Count,

    pub feels_like: &'static str,
    pub wind: &'static str,
    pub humidity: &'static str,
    /// From north to northwest.
    pub compass: [&'static str; 8],
    /// With `{name}` and `{time}`.
    pub warning: &'static str,
    /// By the code that Open-Meteo sends.
    pub weather: [(u16, &'static str); 29],
    pub weather_code: &'static str,

    /// The levels of the American and the European scale for the air, from good to bad.
    pub air_us: [&'static str; 6],
    pub air_eu: [&'static str; 6],

    pub sunrise: &'static str,
    pub sunset: &'static str,
    /// For days without either.
    pub sun_up: &'static str,
    pub sun_down: &'static str,
    /// The eight phases, from the new moon on.
    pub moon: [&'static str; 8],

    /// With `{time}` and `{name}`.
    pub time_until: &'static str,
    pub is_today: &'static str,
    pub days: Count,
    pub hours: Count,
    pub minutes: Count,

    pub nothing_to_do: &'static str,
    pub more: &'static str,
    pub new_version: &'static str,

    /// For the assistant and its microphone.
    pub tap_to_ask: &'static str,
    pub listening: &'static str,
    pub heard_nothing: &'static str,

    pub temperature: &'static str,
    pub memory: &'static str,
    pub disk: &'static str,
    pub uptime: &'static str,
    pub address: &'static str,
    /// For space on a disk.
    pub free: &'static str,

    pub home: Home,
}

/// For one, and for any other number.
#[derive(Clone, Copy)]
pub struct Count(pub &'static str, pub &'static str);

/// The states of things in a home.
#[derive(Clone, Copy)]
pub struct Home {
    pub open: &'static str,
    pub closed: &'static str,
    pub detected: &'static str,
    pub clear: &'static str,
    pub fine: &'static str,
    pub locked: &'static str,
    pub unlocked: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub home: &'static str,
    pub away: &'static str,
    pub missing: &'static str,
}

pub fn fill(template: &str, what: &str) -> String {
    template.replacen("{}", what, 1)
}

impl Count {
    pub fn of(&self, number: i64) -> String {
        let template = if number == 1 { self.0 } else { self.1 };
        fill(template, &number.to_string())
    }
}

/// Every language there is.
pub static LANGUAGES: [&Words; 7] = [&EN, &DE, &ES, &FR, &IT, &NL, &PT];

pub fn find(code: &str) -> Result<&'static Words, String> {
    let found = LANGUAGES.iter().find(|words| words.code == code);
    found.copied().ok_or_else(|| {
        let known = LANGUAGES.map(|words| words.code);
        format!("language: {}", unknown("language", code, &known))
    })
}

impl Words {
    /// Writes a time in strftime's codes, with the names in this language.
    pub fn time(&self, format: &str, at: &ZonedDateTime) -> String {
        at.strftime(&self.named(format, at.datetime())).to_string()
    }

    /// Puts the names of the day and the month into a format, because strftime only has English ones.
    pub fn named(&self, format: &str, at: DateTime) -> String {
        let mut named = String::new();
        let mut rest = format;
        while let Some(start) = rest.find('%') {
            named.push_str(&rest[..start]);
            rest = &rest[start..];
            let is_code = |c: char| !c.is_ascii_digit() && !"_-^#".contains(c);
            let Some((flags, code)) = rest[1..].char_indices().find(|(_, c)| is_code(*c)) else {
                break;
            };
            let end = 1 + flags + code.len_utf8();
            let flags = &rest[1..=flags];
            let (weekday, weekday_short) =
                self.weekdays[at.weekday().to_monday_zero_offset() as usize];
            let (month, month_short) = self.months[at.month() as usize - 1];
            let half = self.half_day(at.hour());
            let name = match code {
                'A' => weekday,
                'a' => weekday_short,
                'B' => month,
                'b' | 'h' => month_short,
                'p' | 'P' => half,
                _ => {
                    named.push_str(&rest[..end]);
                    rest = &rest[end..];
                    continue;
                }
            };
            let small = code == 'P' || code == 'p' && flags.contains('#');
            let name = if flags.contains('^') {
                name.to_uppercase()
            } else if small {
                name.to_lowercase()
            } else {
                name.into()
            };
            named.push_str(&name.replace('%', "%%"));
            rest = &rest[end..];
        }
        named + rest
    }

    /// AM or PM.
    pub fn half_day(&self, hour: i8) -> &'static str {
        if hour < 12 { self.am } else { self.pm }
    }

    /// The short name of a date's day.
    pub fn weekday(&self, date: Date) -> &'static str {
        self.weekdays[date.weekday().to_monday_zero_offset() as usize].1
    }

    pub fn short_date(&self, date: Date) -> String {
        let format = self.named(self.short_date, date.to_datetime(Time::midnight()));
        date.strftime(&format).to_string()
    }

    /// Describes the weather.
    pub fn weather(&self, code: u16) -> String {
        let known = self.weather.iter().find(|(known, _)| *known == code);
        known.map_or_else(
            || fill(self.weather_code, &code.to_string()),
            |(_, words)| (*words).into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_into_a_format() {
        for time in ["2026-12-24T09:05", "2027-03-07T12:00", "2028-02-29T00:59"] {
            let at: ZonedDateTime = format!("{time}[America/New_York]").parse().unwrap();
            for format in [
                "%A, %B %-d",
                "%a %b %h %p %P",
                "%^A %^b %#p %#B %^P %-A %_B",
                "%%A %%%A %%%%a 100%% %-I:%M %p",
                "%Y-%m-%d %H:%M:%S %Z %5Y %:z %.3f",
                "é%Aé, no codes at all",
                "",
            ] {
                let plain = at.strftime(format).to_string();
                assert_eq!(EN.time(format, &at), plain, "{format}");
            }
        }
        let odd = Words {
            weekdays: [("50%B", "%"); 7],
            ..EN
        };
        let at = "2026-12-24T09:05[UTC]".parse().unwrap();
        assert_eq!(odd.time("%A %a %%", &at), "50%B % %");
    }

    #[test]
    fn every_language_is_whole() {
        let at: ZonedDateTime = "2026-12-24T09:05[UTC]".parse().unwrap();
        for words in LANGUAGES {
            assert!(std::ptr::eq(find(words.code).unwrap(), words));
            let date = words.time(words.date, &at);
            assert!(date.contains("24") && !date.contains('%'), "{date}");
            let counts = [
                words.minutes_ago,
                words.hours_ago,
                words.days_ago,
                words.days,
                words.hours,
                words.minutes,
            ];
            let templates = [
                words.until,
                words.feels_like,
                words.weather_code,
                words.is_today,
                words.more,
                words.new_version,
            ];
            let counts = counts.iter().flat_map(|Count(one, many)| [*one, *many]);
            for template in counts.chain(templates) {
                assert_eq!(template.matches("{}").count(), 1, "{template}");
            }
            for slot in ["{time}", "{name}"] {
                assert_eq!(words.time_until.matches(slot).count(), 1);
                assert_eq!(words.warning.matches(slot).count(), 1);
            }
        }
    }
}
