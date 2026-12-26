# mantel

A customizable always-on dashboard for the Raspberry Pi and other Linux machines, written in Rust with
[Rune](https://github.com/anomalyco/rune).

It is in beta. The modules are three clocks, the date, weather, a rain radar, news headlines, calendars, sports scores,
pictures, air quality, the sun and moon, countdowns, to-do lists, stock prices, traffic, Home Assistant, what is
playing, Claude or ChatGPT, QR codes, your own text, the Pi's own temperature and memory, and the output of your own
scripts.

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

The first time, a Pi has to prepare its graphics, which can take a few minutes. The dashboard shows after some seconds, but moves less
smoothly until then. At the end it goes black for a moment.

`mantel start` runs it as a systemd user service, now and at every login. If something is wrong, look here:

```sh
mantel status             # whether it is running
mantel logs               # its messages, such as why the weather can't load
mantel check              # mistakes in the config
```

`mantel help` lists the other commands. `mantel uninstall` removes the service and the program, and keeps your config.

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
- [`kitchen`](docs/images/kitchen.png): the days ahead, a to-do list, and the weather hour by hour under a clock. It also
  writes a first `~/todo.md` if you have none
- [`hallway`](docs/images/hallway.png): the clock, the weather and events, for a monitor turned on its side
- `night`: a dim clock and nothing else, for a bedroom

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

Any module can also come and go by the clock:

```toml
when = { from = "06:00", to = "11:00", weekdays = ["saturday", "sunday"] }
```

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

## Touch

With a touchscreen, or a mouse:

- Swipe left or right to turn the page. It then stays for at least one `every`.
- Tap `images` or `news` for the next picture or headline.
- Tap a light in `home-assistant` to switch it, if it has `tap = true`.
- Tap `now-playing` to pause the music and go on.
- Tap the `assistant` to ask it something, if it has a microphone.
- Tap a message from `mantel say` to take it away.
- Tap a dark screen to turn it on for a minute.

`touch = false` under `[screen]` turns all of this off.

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
mantel ask "How far away is the moon?"  # the assistant answers on the screen
mantel listen             # the assistant listens to its microphone
```

A page picked this way stays for at least one `every`, even outside its hours. A change waits up to three seconds if the
flip clock is turning.

`mantel screen on` and `off` count until the night next starts or ends, or for good without a `[night]`. A new start of
mantel forgets them. `off` needs `wlopm`, as above.

`mantel say` shows up to 200 characters. A new message replaces the one before it. If the monitor is off, it goes on for as
long as the message shows.

## Modules

Each needs `x`, `y` and `size`, which these examples leave out.

- [All settings](docs/settings.md) says what each one does and its default, with an example for every module.
- [sample.toml](docs/sample.toml) is one config with every module and every setting, to copy from.

**Clocks and the date.** `flip-clock` has split flaps that turn as the time changes, and `analog-clock` has hands.

```toml
[clock]
hours = 12                # or 24
ampm = true               # shows AM or PM
seconds = true

[date]
format = "%A, %B %-d"

[date.tokyo]
format = "Tokyo  %-I:%M %p"
timezone = "Asia/Tokyo"
```

**Weather.** The weather now, the next days and hours, and warnings.

```toml
[weather]
latitude = 38.8895
longitude = -77.0353
source = "weather.gov"    # or "open-meteo", for places outside the United States
hours = 6                 # none unless you set it
```

[Weather data by Open-Meteo.com](https://open-meteo.com/), under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Mantel rounds the numbers and works out each
day's high, low and icon from the hourly forecast. Open-Meteo is free for non-commercial use, up to 10,000
requests a day. Mantel makes about 144. Neither source needs a key.

**Rain radar.** Where it rains and snows around you.

```toml
[radar]
latitude = 38.8895
longitude = -77.0353
# source = "rainviewer"   # outside the United States
# loop = true             # play the last hour
```

The pictures come from the National Weather Service, or from [RainViewer](https://www.rainviewer.com/), which is free for
personal and educational use. Made with [Natural Earth](https://www.naturalearthdata.com/).

**Air quality.** The index of the United States or of the EU.

```toml
[air]
latitude = 38.8895
longitude = -77.0353
```

[Air quality data by Open-Meteo.com](https://open-meteo.com/en/docs/air-quality-api), under the same terms as the
weather. It contains modified Copernicus Atmosphere Monitoring Service information 2026. Neither the European
Commission nor ECMWF is responsible for any use of it. The words are those of
[AirNow](https://www.airnow.gov/aqi/aqi-basics/) and the
[European Environment Agency](https://airindex.eea.europa.eu/AQI/index.html).

**Sun and moon.** When the sun rises and sets, and the phase of the moon. It works without a network.

```toml
[sun]
latitude = 38.8895
longitude = -77.0353
```

**News.** One headline at a time, from RSS and Atom feeds.

```toml
[news]
feeds = ["https://feeds.npr.org/1001/rss.xml"]
```

**Calendars.** A list, a heading for each day, or the whole month. This works with the ICS links that iCloud, Google and
Outlook give you for a calendar. Anyone with such a link can read the calendar, so keep it to yourself.

```toml
[calendar]
layout = "month"
calendars = [
  { link = "webcal://example.com/family.ics", color = "#ff6b6b" },
  { link = "https://example.com/work.ics" },
]
```

**Sports.** Today's games of your teams, with the score. It comes from ESPN, which has no official API, so it can stop working
without notice.

```toml
[sports]
teams = ["nba/ny", "nfl/nyg", "ncaab/151"]
```

**Pictures.** From a folder, or from an R2 or other S3 bucket.

```toml
[images]
layer = -1                # behind everything else
folder = "~/Pictures/vacation"
```

**Countdowns.** "12 days until Summer vacation"

```toml
[countdown]
to = "2027-07-04"
name = "Summer vacation"
```

**To-do lists.** The list is a file on the Pi, so you can change it over SSH, or from a phone with an app that syncs files,
such as Syncthing, Nextcloud or Obsidian. The screen follows within a few seconds.

```toml
[todo]
file = "~/todo.md"        # with lines like "- [ ] Milk"
```

**Stocks.** Prices of stocks and funds in the United States, with a free key of [Finnhub](https://finnhub.io/). It is
[for personal use](https://finnhub.io/terms-of-service) only.

```toml
[stocks]
key = "..."
symbols = ["AAPL", "BRK.B", "SPY"]
```

**Traffic.** How long the drive to work takes now, with a free key of [TomTom](https://developer.tomtom.com/).

```toml
[traffic]
key = "..."
routes = [{ name = "Work", from = [38.8895, -77.0353], to = [39.2904, -76.6122] }]
```

**Home Assistant.** The state of the things you list. A tap can switch the ones with `tap = true`.

```toml
[home-assistant]
link = "http://homeassistant.local:8123"
token = "..."             # a long-lived access token
entities = [{ id = "sensor.living_room_temperature", name = "Living room" }]
```

**Now playing.** The song or film that a player of Home Assistant plays, with its cover. This is also how Spotify works.

```toml
[now-playing]
link = "http://homeassistant.local:8123"
token = "..."
players = ["media_player.living_room"]
```

**An assistant.** What Claude or ChatGPT says to a prompt every morning, and to `mantel ask`. It needs an API key, and you
pay the service for each answer. With a microphone, you can also
[tap it and ask](docs/settings.md#asking-by-voice).

```toml
[assistant]
service = "claude"        # or "chatgpt"
key = "..."
prompt = "Say good morning, and tell us something that happened on this day in history."
```

**Your own text.** One text, or several that take turns, such as quotes or chores.

```toml
[text]
text = "Have a nice day"
```

**QR codes.** For guests to join your Wi-Fi, or for a link.

```toml
[qr]
wifi = "Guests"
password = "long-enough"
```

**The Pi itself.** Its temperature, memory, disk, uptime and address.

```toml
[system]
show = ["temperature", "memory"]
```

**Updates.** `updates` shows a line while there is a newer version of mantel, and nothing at other times.

**Scripts.** What a command prints. [Script recipes](docs/scripts.md) has commands to copy, for Pi-hole, prices, trains and
more.

```toml
[script.uptime]
command = "uptime -p"
every = "1m"
```

`mantel config export` prints your config without what is private, to show it to other people. It leaves out links, keys,
locations, texts and commands, and keeps titles, labels and the names of pages.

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
