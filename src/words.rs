//! Every word that mantel draws. What the services send themselves stays as they wrote it.

use jiff::ZonedDateTime;
use jiff::civil::{Date, DateTime, Time};

/// The words of a language. `{}` stands for a number, a day, a time or a name.
#[derive(Clone, Copy)]
pub struct Words {
    /// What `language` calls it.
    pub code: &'static str,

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
    pub no_games: &'static str,

    pub just_now: &'static str,
    pub minutes_ago: Count,
    pub hours_ago: Count,
    pub days_ago: Count,

    pub feels_like: &'static str,
    /// By the code that Open-Meteo sends.
    pub weather: [(u16, &'static str); 29],
    pub weather_code: &'static str,

    /// With `{time}` and `{name}`.
    pub time_until: &'static str,
    pub is_today: &'static str,
    pub days: Count,
    pub hours: Count,
    pub minutes: Count,

    pub nothing_to_do: &'static str,
    pub more: &'static str,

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
pub static LANGUAGES: [&Words; 1] = [&EN];

pub fn find(code: &str) -> Result<&'static Words, String> {
    let found = LANGUAGES.iter().find(|words| words.code == code);
    found.copied().ok_or_else(|| {
        let known = LANGUAGES.map(|words| words.code).join(", ");
        format!("there is no language {code:?}. The languages are: {known}")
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
            let half = if at.hour() < 12 { self.am } else { self.pm };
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

pub static EN: Words = Words {
    code: "en",

    weekdays: [
        ("Monday", "Mon"),
        ("Tuesday", "Tue"),
        ("Wednesday", "Wed"),
        ("Thursday", "Thu"),
        ("Friday", "Fri"),
        ("Saturday", "Sat"),
        ("Sunday", "Sun"),
    ],
    months: [
        ("January", "Jan"),
        ("February", "Feb"),
        ("March", "Mar"),
        ("April", "Apr"),
        ("May", "May"),
        ("June", "Jun"),
        ("July", "Jul"),
        ("August", "Aug"),
        ("September", "Sep"),
        ("October", "Oct"),
        ("November", "Nov"),
        ("December", "Dec"),
    ],
    am: "AM",
    pm: "PM",
    date: "%A, %B %-d",
    short_date: "%b %-d",

    today: "Today",
    tomorrow: "Tomorrow",
    until: "Until {}",

    no_events: "No events",
    no_games: "No games soon",

    just_now: "now",
    minutes_ago: Count("{} minute ago", "{} minutes ago"),
    hours_ago: Count("{} hour ago", "{} hours ago"),
    days_ago: Count("{} day ago", "{} days ago"),

    feels_like: "Feels like {}",
    weather: [
        (0, "Clear"),
        (1, "Mostly clear"),
        (2, "Partly cloudy"),
        (3, "Cloudy"),
        (45, "Fog"),
        (48, "Freezing fog"),
        (51, "Light drizzle"),
        (53, "Drizzle"),
        (55, "Heavy drizzle"),
        (56, "Light freezing drizzle"),
        (57, "Freezing drizzle"),
        (61, "Light rain"),
        (63, "Rain"),
        (65, "Heavy rain"),
        (66, "Light freezing rain"),
        (67, "Freezing rain"),
        (71, "Light snow"),
        (73, "Snow"),
        (75, "Heavy snow"),
        (77, "Snow grains"),
        (80, "Light showers"),
        (81, "Showers"),
        (82, "Heavy showers"),
        (85, "Light snow showers"),
        (86, "Heavy snow showers"),
        (95, "Thunderstorm"),
        (96, "Thunderstorm with light hail"),
        (97, "Heavy thunderstorm"),
        (99, "Thunderstorm with hail"),
    ],
    weather_code: "Weather code {}",

    time_until: "{time} until {name}",
    is_today: "{} is today",
    days: Count("{} day", "{} days"),
    hours: Count("{} hour", "{} hours"),
    minutes: Count("{} minute", "{} minutes"),

    nothing_to_do: "Nothing to do",
    more: "and {} more",

    home: Home {
        open: "Open",
        closed: "Closed",
        detected: "Detected",
        clear: "Clear",
        fine: "OK",
        locked: "Locked",
        unlocked: "Unlocked",
        on: "On",
        off: "Off",
        home: "Home",
        away: "Away",
        missing: "not found",
    },
};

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
}
