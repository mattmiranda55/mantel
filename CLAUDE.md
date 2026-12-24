# mantel

An always-on dashboard for a Raspberry Pi and a monitor, meant to replace MagicMirror for people who
want a smart display rather than a mirror. Rust, with [Rune](https://github.com/anomalyco/rune) for
the UI. Built for the owner first, with a public release planned.

**Status:** the core works: modules, TOML config, live reload, CLI and systemd service. The modules so
far are `clock`, `flip-clock`, `analog-clock`, `date`, `weather`, `news`, `calendar`, `sports`, `images`,
`countdown`, `todo`, `stocks`, `traffic`, `home-assistant`, `now-playing`, `radar`, `air`, `sun`, `text`, `qr`, `system`, `updates`, `assistant` and `script`.

## Why it exists

These are the owner's complaints about MagicMirror. Check designs against them.

- It needs pm2 and has no CLI.
- Its JSON-style config is annoying to edit in vim.
- Modules only go in fixed zones, with little control over size or position.
- You can't take just part of a module, and many modules are limited or unmaintained.
- Users have to clone the repo to install it.

## Agreed design

- **One binary with a CLI:** `init`, `start`, `stop`, `status`, `logs`, `check`, `reload`, `update`,
  `uninstall`, `page`, `screen`, `say`, `ask`, `listen`, `config export`. A systemd user service handles login start and crash restarts.
- **One config file:** `~/.config/mantel.toml`, private URLs and keys included. `init` creates it
  readable only by its owner. `config export` prints a copy without links, keys, locations, texts and commands.
- **Live reload:** a bad edit shows the errors and keeps the last working layout. `src/mistakes.rs` words them and
  finds their lines. A module's error names its setting, because that is how the line is found. Never put the value of
  a private setting in one, except the path of a file or folder that can't be read.
- **Free placement:** every module has a position, size, anchor and layer, in px or %. Multiple pages.
- **Everything on screen is a module.** Each has a folder in `src/modules/` and its own section in the
  config. `[modules] enabled` lists the ones that are on, and a section can stay while its module is
  off.
  - A module can be used more than once: `date.paris` in `enabled` goes with `[date.paris]`. A table inside
    a module's section counts as a labelled section if it is enabled or has `x`, `y` or `size`. If not, it
    is a setting.
  - Let the user pick which parts of a module to show.
- **Languages:** every word that mantel draws is in `src/words/`, one file for each language, and modules get
  them in `Look` and `Poll`. Settings, commands, logs and errors stay in English.
- **Pages:** `[pages.<name>] enabled` lists what is only on that page, and `[modules] enabled` what is on
  every page. `src/pages.rs` turns them by time, always two seconds past a round one.
  - A module off the screen is not polled, so it can't wake the app. Its `Fetch` goes on. Every module is
    polled once when it is built, because that starts the `Fetch`. `hide` is called when it goes.
  - Never poll a flip clock that is off the screen, because it captures its digits from there.
  - `images` returns true for `loads_ahead`, so it is drawn to nowhere and polled from five seconds before
    its page comes.
- **Times:** `when = { from, to, weekdays }` in a module's section takes it off the screen at other times, as if it was on
  another page. `Times` in `src/hours.rs` is that, and pages have the same settings.
- **Orders:** `src/control.rs` takes those of `mantel page` and others on `$XDG_RUNTIME_DIR/mantel.sock`, never on the
  network. `obey` in `src/dashboard.rs` carries them out, but not while the clock flips.
- **Touch:** `view` puts a press handler on every module and a swipe recognizer on the page. They only leave a
  `Touch` for the next poll, where `feel` in `src/dashboard.rs` acts on it. It waits only if a flip clock on the screen is flipping.
  A module hears of a tap in `tap`, with the number of the part that it marked with `Look::part`. Tests touch with Rune's `Runtime`.
- **Night:** `src/night.rs` says how bright the screen is, `src/sun.rs` knows when the sun sets, and `src/power.rs` turns the monitor off with
  `wlopm`, which keeps the output and the window. Never use `wlr-randr --off`, which removes the output.
  `Watch` also keeps what `mantel screen` asked for. Modules are off the screen then, as on another page. The unit's `ExecStopPost` turns the monitor on.
- **Install:** `curl -fsSL <link>/install.sh | bash`. It runs on a 64-bit Pi and on x86_64. It downloads the latest GitHub release,
  verifies its checksum, installs to `~/.local/bin` without sudo, and never overwrites a config.
  There is no site yet, so the README links to the script on GitHub.
  `mantel update` runs the copy of that script that is built into the program, and refuses to run from
  anywhere but `~/.local/bin`. No `.deb` and no apt repo.
- Keep fetching data separate from drawing it, so that Rune could be replaced.

```toml
[modules]
enabled = ["clock", "date"]

[clock]
x = "50%"
y = "44%"
size = "36%"
hours = 12
```

`src/starter.toml` is what `init` writes, and explains the settings that every module shares.
`init <layout>` writes one from `src/layouts/` instead. To add one, put the file there, list it in
`src/layouts.rs` and in `HELP` in `src/cli.rs`, and look at it at 1920x1080 and 1280x720. Use only public
examples in it. `scripts/screenshots.sh` makes the pictures of them and of the sample, with made-up data.

### Adding a module

1. Make `src/modules/<name>/mod.rs` with a `Settings` struct (`deny_unknown_fields`), a `build`
   function and a `KIND`. `date` is the shortest example.
2. List its `KIND` in `KINDS` in `src/modules/mod.rs`.
3. Put settings such as keys and locations in `KIND.private`, so that `config export` hides them. Links
   are always hidden.
4. Describe it in `docs/settings.md` and briefly in the README, and show all its settings in `docs/sample.toml`.
   Tests compare both files in `docs` with its `Settings`.

The dashboard takes the settings in `Place` (`src/config.rs`) out of the section, so a module only sees
its own. It also draws the `card` and `title` around a module. `poll` returns when it next has to run. A module keeps running through a reload
unless its own settings change.

A module that uses the network calls `Fetch::start` in its first `poll` (`src/modules/fetch.rs`). It
runs on its own thread, wakes the app when something arrives, retries a failure after a minute and
stops when the module is dropped. Keep the fetching in its own file that knows nothing about Rune, as
`weather/weather_gov.rs`, `news/feeds.rs` and `images/bucket.rs` do. `images` shows a
folder on this machine, or with `link` a bucket, whose pictures it copies to `~/.cache/mantel/images` so
they show offline. Pass `cx.name` to `Fetch::start` and `look.name` to `problem`, never `KIND.name`, so
that messages name the labelled section.

- `ImageCache` goes by path, so `images` evicts each picture after asking for it. Without that, an edited
  file shows its old version.
- `ImageCache::file_resized` turns photos by their EXIF tag. It refuses pictures over 8192 px on a side or
  about 67 megapixels.
- `script/run.rs` wraps each command in a small `sh` that kills its own process group when mantel closes its
  input or dies, because stable Rust can't signal a group. It sends TERM and then KILL, because macOS can
  miss a process that is just starting.
- `script` returns failures as values, so that `Fetch` runs it again after `every` and not after a minute.
- A public R2 link can't list a folder, so `images` needs the S3 API link and a read-only key.
- Don't change anything big as a minute turns, because it would slow the flip. Use
  `next_change` or `OFFSET_MS`, which wait two seconds past it.

**The baseline goal is to recreate the owner's MagicMirror setup.** Three cards along the top hold the
weather (now and 3 days), upcoming events from two iCloud calendars, and games for chosen teams. The
flip clock (HH:MM, 12-hour) and the date are below them, and a card with one headline at a time runs
along the bottom. Its config and CSS are in `~/MagicMirror/config` on the Pi, with private links and the
location in them. Mask those before printing anything from there.

- weather.gov needs no key and only covers the United States. Its forecast starts tomorrow once the
  day is over, and `weather` shows it that way with either source.
- Open-Meteo covers the world. `weather/open_meteo.rs` builds days (6 to 18) and nights from its hours to
  match weather.gov, because its own daily numbers run from midnight to midnight. Ask it for
  `timeformat=unixtime`: its text times ignore a clock change during the forecast. It is free for
  non-commercial use only, and its license asks for the credit under the forecast.
- Feed links can hold a login or a key, so `news` only logs their host.
- ESPN's `site.api.espn.com` is undocumented, so only `sports/espn.rs` knows about it. A team's schedule
  says which games are today and its scoreboard has the live score. College basketball teams need their
  number, not their letters.
- `calcard` expands repeating events. `prepare` in `calendar/ics.rs` works around four faults in it, so
  rerun those tests when bumping it.
- `home_assistant/remote.rs` is what `home-assistant` and `now-playing` share: one thread reads what they show and
  carries out taps. Never let a tap reach a lock or an alarm. Neither the token nor the link may show up in a message.
- `assistant` sends plain requests to Claude and ChatGPT, because Claude's SDK would add an async runtime and 39 packages.
  Every answer costs money, so `Api::ask` only returns an `Err` that `Fetch` tries again after a minute if nobody
  was paid. Never log a key, a prompt or a question.
- `assistant/ear.rs` records with `arecord`, because reading the sound card from Rust needs a C library to build. `judge`
  decides from the loudness alone when a question is over. Only record between a tap and the end of the question, with
  "Listening" on the screen. `hide` ends it. A module that is in use returns true for `is_busy`, so that its page stays.
- TomTom only takes its key in the link, so `traffic` never logs one. Its terms ask for the notice that its Copyright API sends.
  It gives away 20,000 requests a month, so think of that before adding one.
- `stocks` uses Finnhub, because its terms allow personal use. Twelve Data's free plan must not be shown on a screen.
- `radar` draws its map from `world.bin`, which `scripts/world.py` makes from Natural Earth (public domain). `radar/frames.rs`
  is what both sources give: pictures with their time and their place on the flat map of the web. RainViewer is free for
  personal and educational use, and its name has to be on the screen.
- Team logos are trademarked, so they are downloaded to `~/.cache/mantel/logos`. Don't commit them.
- iCloud sends some calendars gzipped without being asked, so `ureq` needs its `gzip` feature.

## Hardware and what it can draw

Pi 4, 64-bit Raspberry Pi OS desktop (Wayland, `wayland-0`), 1920x1080 monitor, no touchscreen.

Measured on it, for one flipping digit at 1080p:

| Case | fps |
|---|---|
| one digit flips, as the clock draws it | 60 |
| all four digits flip at once, as at 10:00 | 44 |
| flaps turned in 3D with `live_rotate_x` | 52 |
| the same, darkened with `live_opacity` | 38 |
| the whole screen changes every frame | 40 |

The owner's full layout flips at 60 fps with 120 MB of memory. At rest it uses under 1% CPU.
`RUNE_PRESENT_MODE=mailbox` changes nothing.

To measure, set `stats = true` under `[screen]` and read `mantel logs`. It logs the worst flip of each
minute with CPU, memory and temperature.

What it took to reach 60 fps:

- **Cost follows the changed area and how many things are stacked in it.** On top of that, every frame
  has a large fixed cost at 1080p, so there is little room left.
- **Load pictures through `ImageCache`.** `Pixels::from_rgba` is drawn by a far slower shader. Crop
  pictures to what they show, and use plain rectangles for the rest.
- **Keep `.transparent(true)`.** Rune clears a transparent window with a much cheaper shader. The page
  still has to paint its own background.
- **Warm up before an animation that starts from rest.** Rune releases its GPU pictures while nothing
  moves, then redraws the whole screen for about six slow frames. New images also cost a frame. The
  clock puts each flip on screen half a second early and holds it still (`WARM_UP_MS` in
  `flip_clock/mod.rs`). Return `Wake::WarmingUp` for this.
- **Don't let anything reach zero height or opacity during an animation.** Rune drops it from the draw
  list, which redraws a much bigger area when it goes and when it comes back.
- **Measure the real clock.** A test that never rests misses the warm-up problem.
- **Wait for `capture_subtree` with the app's `Waker`.** With `tx.wake_after` it may never arrive.
- **Don't animate anything that needs an offscreen layer.** That includes 3D rotation and `scale_xy`,
  and here `live_opacity` too. `live_offset`, `live_w_frac` and `live_h_frac` don't use layers.
- **Don't animate the whole screen.** Full-screen fades and slides between pages will be choppy.
- **The first start on a new Pi used to show nothing for almost four minutes** (228 s measured), while the graphics
  driver compiles Rune's shaders into `~/.cache/mesa_shader_cache`. A new Mesa or Rune does that again. `src/graphics.rs` deals with it:
  - The driver compiled the biggest shader eight times to pick the best. `V3D_DEBUG=opt_compile_time` takes the first, which
    is the same code. With Mesa 25.2.8 and a made-up Pi 4 on a PC, that is 37 s of compiling and not 140 s.
  - If the graphics are not ready after five seconds, mantel starts itself again in a window that isn't transparent, which Rune draws on the
    CPU meanwhile. A minute after the graphics chip took over it starts once more, transparent. `MANTEL_GRAPHICS` says which start it is.
  - To try it without a Pi, build Mesa with `-Dtools=drm-shim -Dvulkan-drivers=broadcom` and preload `libv3d_noop_drm_shim.so`. It
    compiles as the Pi does, but draws nothing.
- Measure any new kind of animation on the Pi. Software rendering on a PC hides these costs.

## Next steps

`docs/next-features.md` has the plan for the next features, step by step, with what is done.

1. Leave it running for a day or two with `stats = true` under `[screen]`. `mantel logs` gets one line a
   minute; watch for memory growth.
2. More modules and layouts that other people would want.
3. Time the first start on the Pi.

## Working on it

```sh
cargo fmt && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked
cargo run -- run --windowed --config src/starter.toml  # try it on this machine
# A debug build can draw to pictures instead:
target/debug/mantel run --windowed --config FILE --realtime --fps 1 --frames 10 --size 1920x1080 --scale 1 --out DIR
# With made-up weather, events, headlines and games, in a debug build only:
scripts/fake-web.py 8099 &
MANTEL_WEB=http://127.0.0.1:8099 target/debug/mantel run ...
MANTEL_PI=<ssh host> scripts/deploy.sh  # build, install on the Pi, restart
MANTEL_PI=<ssh host> MANTEL_VIA=<ssh host> scripts/deploy.sh  # when another machine reaches the Pi
```

**Never build on the Pi.** Compiling Rune used up its memory and it had to be power-cycled.
`deploy.sh` cross-compiles, which needs `zig` and `cargo-zigbuild`. The first build takes several
minutes and later ones well under a minute.

On the Pi:

```sh
~/.local/bin/mantel logs
~/.local/bin/mantel stop
~/.local/bin/mantel start
```

The service starts before the desktop does, so it fails and retries
every two seconds until `WAYLAND_DISPLAY` is set. MagicMirror is still on the same Pi, but turned off.

The SSH host is private and this repo is public. Keep it in `CLAUDE.local.md`, which is gitignored,
along with anything else personal. Never commit addresses, locations, calendar links or keys.

### Rune

- It is pre-release and pinned to one commit in `Cargo.toml`. Bump it only on purpose, then measure
  a flip on the Pi. It doesn't take pull requests, only issues.
- `docs/api-index.md` in its repo lists every API with source locations. Grep it before guessing.
- It has no webview on Linux and needs a running desktop or compositor.
- Without a GPU it skips 3D rotation. To test GPU drawing on a Linux machine that has none, install
  Mesa's software Vulkan driver and set `WGPU_ADAPTER_NAME=llvmpipe`.

### Git

Commit as `mattmiranda55 <92895725+mattmiranda55@users.noreply.github.com>`, never another account
set up on the machine, and add Claude as co-author. Before the first commit in a clone:

```sh
git config user.name mattmiranda55
git config user.email 92895725+mattmiranda55@users.noreply.github.com
```

Push to `master` for now.

### Releases

`.github/workflows/ci.yml` lints and tests every push. To release, set `version` in `Cargo.toml`, run
`cargo check` so that `Cargo.lock` follows, push, then push a tag of the same version. `release.yml`
checks that they match, builds for the Pi and for x86_64, tries each on a machine of its kind, adds the licenses of everything inside (`scripts/licenses.sh`,
which fails for a license that `about.toml` doesn't accept) and publishes it. A version with a dash, like `0.2.0-beta.1`,
becomes a pre-release.

```sh
git tag v0.2.0-beta.1 && git push origin v0.2.0-beta.1
```

The owner likes short, direct explanations.
