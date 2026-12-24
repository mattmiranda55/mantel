# mantel

A customizable always-on dashboard for the Raspberry Pi and other Linux machines, written in Rust with
[Rune](https://github.com/anomalyco/rune).

It is in beta. The modules are a clock, a flip clock, the date, weather, news headlines, calendars, sports
scores, pictures, air quality, the sun and moon, countdowns, to-do lists, Home Assistant, QR codes, your own text and
the output of your own scripts.

![Weather, events and games over a large clock, with a headline below](docs/images/family.png)

This is the `family` [layout](#example-layouts), with made-up data.

## Install

It needs a Raspberry Pi with the 64-bit Raspberry Pi OS and its desktop, or a PC with 64-bit Linux (x86_64) and a
desktop that uses Wayland or X11. Only the Pi 4 has been tested and measured with a real screen.

```sh
curl -fsSL https://raw.githubusercontent.com/mattmiranda55/mantel/master/install.sh | bash
```

This puts the newest release in `~/.local/bin` and writes `~/.config/mantel.toml` if you have none. Then
show the dashboard:

```sh
mantel start
```

On a Pi, the screen stays black for about four minutes the first time, while it prepares its graphics.

`mantel start` runs it as a systemd user service, now and at every login. `mantel help` lists the other
commands.

`mantel update` installs the newest release and restarts the dashboard if it is running. Your config stays as
it is. Until there is a stable release, that is the newest beta. After it, betas are only for those who ask:

```sh
MANTEL_BETA=1 mantel update
```

It never goes back to an older version, unless you name one: `MANTEL_VERSION=v0.1.0-beta.1 mantel update`. In
v0.1.0-beta.1 itself there is no `update` yet, so run the install command again there.

## Example layouts

- [`family`](docs/images/family.png): weather, events and games over a large clock, with headlines below
- [`desk`](docs/images/desk.png): a smaller clock with weather and headlines, for a side monitor
- [`agenda`](docs/images/agenda.png): a long list of events beside the time and the weather
- [`photos`](docs/images/photos.png): your own pictures from `~/Pictures` on the whole screen, with the time and date
- `pages`: the `family` layout by day, and [your pictures](docs/images/pages.png) in the evening

`mantel init` never overwrites a config, so rename yours first:

```sh
mv ~/.config/mantel.toml ~/.config/mantel.old.toml
mantel init family
```

They start with public examples. The comments in the file show where your location, calendars and teams go.

## Config

List the modules you want, then give each one a section:

```toml
[modules]
enabled = ["clock", "date"]

[clock]
x = "50%"
y = "44%"
size = "36%"

[date]
x = "50%"
y = "69%"
size = "4%"
```

`font` sets a TTF or OTF file, under `[screen]` for everything or in one module's section. The path
starts from the config's folder, or from `~/`.

`language` under `[screen]` sets the language of the screen: `"en"`, `"de"`, `"es"`, `"fr"`, `"it"`, `"nl"` or
`"pt"`. weather.gov and ESPN only write English, so set `source = "open-meteo"` for the weather with any
other. Commands and error messages stay in English.

Without a `format`, a `date` is written the way its language does. A `format` takes
[strftime's codes](https://docs.rs/jiff/latest/jiff/fmt/strtime/index.html#conversion-specifications), with the
names of days and months in that language.

Any module can also have a box around it and a heading:

```toml
card = true
title = "UPCOMING EVENTS"
width = 590               # or "30%"
```

`card` and `card_border` under `[screen]` set the colors of the boxes.

To use a module more than once, add a label to its name:

```toml
[modules]
enabled = ["weather", "weather.paris"]

[weather.paris]
x = "3%"
```

A label can have letters, digits, `-` and `_`. `mantel config export` shows labels, so leave out anything
private.

## Pages

Several layouts can take turns:

```toml
[modules]
enabled = ["clock"]       # on every page

[pages]
every = "1m"              # how long each page stays, "5s" or more

[pages.home]
enabled = ["weather", "calendar"]

[pages.photos]
enabled = ["images", "date"]
from = "20:00"            # only between these times, on a 24-hour clock
to = "23:30"
```

Pages take turns in the order of the file. One with `from` and `to` is left out for the rest of the day,
and `to` can be on the next day, as in `from = "22:00"` and `to = "06:00"`. If only one page is left, it
stays.

A module can be on more than one page, in the same place on each. For another place or size, add a label:
`clock.small` with a section `[clock.small]`. A module that is in `[modules]` is on every page already, so
no page can list it. What is on another page keeps loading, so it is up to date when its page comes.

`[screen]` is the same for all pages. `mantel init pages` writes an example.

## Night

```toml
[night]
from = "23:00"
to = "07:00"
screen = "off"            # turn the monitor off, or "dim"
brightness = 30           # percent, only with "dim"
```

`from` and `to` can also be `"sunset"` and `"sunrise"`, with the `latitude` and `longitude` of your place in the same
section. `mantel config export` hides both.

Turning the monitor off needs `wlopm`, which Raspberry Pi OS has. Elsewhere it is
`sudo apt install wlopm`, and it works on Wayland desktops like labwc and Sway. The monitor comes back on
when mantel stops. Not every monitor goes dark when its signal ends, so try it once.

## Buttons and sensors

These commands reach the mantel that is running, from a script, a button, a motion sensor, or over SSH:

```sh
mantel page               # name the pages, with a mark at the one on screen
mantel page photos        # or next, or previous
mantel screen off         # or on
mantel screen auto        # go by the night again
mantel say "Dinner is ready"          # in the middle of the screen for 30 seconds
mantel say --for 5m "Dinner is ready"
mantel say --clear
```

A page picked this way stays for at least one `every`, even outside its hours. A change waits up to three seconds if the
flip clock is turning.

`mantel screen on` and `off` count until the night next starts or ends, or for good without a `[night]`. A new start of
mantel forgets them. `off` needs `wlopm`, as above.

`mantel say` shows up to 200 characters. A new message replaces the one before it. If the monitor is off, it goes on for as
long as the message shows.

## Modules

### Clocks

```toml
[clock]
x = "50%"
y = "44%"
size = "36%"
hours = 12                # or 24
seconds = false
color = "#ffffff"
shadow = false            # true keeps it readable over pictures
```

For split flaps that turn as the time changes, use `flip-clock` instead. It only takes
`hours` and `seconds`. `date` also has `color` and `shadow`.

### Weather

```toml
[weather]
x = "3%"
y = "4%"
size = "12%"
anchor = "top-left"
latitude = 38.8895
longitude = -77.0353
source = "weather.gov"    # or "open-meteo", for places outside the United States
units = "imperial"        # or "metric"
current = true            # the weather now
days = 3                  # 0 to 6
hours = 0                 # how many of the next hours to show, up to 12
clock = 12                # or 24
today = true              # false starts with tomorrow
feels_like = true         # what it feels like, if that differs
words = true              # "Partly cloudy"
icons = true
lows = true               # the low of each day's night
rain = false              # the chance of rain or snow, from 10%
warnings = false          # such as "Winter Storm Warning until Fri 6 PM", with weather.gov
layout = "row"            # or "stacked", with a line for each day
```

Forecasts come from [weather.gov](https://www.weather.gov), which only covers the United States. For
anywhere else, set `source = "open-meteo"`. Neither needs a key.

It looks for warnings every 5 minutes and shows the two most severe. For a line that only shows while there
is a warning, use a section of its own with `current = false`, `days = 0` and `warnings = true`.

[Weather data by Open-Meteo.com](https://open-meteo.com/), under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Mantel rounds the numbers and works out each
day's high, low and icon from the hourly forecast. Open-Meteo is free for non-commercial use, up to 10,000
requests a day. Mantel makes about 144.

### Air quality

```toml
[air]
x = "3%"
y = "30%"
size = "4%"               # the height of the number
anchor = "top-left"
latitude = 38.8895
longitude = -77.0353
scale = "us"              # or "eu"
words = true              # "Moderate"
```

[Air quality data by Open-Meteo.com](https://open-meteo.com/en/docs/air-quality-api), under the same terms as the
weather. It contains modified Copernicus Atmosphere Monitoring Service information 2026. Neither the European
Commission nor ECMWF is responsible for any use of it. The words are those of
[AirNow](https://www.airnow.gov/aqi/aqi-basics/) and the
[European Environment Agency](https://airindex.eea.europa.eu/AQI/index.html).

### Sun and moon

```toml
[sun]
x = "3%"
y = "40%"
size = "2.4%"             # the height of the letters
anchor = "top-left"
latitude = 38.8895
longitude = -77.0353
hours = 12                # or 24
sun = true                # sunrise and sunset
moon = true               # a picture of the moon and its phase
```

It works without a network. The times are right to about a minute for a flat horizon, and are in the time zone of
your Pi.

### News

```toml
[news]
x = "50%"
y = "95%"
size = "3.5%"             # the height of the letters
anchor = "bottom"
feeds = ["https://feeds.npr.org/1001/rss.xml"]
every = "15s"
width = "80%"
lines = 2                 # longer headlines are cut short
source = true             # which feed a headline is from
age = true                # how long ago it came out
```

RSS and Atom feeds work. It goes through the 20 newest headlines and looks for new ones every 10
minutes.

### Calendars

```toml
[calendar]
x = "50%"
y = "4%"
size = "2.1%"             # the height of the letters
anchor = "top"
width = "30%"
events = 5                # the most to show
days = 365                # how far ahead to look
hours = 12                # or 24
dots = true               # the colors that show which calendar an event is from
times = true              # false only shows the day
layout = "list"           # or "days", with a heading for each day, or "month"
calendars = [
  { link = "webcal://example.com/family.ics", color = "#ff6b6b" },
  { link = "https://example.com/work.ics" },
]
```

`layout = "month"` draws the whole month, with a dot under a day for each calendar that has something on it, up to
three. `events`, `days`, `hours` and `times` do nothing there, but it has two settings of its own:

```toml
week_starts = "sunday"    # or "monday"
heading = true            # the month's name
```

This works with the ICS links that iCloud, Google and Outlook give you for a calendar. Anyone with such
a link can read the calendar, so keep it to yourself. `mantel config export` hides it.

### Sports

```toml
[sports]
x = "98%"
y = "4%"
size = "6.4%"             # the height of one game
anchor = "top-right"
width = "30%"
teams = ["nba/ny", "nfl/nyg", "ncaab/151"]
keep = "18h"              # how long a score stays, from the start of the game
ahead = "168h"            # leaves out games further away than this
logos = true
names = true              # false leaves only the logos
league = true             # "NBA" under the time
hours = 12                # or 24
```

Each team shows the game that is on, then its last score, then its next game. The leagues are `nfl`,
`nba`, `wnba`, `mlb`, `nhl`, `mls`, `epl`, `ncaaf`, `ncaab` and `ncaaw`. After the slash goes the code or
number in the address of the team's page on espn.com. Scores come from ESPN, which has no official API,
so they can stop working without notice.

`weather`, `news`, `calendar` and `sports` also take a `color`.

### Pictures

```toml
[images]
x = "50%"
y = "50%"
size = "100%"
layer = -1                # behind everything else
folder = "~/Pictures/vacation"
every = "30s"
shape = "16:9"
fit = "crop"              # or "whole", to show all of each picture
```

`folder` starts with `/` or `~/`. Pictures in the folders inside it are shown too, and hidden files are
skipped. New, changed and removed pictures are noticed within about a minute, so a USB drive can be plugged
in later. Mantel only reads the folder.

JPEG, PNG and WebP pictures work, up to 8192 pixels on a side. iPhone HEIC photos have to be exported as
JPEG first.

To show pictures from an R2 or other S3 bucket, add its link and key. `folder` is then a folder in the
bucket, and leaving it out shows the whole bucket:

```toml
link = "https://<account>.r2.cloudflarestorage.com/<bucket>"
folder = "vacation"
key_id = "..."
secret_key = "..."
```

`link` is the S3 API link in the bucket's settings. Use a key that can only read that bucket. For buckets
outside R2, also set `region`. New pictures appear within an hour.

### Scripts

```toml
[script.uptime]
x = "3%"
y = "95%"
size = "2.5%"             # the height of the letters
anchor = "bottom-left"
command = "uptime -p"
every = "1m"              # how long to wait before running it again
timeout = "10s"           # it is stopped if it takes longer
lines = 1                 # the most lines to show
width = "30%"             # longer lines are cut short
color = "#ffffff"
```

This shows what a command prints. It runs with `sh` in your home folder, so pipes and `~` work. If it
fails, the screen shows the exit code and the last line of its error output. Programs that it leaves in the
background are stopped when it ends. `mantel config export` hides the command.

[Script recipes](docs/scripts.md) has commands to copy, for the Pi's temperature, Pi-hole, prices, trains and
more.

### Countdowns

```toml
[countdown]
x = "50%"
y = "80%"
size = "3%"               # the height of the letters
anchor = "center"
to = "2027-07-04"         # or with a time, as in "2027-07-04 18:00"
name = "Summer vacation"
yearly = false            # true starts over each year, for birthdays
color = "#ffffff"
```

It says "12 days until Summer vacation", and "Summer vacation is today" on the day. With a time it counts
hours and minutes on the last day. Afterwards it shows nothing. For more than one, add labels, as in
`[countdown.birthday]`. `mantel config export` hides the name.

### To-do lists

```toml
[todo]
x = "3%"
y = "50%"
size = "2.4%"             # the height of the letters
anchor = "left"
width = "25%"
file = "~/todo.md"
items = 8                 # the most to show
done = false              # true also shows what is ticked off
color = "#ffffff"
```

The list is a file on the Pi, so you can change it over SSH, or from a phone with an app that syncs files,
such as Syncthing, Nextcloud or Obsidian. The screen follows within a few seconds.

- In Markdown, `- [ ] Milk` is an item and `- [x] Milk` is done. Everything else in the file is left out.
- In a [todo.txt](https://github.com/todotxt/todo.txt) file, whose name ends in `.txt`, every line is an
  item. Priorities like `(A)` come first.

### Home Assistant

```toml
[home-assistant]
x = "3%"
y = "50%"
size = "2.4%"             # the height of the letters
anchor = "left"
width = "30%"
link = "http://homeassistant.local:8123"
token = "..."             # a long-lived access token
every = "30s"             # "5s" or more
color = "#ffffff"
entities = [
  { id = "sensor.living_room_temperature", name = "Living room" },
  { id = "binary_sensor.front_door", name = "Front door" },
  { id = "light.kitchen" },
]
```

This shows the state of the things you list and changes nothing in your home. Without a `name` they are
called what Home Assistant calls them. The states fade if it can't be reached for five times `every`.

To make a token, click your name in Home Assistant, open Security, and create one under Long-lived access
tokens. It can do everything that you can, so it is safer to add a separate user for mantel and make it
there. With an `http://` link it crosses your home network unencrypted. `mantel config export` hides the
link, the token and the entities.

### Your own text

```toml
[text]
x = "50%"
y = "80%"
size = "4%"               # the height of the letters
text = """
Good morning
Have a nice day"""
color = "#ffffff"
weight = 500              # how bold it is. The font that comes with mantel has 400, 500 and 600
shadow = false            # true keeps it readable over pictures
```

With a `width`, long lines wrap. Several texts can take turns, such as quotes or chores:

```toml
[text.chores]
x = "50%"
y = "90%"
size = "3%"
texts = ["Water the plants", "Take out the recycling"]
every = "24h"             # changes at midnight. "1h" if you leave it out
```

`mantel config export` hides the texts.

### QR codes

```toml
[qr]
x = "97%"
y = "95%"
size = "20%"              # the height of the white field, or a little less to keep it sharp
anchor = "bottom-right"
wifi = "Guests"           # lets phones join this network
password = "..."          # leave it out for an open network

[qr.menu]
x = "3%"
y = "95%"
size = "20%"
anchor = "bottom-left"
text = "https://example.com"
```

A `title` with `card = true` says what the code is for. Everybody who sees the screen can join, so a guest network
is the better one to show. `mantel config export` hides all of it.

### The Pi itself

```toml
[system]
x = "3%"
y = "95%"
size = "2%"               # the height of the letters
anchor = "bottom-left"
width = "22%"
show = ["temperature", "memory", "disk", "uptime"]   # in this order
units = "imperial"        # or "metric"
color = "#ffffff"
```

`"address"` also shows its address on your network. `memory` is what is in use, and `disk` what is free. A dash means that
this machine doesn't have it. It looks once a minute.

## Changes and mistakes

Save the file and the screen changes. If there are mistakes in it, the screen names them with their lines and keeps
the last layout that worked. `mantel check` does the same in the terminal, and warns about modules that are off the screen.

## Building it

```sh
cargo run --release -- run --windowed --config src/starter.toml    # Esc or q closes it
```

Don't build it on a Pi, which runs out of memory. `scripts/deploy.sh` builds it on another computer and
installs it over SSH.

## License

[MIT](LICENSE)
