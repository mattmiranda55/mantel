# mantel

A customizable always-on dashboard for the Raspberry Pi, written in Rust with
[Rune](https://github.com/anomalyco/rune).

It is at an early stage: the modules are a flip clock, the date, weather, news
headlines and pictures from a bucket. There is no release to install yet.

```sh
cargo build --release
target/release/mantel init    # writes ~/.config/mantel.toml
target/release/mantel run     # Esc or q closes it
```

`mantel start` runs it as a systemd user service instead, now and at every login. `mantel help` lists
the other commands.

## Config

List the modules you want, then give each one a section:

```toml
[modules]
enabled = ["flip-clock", "date"]

[flip-clock]
x = "50%"
y = "44%"
size = "36%"

[date]
x = "50%"
y = "69%"
size = "4%"
format = "%A, %B %-d"
```

`font` sets a TTF or OTF file, under `[screen]` for everything or in one module's section. The path
starts from the config's folder, or from `~/`.

### Weather

```toml
[weather]
x = "3%"
y = "4%"
size = "12%"
anchor = "top-left"
latitude = 38.8895
longitude = -77.0353
units = "imperial"        # or "metric"
current = true            # the weather now
days = 3                  # 0 to 6
```

Forecasts come from [weather.gov](https://www.weather.gov), which only covers the United States.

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
```

RSS and Atom feeds work. It goes through the 20 newest headlines and looks for new ones every 10
minutes. `weather` and `news` also take a `color`.

### Pictures from an R2 or S3 bucket

```toml
[images]
x = "50%"
y = "50%"
size = "100%"
layer = -1                # behind everything else
link = "https://<account>.r2.cloudflarestorage.com/<bucket>"
folder = "vacation"
key_id = "..."
secret_key = "..."
every = "30s"
shape = "16:9"
fit = "crop"              # or "whole", to show all of each picture
```

`link` is the S3 API link in the bucket's settings. Use a key that can only read that bucket. For
buckets outside R2, also set `region`. JPEG, PNG and WebP pictures work. New ones appear within an hour.

## Changes and mistakes

Save the file and the screen changes. If there is a mistake in it, the screen says what is wrong and
keeps the last layout that worked.
