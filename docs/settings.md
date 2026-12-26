# Settings

Everything that `~/.config/mantel.toml` can hold. The [README](../README.md) explains how it fits together, and
`mantel check` looks for mistakes. [sample.toml](sample.toml) has every module with every setting, to copy from.

A setting without a default has to be there, unless it says that it can be left out. Colors look like `"#ffffff"`, and
times like `"30s"`, `"5m"` or `"2h"`.

**The dashboard:** [modules](#modules) · [screen](#screen) · [pages](#pages) · [night](#night) ·
[every module](#every-module)

**Modules:** [clock](#clock) · [flip-clock](#flip-clock) ·
[analog-clock](#analog-clock) · [date](#date) · [weather](#weather) · [air](#air) ·
[sun](#sun) · [news](#news) · [calendar](#calendar) · [sports](#sports) · [images](#images) · [countdown](#countdown) ·
[todo](#todo) · [home-assistant](#home-assistant) · [text](#text) · [qr](#qr) · [system](#system) ·
[updates](#updates) · [assistant](#assistant) · [script](#script)

This is the sample, page by page, with made-up data:

| | |
|---|---|
| ![Clocks, the date, the sun and a countdown](images/sample-time.png) | ![The weather with a warning, a rain radar and the air quality](images/sample-weather.png) |
| ![Events as a list and as a month, games, prices, traffic and a headline](images/sample-news.png) | ![A picture behind lists, texts, QR codes and the Pi's memory](images/sample-home.png) |

## modules

```toml
[modules]
enabled = ["clock", "date"]
```

| Setting | Default | |
|---|---|---|
| `enabled` | | The modules on every page. A section can stay in the file while its module is off. |

To use a module more than once, add a label: `"date.paris"` goes with a section `[date.paris]`. A label can have letters,
digits, `-` and `_`. It can't be the name of a setting that the section without a label uses: with `warnings` in
`[weather]`, there can't be a `[weather.warnings]`.

## screen

```toml
[screen]
background = "#101418"
language = "de"
```

| Setting | Default | |
|---|---|---|
| `background` | `"#000000"` | The color behind everything. |
| `font` | | A TTF or OTF file for every module that doesn't set its own. The path starts from the config's folder or from `~/`. Without it, mantel uses the font that comes with it. |
| `card` | `"#141618"` | The color of the boxes that `card = true` draws. |
| `card_border` | `"#24272b"` | The color of their edges. |
| `language` | `"en"` | The language of the screen: `"en"`, `"de"`, `"es"`, `"fr"`, `"it"`, `"nl"` or `"pt"`. Commands and messages stay in English. |
| `touch` | `true` | Whether [touch](../README.md#touch) works. A mouse counts too. |
| `stats` | `false` | Shows frames per second, CPU, memory and temperature in a corner, and logs them about once a minute. `fps` needs a `flip-clock`. |

## pages

```toml
[pages]
every = "1m"

[pages.home]
enabled = ["weather", "calendar"]

[pages.photos]
enabled = ["images"]
from = "20:00"
to = "23:30"
```

| Setting | Default | |
|---|---|---|
| `every` | `"1m"` | How long each page stays, `"5s"` or more. It goes in `[pages]` itself. |

Each page is a section `[pages.<name>]`:

| Setting | Default | |
|---|---|---|
| `enabled` | | The modules that are only on this page and others that list them. |
| `from`, `to` | | Only shows the page between these times, on a 24-hour clock. Leave out both to show it all day. |
| `weekdays` | | Only shows the page on these days, such as `["saturday", "sunday"]`. A night that `from` and `to` make counts for the day it starts on. |

## night

```toml
[night]
from = "sunset"
to = "07:00"
screen = "dim"
latitude = 38.8895
longitude = -77.0353
```

| Setting | Default | |
|---|---|---|
| `from`, `to` | | When the night starts and ends: a time like `"23:00"`, `"sunset"` or `"sunrise"`. |
| `screen` | `"off"` | `"off"` turns the monitor off, which needs `wlopm`. `"dim"` darkens the picture. |
| `brightness` | `30` | Percent, from 5 to 95. Only with `screen = "dim"`. |
| `latitude`, `longitude` | | Where the sun rises and sets. Only with `"sunset"` or `"sunrise"`. |

## Every module

```toml
[date]
x = "3%"
y = "4%"
size = 40
anchor = "top-left"
width = "30%"
card = true
title = "TODAY"
```

| Setting | Default | |
|---|---|---|
| `x`, `y` | | Where it goes, in pixels like `200` or as part of the screen like `"50%"`. |
| `size` | | Its height, in pixels or as part of the screen's height. For most modules this is the height of the letters, as the sections below say. |
| `anchor` | `"center"` | Which point of it sits at `x` and `y`: `"center"`, `"top-left"`, `"top"`, `"top-right"`, `"left"`, `"right"`, `"bottom-left"`, `"bottom"` or `"bottom-right"`. |
| `layer` | `0` | A higher layer is drawn over a lower one. It can be negative. |
| `font` | | A TTF or OTF file, as under `[screen]`. |
| `width` | | Its width, in pixels or as part of the screen's width. Without it, lists get a width that goes with their `size`, `news` takes 80% of the screen, and the others are as wide as what they show. |
| `card` | `false` | Draws a box behind it. |
| `title` | | A heading over it. |
| `when` | | Only shows it at these times, such as `when = { from = "06:00", to = "11:00", weekdays = ["monday"] }`. |

`when` can have:

| Setting | Default | |
|---|---|---|
| `from`, `to` | | From when to when, on a 24-hour clock. Leave out both for the whole day. |
| `weekdays` | | A list of days, `"monday"` to `"sunday"`. A night that `from` and `to` make counts for the day it starts on. |

## clock

```toml
[clock]
x = "50%"
y = "44%"
size = "36%"
```

| Setting | Default | |
|---|---|---|
| `hours` | `12` | `12` or `24`. |
| `ampm` | `false` | Shows AM or PM. With `hours = 24` it never does. |
| `seconds` | `false` | Shows the seconds. |
| `timezone` | | Another time zone, like `"Europe/Paris"`. Without it, the time zone of your Pi. |
| `color` | `"#ffffff"` | |
| `shadow` | `false` | Keeps it readable over pictures. |

## flip-clock

A clock with split flaps that turn as the time changes.

```toml
[flip-clock]
x = "50%"
y = "44%"
size = "36%"
hours = 24
```

| Setting | Default | |
|---|---|---|
| `hours` | `12` | `12` or `24`. |
| `ampm` | `false` | Shows AM or PM. With `hours = 24` it never does. |
| `seconds` | `false` | Shows the seconds. |
| `timezone` | | Another time zone, like `"Europe/Paris"`. Without it, the time zone of your Pi. |

## analog-clock

A clock with hands. `size` is its width and its height.

```toml
[analog-clock]
x = "50%"
y = "44%"
size = "50%"
```

| Setting | Default | |
|---|---|---|
| `numbers` | `true` | The numbers 1 to 12. |
| `face` | | The color of the dial, like `"#1c1c1e"`. Without it there is only the background. |
| `timezone` | | Another time zone, like `"Europe/Paris"`. Without it, the time zone of your Pi. |
| `color` | `"#ffffff"` | |

## date

```toml
[date]
x = "50%"
y = "69%"
size = "4%"
format = "%A, %B %-d"

[date.tokyo]
x = "50%"
y = "76%"
size = "3%"
format = "Tokyo  %-I:%M %p"
timezone = "Asia/Tokyo"
```

| Setting | Default | |
|---|---|---|
| `format` | | What to show, in [strftime's codes](https://docs.rs/jiff/latest/jiff/fmt/strtime/index.html#conversion-specifications). Without it, the date is written the way its language does. |
| `timezone` | | Another time zone, like `"Europe/Paris"`. Without it, the time zone of your Pi. |
| `color` | `"#999999"` | |
| `shadow` | `false` | Keeps it readable over pictures. |

## weather

`size` is the height of it all, or of the weather now with `layout = "stacked"`.

```toml
[weather]
x = "3%"
y = "4%"
size = "12%"
anchor = "top-left"
latitude = 38.8895
longitude = -77.0353
```

| Setting | Default | |
|---|---|---|
| `latitude`, `longitude` | | The place. |
| `source` | `"weather.gov"` | Only covers the United States. `"open-meteo"` covers the world, and is the one to use with any other language than English. |
| `units` | `"imperial"` | Or `"metric"`. |
| `current` | `true` | The weather now. |
| `days` | `3` | How many days to show, from 0 to 6. |
| `hours` | `0` | How many of the next hours to show, up to 12. |
| `clock` | `12` | `12` or `24`, for those hours. |
| `today` | `true` | `false` starts with tomorrow. |
| `feels_like` | `true` | What it feels like, if that differs. |
| `words` | `true` | Such as "Partly cloudy". |
| `wind`, `humidity` | `false` | The wind and the humidity now. |
| `uv` | `false` | The UV index now. Only with open-meteo. |
| `icons` | `true` | |
| `lows` | `true` | The low of each day's night. |
| `rain` | `false` | The chance of rain or snow, from 10%. |
| `warnings` | `false` | Such as "Winter Storm Warning until Fri 6 PM". Only with weather.gov. |
| `layout` | `"row"` | `"stacked"` has a line for each day. |
| `color` | `"#ffffff"` | |

It looks for warnings every 5 minutes and shows the two most severe. For a line that only shows while there is one, use
a section of its own:

```toml
[weather.alert]
x = "50%"
y = "2%"
size = "12%"
latitude = 38.8895
longitude = -77.0353
current = false
days = 0
warnings = true
```

## radar

A map of the rain and snow around a place. `size` is its height.

```toml
[radar]
x = "78%"
y = "50%"
size = "50%"
latitude = 38.8895
longitude = -77.0353
```

| Setting | Default | |
|---|---|---|
| `latitude`, `longitude` | | The middle of the map. |
| `source` | `"weather.gov"` | Covers the United States. `"rainviewer"` covers the parts of the world that have a radar. |
| `across` | `"300 km"` | How far it is from one side of the map to the other: 50 to 3000 km, or in miles, like `"200 miles"`. |
| `shape` | `"1:1"` | Width to height. |
| `loop` | `false` | Plays the last hour again and again, in steps of ten minutes. |
| `towns` | `true` | |
| `time` | `true` | When the picture is from. |
| `hours` | `12` | Or `24`, for that time. |

It looks for new pictures every five minutes. They fade once they are half an hour old, because the network or the
source is down. The map itself is part of mantel and needs no network.

## air

`size` is the height of the number.

```toml
[air]
x = "3%"
y = "30%"
size = "4%"
latitude = 38.8895
longitude = -77.0353
```

| Setting | Default | |
|---|---|---|
| `latitude`, `longitude` | | The place. |
| `scale` | `"us"` | The air quality index to use: `"us"` or `"eu"`. |
| `words` | `true` | What the number means, such as "Moderate". |
| `color` | `"#ffffff"` | |

## sun

`size` is the height of the letters.

```toml
[sun]
x = "3%"
y = "40%"
size = "2.4%"
latitude = 38.8895
longitude = -77.0353
```

| Setting | Default | |
|---|---|---|
| `latitude`, `longitude` | | The place. |
| `hours` | `12` | `12` or `24`. |
| `timezone` | | The time zone of the place, like `"Europe/Paris"`. Without it, the time zone of your Pi. |
| `sun` | `true` | Sunrise and sunset. |
| `moon` | `true` | A picture of the moon and its phase. |
| `color` | `"#ffffff"` | |

It works without a network. The times are right to about a minute for a flat horizon.

## news

`size` is the height of the letters.

```toml
[news]
x = "50%"
y = "95%"
size = "3.5%"
anchor = "bottom"
width = "80%"
feeds = ["https://feeds.npr.org/1001/rss.xml"]
```

| Setting | Default | |
|---|---|---|
| `feeds` | | Links to RSS or Atom feeds. They can have a login, like a [calendar](#calendar)'s. |
| `every` | `"15s"` | How long each headline stays. |
| `lines` | `2` | Longer headlines are cut short. |
| `summary` | `0` | How many lines to show of the text that a feed has about a headline. |
| `hide` | | Headlines to leave out: `hide = ["election"]` hides those with one of these. Capitals don't matter, and only whole words count. |
| `source` | `true` | Which feed a headline is from. |
| `age` | `true` | How long ago it came out. |
| `color` | `"#ffffff"` | |

It goes through the 20 newest headlines and looks for new ones every 10 minutes.

## calendar

`size` is the height of the letters.

```toml
[calendar]
x = "50%"
y = "4%"
size = "2.1%"
anchor = "top"
width = "30%"
calendars = [
  { link = "webcal://example.com/family.ics", color = "#ff6b6b" },
  { link = "https://example.com/work.ics" },
]
```

| Setting | Default | |
|---|---|---|
| `calendars` | | One entry for each calendar, with the settings below. |
| `events` | `5` | The most to show. |
| `days` | `365` | How far ahead to look. |
| `hours` | `12` | `12` or `24`. |
| `hide` | | Events to leave out: `hide = ["busy", "team sync"]` hides those with one of these in their title. Capitals don't matter, and only whole words count. |
| `dots` | `true` | The colors that show which calendar an event is from. |
| `times` | `true` | `false` only shows the day. |
| `layout` | `"list"` | `"days"` has a heading for each day, and `"month"` draws the whole month. |
| `week_starts` | `"sunday"` | Or `"monday"`. Only for a month. |
| `heading` | `true` | The month's name. Only for a month. |
| `color` | `"#ffffff"` | |

Each entry of `calendars` has:

| Setting | Default | |
|---|---|---|
| `link` | | The ICS link that iCloud, Google or Outlook gives you. Anyone who has it can read the calendar. If a server asks for a login, write it as `https://name:password@example.com/a.ics`, with `%40` for an `@` in the password. |
| `file` | | Or an ICS file on this machine, which starts with `/` or `~/`. |
| `color` | `"#5cb0ff"` | The color of its dots. |

A month has a dot under a day for each calendar that has something on it, up to three. `events`, `days`, `hours` and
`times` do nothing there.

## sports

Today's games of your teams: the start, then the score. A game that goes on past midnight stays until it is over. `size` is
the height of one game.

```toml
[sports]
x = "98%"
y = "4%"
size = "6.4%"
anchor = "top-right"
width = "30%"
teams = ["nba/ny", "nfl/nyg", "ncaab/151"]
```

| Setting | Default | |
|---|---|---|
| `teams` | | The league, a slash, and the code or number in the address of the team's page on espn.com. |
| `logos` | `true` | |
| `names` | `true` | `false` leaves only the logos. |
| `league` | `true` | Such as "NBA" under the time. |
| `hours` | `12` | `12` or `24`. |
| `color` | `"#ffffff"` | |

The leagues are `nfl`, `nba`, `wnba`, `mlb`, `nhl`, `mls`, `epl`, `ncaaf`, `ncaab` and `ncaaw`.

## images

`size` is the height of the picture.

```toml
[images]
x = "50%"
y = "50%"
size = "100%"
layer = -1
folder = "~/Pictures/vacation"
```

| Setting | Default | |
|---|---|---|
| `folder` | | A folder on this machine, which starts with `/` or `~/`. With a `link`, a folder in the bucket, or the whole bucket if you leave it out. |
| `every` | `"30s"` | How long each picture stays. |
| `shape` | `"16:9"` | Width to height. |
| `fit` | `"crop"` | `"whole"` shows all of each picture. |
| `link` | | The S3 API link of an R2 or other S3 bucket, which ends in the bucket's name. |
| `key_id`, `secret_key` | | Its key. Use one that can only read that bucket. Only with a `link`. |
| `region` | `"auto"` | For buckets outside R2. Only with a `link`. |

Pictures in the folders inside it are shown too, and hidden files are skipped. New, changed and removed pictures are
noticed within about a minute, or an hour for a bucket. Mantel only reads the folder.

JPEG, PNG and WebP pictures work, up to 8192 pixels on a side. iPhone HEIC photos have to be exported as JPEG first.

```toml
[images.bucket]
x = "50%"
y = "50%"
size = "100%"
link = "https://1234abcd.r2.cloudflarestorage.com/photos"
folder = "vacation"
key_id = "..."
secret_key = "..."
```

## countdown

`size` is the height of the letters.

```toml
[countdown]
x = "50%"
y = "80%"
size = "3%"
to = "2027-07-04"
name = "Summer vacation"
```

| Setting | Default | |
|---|---|---|
| `to` | | The day, or with a time as in `"2027-07-04 18:00"`. |
| `name` | | What happens then. |
| `yearly` | `false` | Starts over each year, for birthdays. |
| `color` | `"#ffffff"` | |

With a time it counts hours and minutes on the last day. Afterwards it shows nothing.

## todo

`size` is the height of the letters.

```toml
[todo]
x = "3%"
y = "50%"
size = "2.4%"
anchor = "left"
width = "25%"
file = "~/todo.md"
```

| Setting | Default | |
|---|---|---|
| `file` | | A Markdown or todo.txt file, which starts with `/` or `~/`. |
| `items` | `8` | The most to show. |
| `done` | `false` | Also shows what is ticked off. |
| `color` | `"#ffffff"` | |

- In Markdown, `- [ ] Milk` is an item and `- [x] Milk` is done. Everything else in the file is left out.
- In a [todo.txt](https://github.com/todotxt/todo.txt) file, whose name ends in `.txt`, every line is an item. Priorities
  like `(A)` come first.

## stocks

The prices of stocks and funds that trade in the United States, from [Finnhub](https://finnhub.io/). `size` is the height of
the letters.

```toml
[stocks]
x = "97%"
y = "50%"
size = "2.4%"
anchor = "right"
width = "28%"
key = "..."
symbols = ["AAPL", "BRK.B", "SPY"]
```

| Setting | Default | |
|---|---|---|
| `key` | | From your account at Finnhub. |
| `symbols` | | What to show, by the symbols of the exchange. |
| `every` | `"15m"` | How often to look, `"1m"` or more. |
| `change` | `true` | How much the price changed since the last close, in percent. |
| `color` | `"#ffffff"` | |

Finnhub's plans are [for personal use](https://finnhub.io/terms-of-service), so not for a business or a public place, and not
for people who work with securities. Each symbol is a request every time. One that your plan doesn't have shows a dash.

The prices fade if there are no new ones for five times `every`. They can be late or wrong, so don't trade by them.

## traffic

How long a drive takes now, from [TomTom](https://developer.tomtom.com/). `size` is the height of the letters.

```toml
[traffic]
x = "97%"
y = "70%"
size = "2.4%"
anchor = "right"
width = "28%"
key = "..."
routes = [{ name = "Work", from = [38.8895, -77.0353], to = [39.2904, -76.6122] }]
```

| Setting | Default | |
|---|---|---|
| `key` | | From your account at TomTom. |
| `routes` | | The drives to show, with the settings below. |
| `every` | `"10m"` | How often to look, `"1m"` or more. |
| `delay` | `true` | Shows how much of the time is because of traffic, if it is a minute and a tenth of the drive or more. |
| `color` | `"#ffffff"` | |

Each entry of `routes` has:

| Setting | Default | |
|---|---|---|
| `name` | | What to call it. |
| `from`, `to` | | The latitude and longitude of both ends. |
| `through` | `[]` | Places on the way, if TomTom would take another road: `[[39.1, -76.8]]`. |

The free plan has [20,000 requests a month](https://docs.tomtom.com/pricing). Every route is one each time, so a route takes
about 4,500 a month with the default `every`. TomTom answers no more until the next month once they are used up. Its terms ask for
the copyright notice under the times. The times fade if there are no new ones for five times
`every`. `when` takes the module off the screen, but it goes on asking.

## home-assistant

`size` is the height of the letters.

```toml
[home-assistant]
x = "3%"
y = "50%"
size = "2.4%"
anchor = "left"
width = "30%"
link = "http://homeassistant.local:8123"
token = "..."
entities = [
  { id = "sensor.living_room_temperature", name = "Living room" },
  { id = "light.kitchen", tap = true },
]
```

| Setting | Default | |
|---|---|---|
| `link` | | Where Home Assistant is. With `http://`, the token crosses your home network unencrypted. |
| `token` | | A long-lived access token. |
| `entities` | | What to show, with the settings below. |
| `every` | `"30s"` | How often to look, `"5s"` or more. |
| `color` | `"#ffffff"` | |

Each entry of `entities` has:

| Setting | Default | |
|---|---|---|
| `id` | | What Home Assistant calls it, such as `"light.kitchen"`. |
| `name` | | What to call it on the screen. Without it, the name that Home Assistant has. |
| `tap` | `false` | A tap on its line switches it. |

A tap turns a `light`, `switch`, `fan` or `input_boolean` on or off, opens or closes a `cover`, starts a `scene` or
`script`, and presses a `button` or `input_button`. Locks and alarms can't be tapped. Anyone who reaches the screen can
tap it, so leave `tap` off for a `cover` that is a garage door.

To make a token, click your name in Home Assistant, open Security, and create one under Long-lived access tokens. It can
do everything that you can, so it is safer to add a separate user for mantel and make it there.

The states fade if Home Assistant can't be reached for five times `every`.

## now-playing

What a player of Home Assistant plays: music, a film or a program. Home Assistant can connect to Spotify, Sonos, Apple TV,
Chromecast and many others. The module is gone while nothing plays, and faded while it is paused. `size` is the height of
the cover.

```toml
[now-playing]
x = "50%"
y = "90%"
size = "10%"
card = true
link = "http://homeassistant.local:8123"
token = "..."
players = ["media_player.living_room", "media_player.spotify"]
```

| Setting | Default | |
|---|---|---|
| `link` | | As in `home-assistant`. |
| `token` | | As in `home-assistant`. |
| `players` | | The first of these that plays something is shown. |
| `every` | `"10s"` | How often to look, `"5s"` or more. |
| `cover` | `true` | The picture of the album or film. |
| `artist` | `true` | The artist, or the name of the series. |
| `album` | `false` | |
| `tap` | `true` | A tap pauses it and goes on. |
| `color` | `"#ffffff"` | |

If a cover is on another server, such as Spotify's, mantel gets it from there without the token.

## text

`size` is the height of the letters. With a `width`, long lines wrap.

```toml
[text]
x = "50%"
y = "80%"
size = "4%"
text = """
Good morning
Have a nice day"""

[text.chores]
x = "50%"
y = "90%"
size = "3%"
texts = ["Water the plants", "Take out the recycling"]
every = "24h"
```

With `when`, a text can greet you in the morning only, or remind you of something on the right day:

```toml
[modules]
enabled = ["text.morning", "text.bins"]

[text.morning]
x = "50%"
y = "80%"
size = "4%"
text = "Good morning"
when = { from = "06:00", to = "11:00" }

[text.bins]
x = "50%"
y = "80%"
size = "4%"
text = "The bins go out tonight"
when = { from = "17:00", to = "23:00", weekdays = ["tuesday"] }
```

| Setting | Default | |
|---|---|---|
| `text` | | What to show. |
| `texts` | | Several that take turns, in place of `text`. |
| `every` | `"1h"` | How long each of the `texts` stays. `"24h"` changes at midnight. |
| `color` | `"#ffffff"` | |
| `weight` | `500` | How bold it is, from 100 to 900. The font that comes with mantel has 400, 500 and 600. |
| `shadow` | `false` | Keeps it readable over pictures. |

## qr

`size` is the height of the white field, or a little less to keep it sharp.

```toml
[qr]
x = "97%"
y = "95%"
size = "20%"
anchor = "bottom-right"
wifi = "Guests"
password = "long-enough"

[qr.menu]
x = "3%"
y = "95%"
size = "20%"
anchor = "bottom-left"
text = "https://example.com"
```

| Setting | Default | |
|---|---|---|
| `wifi` | | The name of a network that phones can join with it. |
| `password` | | Its password. Leave it out for an open network. |
| `text` | | A link or anything else, in place of `wifi`. |

Everybody who sees the screen can join, so a guest network is the better one to show.

## system

`size` is the height of the letters.

```toml
[system]
x = "3%"
y = "95%"
size = "2%"
anchor = "bottom-left"
width = "22%"
show = ["temperature", "memory", "address"]
```

| Setting | Default | |
|---|---|---|
| `show` | `["temperature", "memory", "disk", "uptime"]` | What to show, in this order. `"address"` is its address on your network. |
| `units` | `"imperial"` | Or `"metric"`. |
| `color` | `"#ffffff"` | |

`memory` is what is in use, and `disk` what is free. A dash means that there is nothing to read, such as no network. It looks once a
minute.

## updates

A line that says when there is a newer version of mantel, and is not there at other times. It asks GitHub twice a day.

```toml
[updates]
x = "50%"
y = "99%"
size = "1.6%"
anchor = "bottom"
```

| Setting | Default | |
|---|---|---|
| `color` | `"#999999"` | |

## assistant

What Claude or ChatGPT says to a prompt of your own, and to questions. `size` is the height of the letters.

```toml
[assistant]
x = "50%"
y = "80%"
size = "3%"
service = "claude"
key = "..."
prompt = "Say good morning, and tell us something that happened on this day in history."
at = ["06:00"]
```

| Setting | Default | |
|---|---|---|
| `service` | | `"claude"` or `"chatgpt"`. |
| `key` | | An API key, from [platform.claude.com](https://platform.claude.com) or [platform.openai.com](https://platform.openai.com). |
| `model` | | Without it, `claude-opus-5-6` or `gpt-6.2-sol`. |
| `prompt` | | What to ask it every day. Without it, there is nothing on the screen until somebody asks something. |
| `at` | `["06:00"]` | When to ask the `prompt` again, on a 24-hour clock. It also asks when mantel starts. |
| `web` | `false` | Lets it search the web, for news or the weather. |
| `voice` | `false` | Shows a microphone to tap and ask. See below. |
| `voice_key` | | An OpenAI key, to turn speech into text. Not needed with `service = "chatgpt"`. |
| `voice_command` | | A command that turns speech into text on this machine instead. |
| `microphone` | `"default"` | A name from `arecord -L`. |
| `stay` | `"5m"` | How long the answer to a question stays, up to `"24h"`. |
| `lines` | `8` | The most lines of an answer. It is asked to keep to that. |
| `source` | `true` | Which service wrote it, and the websites it used. |
| `color` | `"#ffffff"` | |

To ask something, run `mantel ask "How far away is the moon?"` on the Pi. A question can follow up on the last ones while
their answer is on the screen. If the assistant is on another page, that page comes first, and
stays until a minute after the answer.

### Asking by voice

This is new, and nobody has tried it with a real microphone yet.

```toml
[assistant]
x = "50%"
y = "80%"
size = "3%"
service = "claude"
key = "..."
voice = true
voice_key = "..."
```

Tap the module, or run `mantel listen` from a button, and ask. It stops listening after a pause of a second and a half,
at the next tap, or after 30 seconds. The microphone is off at all other times, and there is no word that wakes it.

It records with `arecord`, which `sudo apt install alsa-utils` installs. If it says that it can't record, look for your
microphone in `arecord -L`, and set `microphone` to a name like `"plughw:CARD=Device,DEV=0"`.

Claude doesn't turn speech into text, so that takes OpenAI or a program on the Pi. Such a program gets the path of a WAV
file after its command, and prints the text. With [whisper.cpp](https://github.com/ggml-org/whisper.cpp), for example:

```toml
[assistant]
x = "50%"
y = "80%"
size = "3%"
service = "claude"
key = "..."
voice = true
voice_command = "~/whisper.cpp/build/bin/whisper-cli -m ~/whisper.cpp/models/ggml-base.en.bin -nt -np -f"
```

It has a minute for that. Small models are faster and make more mistakes.

### Cost and privacy

- **It costs money.** You pay the service for each answer, and more with `web`. A subscription to Claude or ChatGPT
  doesn't include the API. Set a spending limit where you got the key.
- **What it sends:** your prompt or question, the language of the screen, and the date and time. Nothing else that is on
  the screen. With `voice`, OpenAI also gets the recording, unless there is a `voice_command`. Mantel doesn't keep
  recordings. Your agreement with the service says how long it keeps that. ChatGPT is asked not to store it.
- Answers can be wrong.

## script

`size` is the height of the letters.

```toml
[script.uptime]
x = "3%"
y = "95%"
size = "2.5%"
anchor = "bottom-left"
command = "uptime -p"
```

| Setting | Default | |
|---|---|---|
| `command` | | What to run, with `sh` in your home folder. |
| `every` | `"1m"` | How long to wait before running it again. |
| `timeout` | `"10s"` | It is stopped if it takes longer. |
| `lines` | `1` | The most lines to show. |
| `color` | `"#ffffff"` | |

If it fails, the screen shows the exit code and the last line of its error output. Programs that it leaves in the
background are stopped when it ends. Longer lines than its `width` are cut short.

[Script recipes](scripts.md) has commands to copy.
