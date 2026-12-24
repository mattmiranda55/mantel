//! Every word that mantel draws. What the services send themselves stays as they wrote it.

/// The words of a language. `{}` stands for a number, a day, a time or a name.
pub struct Words {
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
pub struct Count(pub &'static str, pub &'static str);

/// The states of things in a home.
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

impl Words {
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
