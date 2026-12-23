# mantel

An always-on dashboard for a Raspberry Pi and a monitor, meant to replace MagicMirror for people who
want a smart display rather than a mirror. Rust, with [Rune](https://github.com/anomalyco/rune) for
the UI. Built for the owner first, with a public release planned.

**Status:** the hardware test is done and Rune is the confirmed choice. The dashboard itself
(config, sources, widgets, CLI) has not been started.

## Why it exists

These are the owner's complaints about MagicMirror. Check designs against them.

- It needs pm2 and has no CLI.
- Its JSON-style config is annoying to edit in vim.
- Modules only go in fixed zones, with little control over size or position.
- You can't take just part of a module, and many modules are limited or unmaintained.
- Users have to clone the repo to install it.

## Agreed design

- **One binary with a CLI:** `init`, `start`, `stop`, `status`, `logs`, `check`, `reload`, `update`,
  `uninstall`, `config export`. A systemd user service handles login start and crash restarts.
- **One config file:** `~/.config/mantel.toml`, private URLs and keys included. `init` creates it
  readable only by its owner. `config export` prints a copy with URLs, keys and location removed.
- **Live reload:** a bad edit shows the error and keeps the last working layout.
- **Free placement:** every widget has a position, size and layer, in px or %. Multiple pages.
- **Sources and widgets are separate.** A source fetches data, and a widget shows any part of it.
  - Built-in sources: time, weather, RSS, ICS calendars, sports.
  - Script sources: any program that prints JSON, run on an interval.
  - Widgets: text, image/icon, list, shape, flip clock. Presets such as a scoreboard are built from
    these.
- **Install:** `curl -fsSL https://<site>/install.sh | bash`. It downloads the latest GitHub release,
  verifies its checksum, installs to `~/.local/bin` without sudo, and never overwrites a config.
  The script lives in this repo and the site serves it. No `.deb` and no apt repo.
- Keep the UI layer separate from config and sources, so that Rune could be replaced.

```toml
[sources.weather]
run = "weather.py"
every = "10m"

[[widgets]]
type = "text"
bind = "{weather.temp}°"
x = "70%"
y = 40
size = 96
```

The owner's setup to reproduce first: flip clock (HH:MM, 12-hour, no seconds) with the date, current
weather and a 3-day forecast (weather.gov, imperial), an RSS headline ticker, scores for chosen
teams, and upcoming events from ICS calendars. Ask the owner for the actual values.

- ESPN's `site.api.espn.com` is undocumented, so isolate it from the rest.
- ICS needs repeating events, time zones and all-day events.
- Download and cache team logos. They are trademarked, so don't commit them.

## Hardware and what it can draw

Pi 4, 64-bit Raspberry Pi OS desktop (Wayland, `wayland-0`), 1920x1080 monitor, no touchscreen.

Measured on it with `--bench`:

| Case | fps | |
|---|---|---|
| `floor` | 60 | one small square moves |
| `squash` | 60 | flaps drawn as images with `live_h_frac`, no layers |
| `turn` | 33 | flaps turned with `live_rotate_x` |
| `turn+shade` | 24 | the same, darkened with `live_opacity` |
| `repaint` | 15 | the whole screen changes every frame |

`RUNE_PRESENT_MODE=mailbox` changes nothing. At rest the app uses under 1% CPU and about 104 MB.

- **Don't animate anything that needs an offscreen layer.** That includes 3D rotation and `scale_xy`,
  and here `live_opacity` too. `live_offset`, `live_w_frac` and `live_h_frac` don't use layers.
- **Don't animate the whole screen.** Full-screen fades and slides between pages will be choppy.
- Measure any new kind of animation on the Pi. Software rendering on a PC hides these costs.

## Next steps

1. Redraw the flip without layers. `flip.rs` still uses the slow `turn+shade` method. Render the digit
   halves to images and squash them with `live_h_frac`, as `squash` in `bench.rs` does with a
   placeholder picture. Shade them without `live_opacity`. Target: 60 fps on the Pi.
2. Leave it running for a day or two. `~/mantel-test.log` on the Pi gets one line a minute; watch for
   memory growth.
3. Core: TOML layout, live reload, CLI, systemd service.
4. Sources: weather, RSS, calendar, then sports.
5. Release: GitHub Actions builds, `install.sh`, docs, example layouts.

## Working on it

```sh
cargo fmt && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked
cargo run -- --windowed             # try it on this machine
MANTEL_PI=<ssh host> scripts/deploy.sh            # build, copy to the Pi, restart
MANTEL_PI=<ssh host> scripts/deploy.sh --seconds  # the same, with options
```

**Never build on the Pi.** Compiling Rune used up its memory and it had to be power-cycled.
`deploy.sh` cross-compiles, which needs `zig` and `cargo-zigbuild`. The first build takes several
minutes and later ones well under a minute.

On the Pi:

```sh
tail -5 ~/mantel-test.log
systemctl --user stop mantel
XDG_RUNTIME_DIR=/run/user/$(id -u) WAYLAND_DISPLAY=wayland-0 ~/mantel-arm64 --bench
```

Stop the service before a bench. MagicMirror runs under pm2 on the same Pi and has to be stopped too.

The SSH host is private and this repo is public. Keep it in `CLAUDE.local.md`, which is gitignored,
along with anything else personal. Never commit addresses, locations, calendar links or keys.

### Rune

- It is pre-release and pinned to one commit in `Cargo.toml`. Bump it only on purpose, then rerun
  `--bench` on the Pi. It doesn't take pull requests, only issues.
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

Push to `main` for now. There are no tagged releases yet.

The owner likes short, direct explanations.
