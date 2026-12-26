# Next features

A work order for a Claude session in the cloud. It has no access to the owner's Raspberry Pi, so it builds
and tests everything that can be checked without one, and leaves a list of what has to be measured there.

Read `CLAUDE.md` first. It has the design, the module rules, the writing style and what the Pi can draw.
This file adds what to build next, in which order, and how to work without the Pi. Where the two disagree,
this file wins for the features below, and `CLAUDE.md` wins for everything else.

- [How to work](#how-to-work)
- [Decisions](#decisions)
- [Order and progress](#order-and-progress)
- [The features](#the-features)
- [Your own ideas](#your-own-ideas)
- [Not for this session](#not-for-this-session)
- [Pi checks](#pi-checks)

## How to work

### Working through the night

The owner starts this in the evening and looks at it in the morning, with plenty of usage to spend. Nobody is there to
answer questions, so don't ask any.

- Keep going until every box in [Order and progress](#order-and-progress) is ticked. A finished feature is not a place
  to stop and report. Go on to the next one in the same turn.
- When the list is done, go on with [Your own ideas](#your-own-ideas).
- Stuck on a step for about an hour? Leave its box open, write one line under it about what is in the way, make sure
  that what is pushed works, and take the next step that doesn't need it. Come back to it at the end.
- This file is the memory. After the conversation has been summarized, or in a new session, read this file and
  `CLAUDE.md` again, run `git log --oneline -20`, and go on at the first open box.
- After each feature, read its whole diff once as a reviewer would, look for the simplest version of it, and fix what
  turns up before starting the next. Depth is worth more than the number of boxes.
- When a feature changes how mantel works, bring `CLAUDE.md` up to date in the same commit. Keep it short.

### Commits: who, and when

**The owner is the author of every commit. Claude is the co-author.** Do this before the first commit, because
a cloud session can start with another name:

```sh
git config user.name mattmiranda55
git config user.email 92895725+mattmiranda55@users.noreply.github.com
```

Every commit message ends with a blank line and one co-author line. If the session has been given a line with
its model's name, use that one. If not:

```
Co-Authored-By: Claude <noreply@anthropic.com>
```

Check the first commit before pushing it, and again after any rebase:

```sh
git log -1 --format='author:    %an <%ae>%ncommitter: %cn <%ce>%n%n%B'
```

Author and committer both have to be `mattmiranda55 <92895725+mattmiranda55@users.noreply.github.com>`. If
they are not, look for variables that win over the settings (`env | grep ^GIT_`), unset them, and fix the commit
with `git commit --amend --reset-author --no-edit` before pushing. If the environment signs commits, leave its
signing settings alone.

**Commit and push as you go, never all at the end.** A cloud session can stop at any time, and what is not
pushed is lost.

- Each numbered step under a feature is one commit. Split it if it gets big.
- Push right after every commit: `git push`. Don't collect several.
- Every commit has to pass the checks below and leave mantel working. Half a feature is fine if nothing
  shows it yet. A broken build is not.
- Tick the step in [Order and progress](#order-and-progress) in the same commit, so that the next session
  knows where to start.
- The README text for a setting goes in the commit that adds the setting.
- Before you stop for any reason, push what works.
- Never force-push and never rewrite a commit that is already pushed.

Write messages as `git log` shows them: a short line that says what changed for the user, then a few plain
lines on why if that isn't obvious.

### Where to push

Push to `master`, as `CLAUDE.md` says. Nothing on `master` reaches anyone until the owner publishes a release. If
`master` refuses the push, use the branch that the session was given, say so in the final report, and go on.

CI (`.github/workflows/ci.yml`) runs for `master` and for pull requests, and takes about 3 minutes. A newer push
cancels the run before it. Look at the result of the last push of each feature:

```sh
gh api 'repos/mattmiranda55/mantel/actions/runs?per_page=3' --jq '.workflow_runs[] | [.name, .head_sha[0:7], .status, .conclusion] | @tsv'
```

`gh pr` and `gh issue` get a 403 in cloud sessions, because they use GraphQL. `gh api` works.

**Don't make a release.** Leave `version` in `Cargo.toml` alone and don't create tags. Cloud sessions can't push
tags, and the owner measures on the Pi before each release.

### Checks before every commit

```sh
cargo fmt && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked
```

`--locked` fails if a dependency was added without updating `Cargo.lock`. Run `cargo check` once without it
in that case, and commit the lock file.

### Setting up the cloud environment

This part is for the owner, before starting the session.

1. **Network:** the default is "Limited" with "Allow package managers" on. That reaches the package registries and
   GitHub, which is enough to build and test. To let the session look at real data too, add these under "Allowed
   domains", one on each line:

   ```
   api.open-meteo.com
   api.weather.gov
   feeds.npr.org
   calendar.google.com
   site.api.espn.com
   a.espncdn.com
   air-quality-api.open-meteo.com
   ```

2. **Setup script:** none is needed.
3. **Secrets:** none. Every feature here is tested against made-up data. Don't give the session a Home
   Assistant token or calendar links.

### Building and drawing without a screen

Cloud sessions run Ubuntu 24.04 on x86_64, with Rust installed. `rust-toolchain.toml` picks the right version, and
no extra system packages are needed. The same steps were tried in a plain Ubuntu 24.04 container on arm64, with
only `curl`, `git`, `ca-certificates` and `build-essential` added.

The first build compiles all of Rune and can take longer than the 2 minutes a command gets by default. Give it
10 minutes, or run it in the background.

mantel refuses to start on Linux when no desktop is running. When it draws to pictures it doesn't use one, so any
value for `DISPLAY` gets past that:

```sh
cargo build --locked
DISPLAY=:99 TZ=America/New_York target/debug/mantel run --windowed --config FILE --realtime --fps 1 --frames 8 \
  --size 1920x1080 --scale 1 --out /tmp/shots
```

That writes `frame_0000.png` and so on. Keep these in mind:

- `--realtime` lets the clock and the network run. With `--fps 1`, `--frames 8` takes about 8 seconds. Modules that
  fetch need a few of them, so look at the last picture.
- `--out` and the other drawing flags only exist in debug builds. Use a new folder each time.
- The pictures are drawn by the processor. Installing Mesa's Vulkan driver gave exactly the same picture, so don't
  bother with it.
- Write test configs outside the repo, in `/tmp`.
- If a time zone can't be found, install `tzdata`.

Read the pictures after every change to what is on screen. That is how all the modules so far were checked.
Look at 1920x1080 and at 1280x720, with short and very long text, and with nothing to show yet.

A clock change or a time window can't be waited for. Put such logic in plain functions that take the time as an
argument, and test those.

To test anything that fetches, start a small server on `127.0.0.1` inside the test, as `serve` does in the
tests of `src/modules/images/bucket.rs`. Tests never use the internet.

### Performance without the Pi

A cloud machine can't tell how fast the Pi draws, so don't report any frame rate from it. Follow the rules under
"What it took to reach 60 fps" in `CLAUDE.md`. The ones that matter most here:

- Nothing new moves. No fades, no slides, no scrolling text. Things change in one frame.
- Nothing changes from half a second before a minute turns until two seconds after it. Use `next_change`.
- Nothing polls faster than it has to. At rest, mantel uses under 1% CPU on the Pi.
- Each full-screen layer over the clock costs time on every frame of a flip.

When something needs measuring, add it to [Pi checks](#pi-checks) in the same commit, with what to do and what
the result has to be.

### Code notes

- Rune's source, after the first build, is in `~/.cargo/git/checkouts/rune-*/6069225/`. Grep
  `docs/api-index.md` there before guessing at an API. Don't bump Rune.
- `jiff` is at 1.1. The type is `ZonedDateTime` (it was `Zoned` before 1.0) and the conversion is
  `to_zoned_datetime`.
- A new dependency needs a reason in the commit message. Prefer the ones that are there.
- No fallbacks that hide a problem. Bad settings are refused when the config is read, with a message that says
  what to write. Problems while running go through `problem(look.name, ...)` and the log.
- `deny_unknown_fields` on every settings struct. Anything private goes in `KIND.private`.
- Few comments, one line each. Never write in a comment that something is untested. That goes in Pi checks.
- This repo is public. No real names, addresses, tokens, calendar links or locations, in tests and pictures
  too. Use the White House (38.8895, -77.0353) and the Eiffel Tower (48.8584, 2.2945) as places.
- Team logos are trademarked. Never commit one, and that includes screenshots.

### When something is unclear

Use the choice under [Decisions](#decisions). If a question isn't answered there, pick the simplest thing that
fits the "Why it exists" list in `CLAUDE.md`, write it down in the final report, and go on. Don't stop to wait
for an answer, unless the choice would break configs that people already have.

### Final report

What was built, one line for each feature. What was not finished and where it stops. Choices made that this file
doesn't cover. The state of CI. The new entries in Pi checks.

## Decisions

The choices that shape the work. The owner may have changed some of these, so go by what is written here.

| # | Question | Choice |
|---|---|---|
| 1 | Where do commits go? | Straight to `master`, one commit for each step |
| 2 | How do pages and `[modules]` fit together? | `[modules] enabled` is on every page, `[pages.<name>] enabled` only on that one |
| 3 | What turns a page? | Time only: every so often, and pages can have hours of the day |
| 4 | What does the night setting do? | Turns the monitor off, or dims it |
| 5 | Which smart home system? | Home Assistant, over its REST API. It only switches things with `tap = true` |
| 6 | Where does the to-do list come from? | A text file on the Pi. No accounts |
| 7 | Spotify, stocks, traffic? | Yes. Spotify through Home Assistant, the others with a free key of the user's own |
| 8 | Which languages first? | English, German, Spanish, French, Italian, Dutch, Portuguese |
| 9 | Do betas go to everyone? | Until the first stable release, yes. After it, only to those who ask |
| 10 | How do other programs control mantel? | Commands such as `mantel page next`, over a socket that only the same user can open. No web server |
| 11 | Which computers? | The Pi first. Linux on x86_64 as well, for old laptops and mini PCs |

## Order and progress

Do them in this order. Pages come first because the night setting builds on them. Each feature stands on its own
otherwise, so if one gets stuck, the next can still be done. 9 to 15 are less detailed. Work out what is missing from
how the features before them were done.

**1. Small fixes**
- [x] 1.1 `config export` hides what it doesn't recognize
- [x] 1.2 Log lines name the labelled section
- [x] 1.3 Betas only for those who ask, once there is a stable release

**2. Pages**
- [x] 2.1 Hours of the day (`src/hours.rs`)
- [x] 2.2 Read `[pages]` from the config
- [x] 2.3 Show one page at a time
- [x] 2.4 Turn pages by time
- [x] 2.5 Get the next page ready before it shows
- [x] 2.6 README and an example layout

**3. Night**
- [x] 3.1 Read `[night]` from the config
- [x] 3.2 Dim
- [x] 3.3 Turn the monitor off and on

**4. Home Assistant**
- [x] 4.1 Read entities (`home_assistant/api.rs`)
- [x] 4.2 The module
- [x] 4.3 README

**5. Small modules**
- [x] 5.1 `countdown`
- [x] 5.2 `todo`

**6. Pick the parts of a module**
- [x] 6.1 `weather`
- [x] 6.2 `sports` and `calendar`

**7. Languages**
- [x] 7.1 Move every word on screen to one place
- [x] 7.2 Dates in the chosen language
- [x] 7.3 The other languages

**8. For new users**
- [x] 8.1 Script recipes
- [x] 8.2 Screenshots in the README
- [x] 8.3 Licenses of what is built in

**9. More weather**
- [x] 9.1 Chance of rain
- [x] 9.2 The next hours
- [x] 9.3 Weather warnings
- [x] 9.4 `air`: air quality

**10. `sun`**
- [x] 10.1 Sunrise, sunset and the moon, without the network

**11. More calendar**
- [x] 11.1 Events under a heading for each day
- [x] 11.2 A month

**12. Control it from the command line**
- [x] 12.1 The socket, and `mantel page`
- [x] 12.2 `mantel screen on`, `off` and `auto`
- [x] 12.3 `mantel say`

**13. More small modules**
- [x] 13.1 `text`
- [x] 13.2 `qr`
- [x] 13.3 `system`

**14. Linux on x86_64**
- [x] 14.1 Build and publish it
- [x] 14.2 Install and update it

**15. Easier to set up**
- [x] 15.1 Better messages for typing mistakes
- [x] 15.2 `docs/settings.md`
- [x] 15.3 More example layouts

**16. Look at it all together**
- [x] 16.1 Everything on at once
- [x] 16.2 One last review

**17. My own ideas**, chosen under [Your own ideas](#your-own-ideas)
- [x] 17.1 A time zone: `timezone = "Europe/Paris"` for `clock`, `flip-clock`, `date` and `sun`
- [x] 17.2 Wind, humidity and the UV index for `weather`
- [x] 17.3 `hide` for `calendar`, and calendars from a file
- [x] 17.4 `hide` and `summary` for `news`
- [x] 17.5 `when` for every module: hours and days of the week, which also gives texts for the time of day
- [x] 17.6 `analog-clock`, a clock with hands
- [x] 17.7 `updates`, a line that says when there is a new release

## The features

### 1. Small fixes

#### 1.1 `config export` hides what it doesn't recognize

People paste the output of `mantel config export` into public issues. It hides links and each kind's `private`
settings, by name. A misspelled name slips through: `comand = "curl -u me:secret ..."` is printed as it is.

In `export` in `src/config.rs`, build each section that belongs to a module, enabled or not. If building it
fails, hide every string in that section and keep numbers, booleans and `x`, `y`, `size` and the other keys in
`PLACE_KEYS`. A section that isn't enabled can be unfinished, so a failure there must not stop the export.
`take_labelled` already knows which tables are labelled sections. Use it, so that `[script.a]` is judged on
its own.

Numbers can be private too, such as `latitud = 12.3`. Hide numbers under any key that isn't in `PLACE_KEYS` when
the section doesn't build.

Tests: a misspelled `command`, `token`-like string and `latitude`, in a plain and in a labelled section, on and off.
A correct config exports exactly as before.

#### 1.2 Log lines name the labelled section

With `[images.trip]` or `[weather.paris]`, a few log lines still say `[images]` or `[weather]`:
`src/modules/images/mod.rs` ("cannot show"), `src/modules/images/folder.rs` ("skipping"),
`src/modules/weather/open_meteo.rs` and `src/modules/weather/weather_gov.rs` ("there is no picture for"), and
the 404 message in `weather_gov.rs` that says "under [weather]". Hand them `cx.name`. The files that fetch don't
know about Rune and shouldn't, so pass the name as a plain string.

#### 1.3 Betas only for those who ask

`newest` in `install.sh` takes the first release in GitHub's list, betas included. That is right while there are
only betas. Once a stable release exists, most people should stay on stable ones.

- Without `MANTEL_BETA=1`: the newest release that is not a pre-release. If there is none, the newest beta.
- With `MANTEL_BETA=1`: the newest of all.
- Someone on a beta that is newer than the latest stable release must not be taken back by `mantel update`. Say
  that they are on a newer beta and change nothing.
- `MANTEL_VERSION` still wins over both.

GitHub's API gives `"prerelease": true` or `false` for each release in the list. The script can't count on `jq`,
so it reads the JSON with `sed` or `awk`. Each release's `tag_name` comes before its `prerelease`. Ask for
`per_page=30`. `sort -V` puts `0.2.0-beta.1` after `0.2.0`, so compare the parts before the dash first.

Test it with stand-ins for `curl`, `uname`, `sha256sum` and `systemctl` first in `PATH` and with `HOME` set to a
new temporary folder. Never run it against the real `HOME`. Put the test in `scripts/test-install.sh` and run it in
CI, together with `shellcheck install.sh scripts/*.sh`. Install `shellcheck` first where it is missing.

### 2. Pages

Several layouts that take turns: weather and calendar in the morning, photos in the evening.

#### What the user writes

```toml
[modules]
enabled = ["clock"]              # on every page

[pages]
every = "1m"                     # how long each page stays

[pages.home]
enabled = ["weather", "calendar", "news"]

[pages.photos]
enabled = ["images", "clock.small"]
from = "20:00"                   # only between these times
to = "23:30"

[clock.small]
# ...
```

Rules:

- Without `[pages]`, everything works as it does today. No existing config changes its meaning.
- Pages take turns in the order they are in the file. The `toml` crate is built with `preserve_order`, so the
  table keeps it.
- `every` defaults to `"1m"` and can't be under `"5s"`. One page, or one that is in its hours, just stays.
- `from` and `to` go together. One without the other is refused. A window can cross midnight. `from` equal to
  `to` is refused.
- A page outside its hours is left out. If none is left, only the modules in `[modules] enabled` show.
- A module can be on more than one page. It is one module that keeps running, in the same place on each. For
  another place or size, use a label.
- A module that is in `[modules] enabled` and on a page too is refused: "it is already on every page".
- `[modules] enabled` can be left out or empty if there are pages.
- A page name has letters, digits, `-` and `_`, like a label. `every` can't be one.
- `[screen]` is shared by all pages.

#### 2.1 Hours of the day

New file `src/hours.rs`, which the night setting uses as well:

```rust
pub struct Hours { from: Time, to: Time }

impl Hours {
    pub fn new(from: &str, to: &str) -> Result<Self, String>;
    /// Whether a time falls in them. `from` is in, `to` is not.
    pub fn contains(&self, now: &ZonedDateTime) -> bool;
    /// When they next start or end.
    pub fn next_change(&self, now: &ZonedDateTime) -> Timestamp;
}
```

Times are `"HH:MM"` on a 24-hour clock. `next_change` works with the date and the time zone, not by adding hours,
because a day can have 23 or 25 of them. Test windows inside a day and across midnight, both edges, and both clock
changes: a `from` that is skipped in spring, and one that comes twice in fall. Use `America/New_York`.

#### 2.2 Read `[pages]` from the config

In `src/config.rs`:

- `parse` takes `[pages]` out of the file like `[screen]`, before it looks for unknown modules.
- `take_labelled` looks at the list of enabled names. Give it the names from `[modules]` and from all the pages. If
  not, a section such as `[clock.small]` that forgot its `x` and `y` is taken for a setting of `[clock]`, and the
  error is about the wrong thing.
- `Config` gets `pages: Vec<Page>`, with a name, the names of its modules and its `Option<Hours>`. `modules` stays
  the list of all modules that are used, each one once.
- Errors name the page: `[pages.photos] ...`.
- `export` already keeps sections it doesn't know. Check that it keeps `[pages]`.
- `mantel check` covers every page, because `check` builds all of `modules`.

#### 2.3 Show one page at a time

In `src/dashboard.rs`, `State` gets the pages and the name of the one on screen.

- `view` draws the modules of `[modules] enabled` and of the current page, by layer as now.
- `poll` only polls the modules that are on screen. The others keep fetching, because `Fetch` runs on its own
  thread, and `listen` catches up on everything that arrived in the meantime. A hidden module must not wake the
  app or keep it animating. A flip clock on a hidden page would otherwise draw 60 frames a second for nothing.
- **Poll every module once when it is built, on screen or not.** `Fetch::start` runs in a module's first `poll`, so
  without this the second page would only start loading when it is shown. Call `hide` right after it for the ones that
  are not on screen.
- `Module` gets a method for leaving the screen, with an empty body in the trait:

  ```rust
  /// Called when the module goes off the screen, because its page turned.
  fn hide(&mut self) {}
  ```

  `flip-clock` needs it. When it comes back after five minutes, `update_digits` would play a flip from the old time.
  In `hide`, clear `digits` and `flip_starts`, so that it starts with the right time and no flip. Look at each other
  module's `poll` for the same kind of thing. `images` changes its picture as soon as it is polled if `changes_at` has
  passed, which is fine.
- After a page turns, poll again `SETTLE_MS` later, as after a new layout. Modules such as `images` only learn their
  size when they are drawn.
- A live reload stays on the same page if it still exists. If not, it goes to the first one that is in its hours.
- The error box and the stats line are on top of every page.

#### 2.4 Turn pages by time

Use `next_change(now_ms, every_ms)` for the turn, so that it comes two seconds past a round time and never hits a
flip. Go to the next page in its hours, in order. The start or end of a page's hours turns the page as well, two
seconds past it (`OFFSET_MS`). Add the time of the next turn to the wake-ups in `poll`. With nothing to turn to,
add no wake-up.

Keep the choice in a function without any drawing, and test that:

```rust
fn next_page(pages: &[Page], current: Option<&str>, now: &ZonedDateTime) -> Option<usize>
```

#### 2.5 Get the next page ready before it shows

A page with pictures would be empty for a moment after it turns, while the first picture loads. Large photos
take a while to decode on the Pi.

Only `images` needs this. The others have their data from the start. `images` learns its size when `view` is called
(`wanted`), and its next `poll` starts loading.

Add `fn loads_ahead(&self) -> bool { false }` to `Module`, and return `true` in `images`. From five seconds before the
turn, call `view` on those modules of the next page, drop the element it returns, and poll them. Nothing goes into the
tree, so nothing is drawn.

**Never poll a flip clock whose element is not on screen, apart from the one time when it is built.** Its `Faces::poll`
asks Rune to capture the digits from the screen. Rune answers with an error if they are not there or are inside
`El::hidden`, and `cards.rs` then ends the program (`crate::fail`). For the same reason, a page can't turn in the frame
between asking for a capture and getting it. The five-second minimum for `every` takes care of that, but a live reload
or the end of a page's hours can still come at that moment. Make a capture that failed because its element is gone try
again at the next `view`, and keep `crate::fail` for the rest.

A flip clock that is on screen for the first time has no pictures of its digits yet. Look at the first frames of a page
that has one, and say in the final report what they show.

To check it, draw two pages that change every 5 seconds at `--fps 10`, with a large picture on the second. The first
frame of the second page has to show the picture.

#### 2.6 README and an example layout

A "Pages" section after "Config" in the README. Add a layout `pages` in `src/layouts/`: the `family` layout during the
day, and full-screen pictures with a small clock in the evening. `CLAUDE.md` says what else a new layout needs. Take
"Multiple pages are not built yet" out of `CLAUDE.md` and describe the rules there in a few lines.

### 3. Night

An always-on monitor lights up a room at night.

```toml
[night]
from = "23:00"
to = "07:00"
screen = "off"                   # or "dim"
brightness = 30                  # percent, for "dim"
```

#### 3.1 Read `[night]` from the config

It is a section of its own, taken out in `parse` like `[screen]`. `from` and `to` are required and use `Hours`.
`screen` is `"off"` unless it is set. `brightness` goes from 5 to 95, defaults to 30, and is refused with `"off"`.
Export keeps the section.

#### 3.2 Dim

One black element over the whole page, with an opacity of `1 - brightness / 100`, above the modules and below the error
box. It is a plain fill. Don't use `opacity` on the page, which would need an offscreen layer. The change happens in
one frame, two seconds past the time.

The extra layer is drawn on every frame of a flip, so it goes in Pi checks.

#### 3.3 Turn the monitor off and on

What is on the owner's Pi: Raspberry Pi OS based on Debian 13, the `labwc` compositor, and `wlopm`, `wlr-randr` and
`swayidle` already installed. `ddcutil` is not there. `/bin/sh` is `dash`.

Use `wlopm --off '*'` and `wlopm --on '*'`. It switches the monitor's power and keeps the output, so the window
should stay where it is. Don't use `wlr-randr --off`, which removes the output that the window is on.

- Put it in `src/power.rs`. Run the command on a thread of its own, never in `poll`. The command's name is a
  parameter, so that tests can use a small script that writes down its arguments.
- While the monitor is off, treat every module as hidden: call `hide`, don't poll them, and only wake for the end of
  the night. That is the same code as for pages. Fetching goes on, so the morning starts with fresh data.
- Turn the monitor on first and draw right after it.
- Do the right thing at every start: off if it is night, on if it is not. Otherwise a restart at the wrong moment
  leaves the monitor dark in the day.
- If mantel stops or crashes at night, the monitor has to come back on. Add this to the unit in `src/service.rs`:
  `ExecStopPost=-wlopm --on *`. systemd doesn't expand the `*`, `wlopm` takes it to mean every output, and the dash
  keeps a missing `wlopm` from counting as a failure. It also runs each time mantel stops before the desktop is up,
  every two seconds, so check that this doesn't fill the log. If it does, only write the line when the config has
  `[night]`. `mantel start` writes the unit again each time, and `mantel update` runs it, so existing installs get
  the line.
- A live reload that changes or removes `[night]` takes effect at once.
- If `wlopm` is missing or fails, log it once, show it on screen like other problems, and leave the monitor on.
  `mantel check` says so too: "[night] needs wlopm to turn the screen off: sudo apt install wlopm".
- On macOS, where people only try mantel out, `"off"` draws a black page.

### 4. Home Assistant

Many people with a Pi on the wall run Home Assistant. The module shows the state of chosen things and changes
nothing.

```toml
[home-assistant]
x = "3%"
y = "50%"
size = "2.4%"                    # the height of the letters
anchor = "left"
width = "30%"
link = "http://homeassistant.local:8123"
token = "..."                    # a long-lived access token, from your profile page
every = "30s"
entities = [
  { id = "sensor.living_room_temperature", name = "Living room" },
  { id = "binary_sensor.front_door", name = "Front door" },
  { id = "light.kitchen" },
]
```

#### 4.1 Read entities

`src/modules/home_assistant/api.rs`, which knows nothing about Rune.

- `GET <link>/api/states/<entity_id>` with the header `Authorization: Bearer <token>`, for each entity. Don't get
  `/api/states`, which returns everything in the house.
- From the reply: `state`, `attributes.friendly_name`, `attributes.unit_of_measurement` and
  `attributes.device_class`. All the attributes can be missing.
- 401 means a bad token, 404 an unknown entity. Say which entity. Never print the token or the link. `fetch::host`
  gives the part of a link that is safe to log.
- One missing entity must not hide the others. Show "not found" on its line.
- `link` can end in a slash or have a path in front of `/api`. An `id` has to look like `domain.name`.

How to write a state:

| Entity | Shown as |
|---|---|
| a number with a unit | rounded to one decimal, no `.0`, and the unit: `21.4 °C`, `48%` |
| `binary_sensor` of `door`, `window`, `garage_door`, `opening` | Open or Closed |
| `binary_sensor` of `motion`, `occupancy`, `presence` | Detected or Clear |
| `binary_sensor` of `lock` | Unlocked or Locked (`on` is unlocked) |
| `binary_sensor` of `moisture`, `smoke`, `gas`, `problem` | Detected or OK |
| any other `binary_sensor`, `light`, `switch`, `fan` | On or Off |
| `lock`, `cover`, `person`, `climate` and the rest | the state with a capital: Locked, Open, Home |
| `person` with `not_home` | Away |
| `unavailable`, `unknown` | a dash, faded |

Tests run against a small local server and cover each line of the table, both errors, and that neither the token nor
the link shows up in any message.

#### 4.2 The module

`KIND.name` is `"home-assistant"` and the folder is `home_assistant`. `KIND.private` has `token` and `entities`,
because entity names can hold the names of people. Links are hidden anyway.

Draw it like `calendar`: one line for each entity, the name on the left and cut short with "…", the state on the right.
`name` wins over `friendly_name`, and without either it shows the id. Setting `every` can't be under `"5s"`.

A door that was closed an hour ago says nothing. When a fetch has failed for more than five times `every`, draw the
states at an opacity of 0.4 until it works again.

#### 4.3 README

How to make the token in Home Assistant: your profile, Security, Long-lived access tokens. Say that the token can do
everything that user can, so a separate user for mantel is safer, and that with `http://` it crosses the home network
unencrypted.

### 5. Small modules

#### 5.1 `countdown`

```toml
[countdown]
to = "2027-07-04"                # or "2027-07-04 18:00"
name = "Summer vacation"
```

Shows "12 days until Summer vacation", then "1 day", then "Summer vacation is today". With a time of day it counts
hours and minutes on the last day. Afterwards it shows nothing, and logs nothing. `yearly = true` starts over for
the next year, for birthdays. February 29 counts as March 1 in other years.

Days are the difference between dates, not hours divided by 24. It changes at midnight plus `OFFSET_MS`. On the last
day with a time, it changes every minute, two seconds past it. `name` is private, since it can hold a person's name.
Settings: `to`, `name`, `yearly`, `color`.

#### 5.2 `todo`

```toml
[todo]
file = "~/todo.md"
items = 8                        # the most to show
done = false                     # true also shows what is ticked off
```

Reads a file, so it works with Syncthing, Nextcloud, Obsidian or an editor over SSH. Lines count as items if they are:

- Markdown: `- [ ] Milk` and `- [x] Milk`, also with `*`, and indented
- [todo.txt](https://github.com/todotxt/todo.txt): with a `.txt` file, every line that isn't empty. `x ` at the start is
  done. A priority like `(A)` sorts first and isn't shown. Leave out creation and completion dates. Keep `+project`
  and `@context`.

Anything else in a Markdown file is ignored. Look at the file every 5 seconds, on a thread (`Fetch` fits), and compare
its text, not its time. `Fetch` waits a minute after an error, so return a missing file as a value, as `script` does
with its failures. Editors replace files, so a file that is missing for one look is not a problem to show. After two
looks, it is. Paths start with `/` or `~/`, like `folder` in `images`. That code is in `images/folder.rs`, and `font_file` in
`src/config.rs` has its own. Move it to one shared place instead of adding a third. `file` is private.

Draw a small empty circle in front of each item, and a filled one with faded text for what is done. With more items
than fit, the last line says "and 3 more". Without any, "Nothing to do".

### 6. Pick the parts of a module

One of the complaints that started mantel: with MagicMirror you can't take part of a module. New switches, all on by
default so that nothing changes for anyone:

| Module | Setting | Hides |
|---|---|---|
| `weather` | `feels_like` | "Feels like 7°" |
| `weather` | `words` | "Partly cloudy" |
| `weather` | `icons` | the pictures |
| `weather` | `lows` | the night's low |
| `sports` | `league` | "NBA" under the time |
| `sports` | `names` | the names, so that only logos are left. Refused together with `logos = false` |
| `calendar` | `dots` | the colored dots |
| `calendar` | `times` | the time of day, and keeps the day |

`weather` already has `current`, `days` and `today`, `news` has `source` and `age`, and `sports` has `logos`.

Look at every module with each switch off, in both `weather` layouts. No gap may stay where the part was. The
Open-Meteo credit can't be switched off, because its license asks for it.

### 7. Languages

```toml
[screen]
language = "de"
```

`"en"` unless it is set. Only what is drawn on the dashboard changes. Settings, commands, log lines and error messages
stay in English, so that people can search for them.

#### 7.1 Move every word on screen to one place

New file `src/words.rs` with a struct that has a field for each word, and a `const` of it for each language. With a
struct, a missing translation doesn't compile. Hand it to modules through `Look` and `Poll`.

The words that are in the code now:

| Where | Words |
|---|---|
| `day_name` in `src/modules/mod.rs` | Today, Tomorrow, short days, "Jan 5" |
| `when` in `src/modules/calendar/mod.rs` | Today, "Until ..." |
| `view` in `src/modules/calendar/mod.rs` | No events |
| `ago` in `src/modules/news/mod.rs` | now, "1 minute ago", "5 minutes ago", hours, days |
| `name` and `current` in `src/modules/weather/mod.rs` | Today, short days, "Feels like" |
| `sky` in `src/modules/weather/open_meteo.rs` | 29 descriptions, and "Weather code 12" for others |
| `clock_format` | AM and PM |
| the new modules | whatever features 4 and 5 added |

Sentences are templates with the number or the day in them ("vor {} Minuten"), because word order differs. Keep one
and many apart. All the first languages only need those two forms.

weather.gov and ESPN send their own English words, such as "Slight Chance Rain Showers" and "Final/OT". Leave those as
they are, and say in the README to use `source = "open-meteo"` with other languages.

This step changes nothing on screen. The existing tests have to pass as they are.

#### 7.2 Dates in the chosen language

`jiff`'s `strftime` only writes English names. Before calling it, replace `%A`, `%a`, `%B`, `%b`, `%h`, `%p` and `%P` in the
format with the word for that date, and double any `%` in the word. Watch for `%%A`, which is a plain "%A", and for flags
such as `%^a` for capitals.

Each language also has its own default formats: `%A, %B %-d` in English is `%A, %-d. %B` in German and
`%A, %-d de %B` in Spanish. A `format` that the user wrote is used as it is, with translated names. `hours` keeps its
default of 12 in every language.

#### 7.3 The other languages

One commit for each: `de`, `es`, `fr`, `it`, `nl`, `pt`. Get the forms right that languages write differently. French,
Spanish, Italian, Dutch and Portuguese write days and months in lowercase. Short forms can end in a dot in French and
German. Use what the CLDR data has for each language, and what weather services there call the weather.

Mantel's built-in font is Inter, which has all the letters these languages use. Draw one picture of the `family` layout in
each language, with Open-Meteo, and look for text that no longer fits. German is the longest. List the languages in the
final report as "not checked by a native speaker".

### 8. For new users

#### 8.1 Script recipes

`docs/scripts.md`: short examples for the `script` module that people can copy, each with the command and what it shows.
Pi-hole's blocked queries, the Pi's temperature (`vcgencmd measure_temp`), free disk space, whether a website is up, the
price of a coin or a stock, the next train or bus, the public IP address. Only use commands that Raspberry Pi OS has, or
say what to install. For each web service, link its documentation and say if it needs a key. Test every command that
runs without a Pi or a key, and mark the others as such in the final report. Link the page from the README.

#### 8.2 Screenshots in the README

One picture of each example layout, 1280x720, as compressed PNG or WebP under 200 KB each, in `docs/images/`. The README
shows `family` near the top and links the rest.

Use made-up data. Point the config at files served from `127.0.0.1` with an invented calendar and invented headlines,
since real headlines belong to somebody. Set `logos = false` for the pictures, because the logos are trademarked. For
`photos`, draw simple landscapes in code. Keep the script that makes them all in `scripts/screenshots.sh`, so that they
can be made again.

#### 8.3 Licenses of what is built in

The program is built from many crates (`Cargo.lock` lists about 230) and has the Inter font in it. Most of their licenses ask that their text comes along.
Generate `THIRD-PARTY.md` with `cargo about` in `release.yml`, add it to the `.tar.gz` next to the program, and have
the job fail for a license that isn't on a list of accepted ones. `install.sh` only takes `mantel` out of the archive, so
check that it still works with a second file in it. Rune's own `THIRD_PARTY_NOTICES.md` and the font's license belong in
the file too. This can't be fully tried without a tag, so run the same commands locally and say so.

### 9. More weather

`forecast.rs` holds what both sources have in common. Every new value goes in there first, then in `weather_gov.rs` and
`open_meteo.rs`, and only then on screen. What a source doesn't have is `None`, and nothing is drawn for it.

#### 9.1 Chance of rain

`rain = true` shows it for each day, such as "40%", next to the low. It is off unless it is set, so that no layout changes.
weather.gov has `probabilityOfPrecipitation.value` in each period, which can be `null`. Open-Meteo has
`precipitation_probability` for each hour, so take the highest one of the day. Don't show anything under 10%.

#### 9.2 The next hours

`hours = 6` shows the coming hours in a row: the time, the picture, the temperature, and the chance of rain with
`rain = true`. 0 unless it is set, and 12 at most. Both sources already fetch hours. In the `stacked` layout they go between
now and the days. In `row` they get a line of their own below. The first one is the next full hour. The hours have to
follow the place's time zone, and there is a test for that kind of thing already.

#### 9.3 Weather warnings

`warnings = true` shows what the weather service warns about, such as "Winter Storm Warning until Fri 6 PM", above the
weather. It only works in the United States, so it is refused with `source = "open-meteo"`.

`https://api.weather.gov/alerts/active?point=<latitude>,<longitude>` returns GeoJSON. Use `event`, `severity`, `onset`,
`ends` and `expires` from each feature's `properties`. `ends` can be `null`, and then `expires` counts. Leave out what is
over, and what has a `status` other than `Actual`. Show the most severe first and at most two, then "and 1 more". The color
goes by `severity`: red for `Extreme` and `Severe`, amber for the rest. Look every 5 minutes. When a fetch fails, keep the
last warnings until they end.

#### 9.4 `air`

A module for the air quality now: the number, and a word with a color, such as "53 Moderate".

```toml
[air]
latitude = 38.8895
longitude = -77.0353
scale = "us"                     # or "eu"
```

`https://air-quality-api.open-meteo.com/v1/air-quality` with `current=us_aqi,european_aqi` and `timeformat=unixtime`. No
key. Use the official names and limits of both scales, and link where they are from in the commit message. It needs the
same Open-Meteo credit as `weather`. Its data comes from CAMS, which asks to be named too, so read their terms first. The
location is private.

### 10. `sun`

```toml
[sun]
latitude = 38.8895
longitude = -77.0353
hours = 12
moon = true
```

"Sunrise 7:24 AM", "Sunset 4:51 PM" and the phase of the moon with a small drawing. Calculated here, so it works without a
network. Use the NOAA solar equations, which are right to about a minute. The location is private.

- In the far north and south there are days without a sunrise or a sunset. Say "Sun up all day" or "Sun down all day".
- It changes at midnight plus `OFFSET_MS`.
- Test against published times for places in both hemispheres, near a clock change, and above the Arctic Circle in June and
  December. Allow two minutes. Test the moon against the dates of known full and new moons, and allow a day.
- The lit side of the moon is the other way around in the southern hemisphere.

When it is done, let `[night]` take `from = "sunset"` and `to = "sunrise"` with a `latitude` and `longitude` in its own section.
`export` has to hide those too, and `[night]` has no `KIND`, so give `export` a way to know.

### 11. More calendar

#### 11.1 Events under a heading for each day

`layout = "days"` groups events under "Today", "Tomorrow" and "Fri", with only the time next to each. `"list"` is what there is
now, and stays the default. An event over several days is shown once, under the first day that isn't over.

#### 11.2 A month

`layout = "month"` draws the whole month: the days of the week, the numbers, today marked, and up to three dots under a day
in the colors of its calendars. The days of the month before and after are faded. `week_starts = "sunday"` or `"monday"`,
`"sunday"` unless it is set. Months can take 4, 5 or 6 rows, and the height should be the same for all of them.

It needs the events since the start of the month. `Source::new` in `calendar/ics.rs` gets the number of days ahead, so
check what it leaves out before now. The month turns at midnight plus `OFFSET_MS`.

### 12. Control it from the command line

A button, a motion sensor or Home Assistant can then turn a page over SSH.

#### 12.1 The socket, and `mantel page`

```
mantel page next                 # or previous, or the name of a page
mantel page                      # prints the pages, with a mark at the one on screen
```

- A running mantel listens on `$XDG_RUNTIME_DIR/mantel.sock`, on a thread that wakes the app with its `Waker`, as `watch`
  does. Only the user can open that folder. Set the socket itself to mode 0600 as well.
- One line of text in, one line back: `ok`, or what went wrong. Say when mantel isn't running.
- An old socket from a crash is replaced. If another mantel answers on it, the new one runs without a socket and logs that.
- Limit the length of a line and the time to wait for one, so that a stuck client can't hold anything up.
- A page that was picked by hand stays for one full `every`. A page can be picked outside its hours.
- Never on the network, not even on `127.0.0.1`.
- Don't create it when drawing to pictures.
- `needs_desktop` is for `run` only. These commands have to work over SSH.

#### 12.2 `mantel screen on`, `off` and `auto`

Turns the monitor on or off with the code of 3.3. By hand wins over `[night]` until `auto`, or until the night next starts or
ends. Works without a `[night]` section.

#### 12.3 `mantel say`

`mantel say "Dinner is ready"` shows the text in a card in the middle of the screen for 30 seconds, or `--for 5m`. A second one
replaces the first. `mantel say --clear` removes it. At most 200 characters, drawn as plain text. It turns the monitor on for
as long as it shows. It appears in one frame, and never while the clock flips.

### 13. More small modules

#### 13.1 `text`

`text = "Good morning"`, with several lines if it has line breaks. `texts = [...]` with `every = "1h"` takes turns, for quotes or
chores. Settings: `text`, `texts`, `every`, `color`, `weight`, `shadow`. `text` and `texts` are private.

#### 13.2 `qr`

A QR code, mostly to let guests join the WiFi:

```toml
[qr]
wifi = "Guests"
password = "..."

[qr.menu]
text = "https://example.com"
```

`wifi` with `password`, or `text`. WiFi codes look like `WIFI:T:WPA;S:<name>;P:<password>;;`, where `\`, `;`, `,`, `:` and `"` get a
backslash in front. Without a password it is `T:nopass`. Everything is private. Never log any of it.

Use a small crate that only makes the code and has no dependencies, such as `qrcodegen`. Draw dark squares on a white field
with the four empty squares around it that scanners need, even on a dark page. Draw it once into a picture and show that
through `ImageCache`, because a thousand small elements are slow. A module is a whole number of pixels, or the edges blur. Test
by reading the code back with a decoder, as a dev-dependency.

#### 13.3 `system`

The Pi's own state: temperature, memory, free disk space, how long it has been on, its IP address. `show = ["temperature", "disk"]`
picks which, in that order. `Sampler` in `src/stats.rs` reads some of it. Look once a minute, on a thread. The temperature in °C or
°F, by `units`. Where a value doesn't exist, as on a virtual machine, show a dash. Leave the IP address out unless it is asked
for.

### 14. Linux on x86_64

People have old laptops and mini PCs. This session runs on such a machine, so it can try everything except a real screen.

#### 14.1 Build and publish it

`release.yml` builds for the Pi only. Build both, for glibc 2.31, and publish `mantel-x86_64-linux.tar.gz` with its checksum next
to the file for the Pi. Keep the Pi's file name, because `mantel update` in older versions asks for it. Run each program on a
machine of its kind before publishing. Publish only if both worked, and as one release. Add x86_64 to `ci.yml`.

#### 14.2 Install and update it

`install.sh` picks the file by `uname -m`. A release from before this has no x86_64 file, and the message has to say that.
"64-bit Raspberry Pi OS" and "four minutes" are only right on a Pi. `[ "$(uname -m)" = aarch64 ]` is also true for other ARM
machines, which is fine. Test it like 1.3. Say in the README that it needs a desktop with Wayland or X11, and that only the Pi
has been measured.

### 15. Easier to set up

#### 15.1 Better messages for typing mistakes

- "there is no module called "wether"" adds "Did you mean "weather"?". The same for settings, layouts, page names and commands.
  Only when one name is clearly the closest. Write the distance function by hand, it is about 15 lines.
- `mantel check` shows the line number for every mistake, also for a wrong value in a module's section. The `toml` crate knows
  positions while it reads text, but `Table` loses them. If keeping them takes a rewrite of `config.rs`, find the line by
  looking for the section and the key in the text.
- `mantel check` lists all mistakes in one go, one on each line, and ends with an error if there are any.
- `mantel check` warns about modules that are off the screen, such as `x = "150%"`. A warning is not an error.

#### 15.2 `docs/settings.md`

Every setting of every module on one page: what it does, its default, an example. The README is getting long, so move the
details there and keep the overview and one example for each module. Add a test that reads the file and fails when a
setting is missing from it or no longer exists. Get the names from the `Settings` structs, for example through serde's error for
an unknown field, which lists them all.

#### 15.3 More example layouts

- `kitchen`: the calendar by days, the to-do list, the weather with its hours, and a clock
- `hallway`: a tall layout for a monitor turned on its side (1080x1920), with the clock, the weather and the calendar
- `night`: a dim clock and nothing else, for a bedroom

`CLAUDE.md` says what a new layout needs. A `todo` file that doesn't exist yet shows a problem, so see to it that a new user
who runs `mantel init kitchen` gets something that makes sense.

### 16. Look at it all together

#### 16.1 Everything on at once

Write one config, outside the repo, with every module, several pages, a night, labels and a language, all fed from a small
local server with made-up data. Run it for 20 minutes with pages that change every 5 seconds, and look at the memory every minute
(`stats = true` logs it). It has to level off. Do the same while the server is down, sends errors, and sends broken data. Save the
config 50 times while it runs, half of them with mistakes in it. No crash, no thread left behind, and the last good layout
stays on screen.

#### 16.2 One last review

Read everything that changed since `v0.1.0-beta.2` (`git fetch --tags && git diff v0.1.0-beta.2`) as someone who has never seen it.
Look for bugs, copied code, settings that could be simpler, comments that say too much, and English that breaks the style
rules. Check that every link, token and location stays out of the log, the screen and `config export`. Fix what turns up, in
small commits.

## Your own ideas

When every box is ticked, add features of your own. The owner said to.

First write down five or more ideas here, each with one line on who would want it. Pick the best one, add it under
[Order and progress](#order-and-progress) with its steps, commit that, and build it like the others. Then the next.

A good one:

- answers a complaint in "Why it exists" in `CLAUDE.md`, or is something that many MagicMirror users have
- needs no account, no paid key and no new service. A key that a user already has for something in their home is fine
- works after a restart without anybody touching it, and shows something sensible without a network
- can be checked here, apart from its speed on the Pi
- doesn't move, doesn't need a touchscreen, and costs nothing at rest
- doesn't change what an existing config shows

Read a service's terms before using it, and write in the README what it asks for. If nobody has written down that a service can
be used this way, don't use it. Improving what is there counts as an idea too: fewer lines, clearer messages, tests for what
isn't covered. If nothing good is left, stop there and write the final report. Don't build filler.

What MagicMirror's own modules can do and mantel can't, and what its users add most, best first:

- **A time zone for any module.** For families and teams in two places, who want a second clock. MagicMirror's clock has it.
- **Wind, humidity and the UV index** beside the weather now. For cyclists, gardeners and sailors. MagicMirror's weather has them.
- **Events that stay out of the calendar, and calendars from a file.** For people whose shared or work calendar is full of
  things that nobody needs on a wall. MagicMirror calls it `excludedEvents`.
- **Texts for the time of day.** For people who miss MagicMirror's `compliments`: "Good morning" only shows in the morning.
- **Headlines that stay out, and the text under a headline.** For parents, and for people who avoid a topic. MagicMirror calls
  it `prohibitedWords` and `showDescription`.
- **A clock with hands.** For children who learn the time, and people who like it better. MagicMirror's clock has it.
- **A line that says when there is a new release of mantel.** For everyone who never looks at GitHub. MagicMirror has
  `updatenotification`.

## Not for this session

- **Memory over days.** It means measuring on the Pi.
- **Photos over 8192 px on a side, and HEIC.** Rune can do both (`file_resized_with_limits`, and the `heif` feature), but
  the Pi has under 4 GB of memory and a slow processor. Measure first.
- **Fades between pages.** The whole screen changing every frame runs at 40 fps on the Pi.
- **A website, a `.deb`, an apt repo.** Not planned.
- **Bumping Rune.** Only with a flip measured before and after.

## Pi checks

For the owner, or a session that can reach the Pi. Build and install with `scripts/deploy.sh`. For frame rates, set
`stats = true` under `[screen]`, wait for a minute to turn, and read `mantel logs`. Add to this list as you build.

| Feature | Do this | It has to |
|---|---|---|
| Pages | `flip-clock` on every page, two pages that change every 10 seconds, for ten minutes | flip at 60 fps, with no more than one slow frame at each turn |
| Pages | A page with 12-megapixel photos after one without | show the photo right away |
| Pages | Leave two pages running overnight | end with about the memory it started with |
| Night, dim | A flip while it is dim | run at 60 fps. If not, only keep `"off"` |
| Night, off | Set the night to start in two minutes and end in four | turn the monitor off and on, with the window still filling the screen |
| Night, off | `mantel stop` while the monitor is off | turn the monitor on |
| Night, off | Restart the Pi during the night | end with the monitor off |
| Night, off | Turn on the desktop's screen blanking and leave mantel alone for 15 minutes | keep the monitor on |
| Languages | Any layout in German | fit, with the Pi's fonts |
| Control | `mantel page next` over SSH, just before a minute turns | turn the page without spoiling the flip |
| Control | `mantel screen off`, then `mantel say "Test"` | turn the monitor on, show the text, and turn it off again |
| Control | `mantel say --for 3m "Test"` over a `flip-clock` | flip at 60 fps behind the text |
| `analog-clock` | Put it beside `flip-clock` and watch two flips | move two seconds after the flip, which stays at 60 fps |
| `qr` | Scan the WiFi code from the monitor with a phone | join the network |
| Calendar | The month on a page with `flip-clock` | flip at 60 fps |
| `assistant` with `voice` | Ask across a room with a USB microphone, with music on as well, and with each way to get text | stop listening after the question, and understand it |
| `assistant` with `voice` | whisper.cpp as `voice_command` with a `flip-clock` on the page | flip at 60 fps meanwhile |
| `home-assistant`, `now-playing` | Tap a real light, a scene and a player | switch within a second, and show the new state soon after |
| `radar` with `loop = true` | On a page with a `flip-clock`, for a few hours | flip at 60 fps, and leave the CPU and memory about where they were |
| `stocks`, `traffic` | With real keys for a day | keep within the free requests, and be about right |
| Touch | On a touchscreen: swipe both ways, tap `news`, and tap a screen that `mantel screen off` turned off | turn the page, go to the next headline, and turn the screen on for a minute |
| `assistant` | `mantel ask "How far away is the moon?"` with a real key, for each service, with and without `web = true` | answer within half a minute, with its websites if it searched |
| `flip-clock` with `ampm` | Watch a flip, and 11:59 turn to 12:00 | flip as smoothly as without it, and change AM to PM once the flip has landed |
| First start | `mantel stop`, delete `~/.cache/mesa_shader_cache`, `mantel start`, then read `mantel logs` | show the dashboard within ten seconds, and say that the graphics are ready within two or three minutes |
| First start | After that, a flip with everything on | run at 60 fps, as before |
| First start | Restart the Pi | not prepare the graphics again |
| Update | `mantel update` from beta.2 to the next release | work, with the new file next to the old one |
| Already built | Leave it running for two days | end with about the memory it had after the first hour |
| Already built | Restart the Pi | show the dashboard without help |
| Already built | `flip-clock` with everything on, as 9:59 turns to 10:00 | look smooth. All four digits flip, which ran at 44 fps alone |
| Already built | Watch a team's game from start to final | show the live score, then the final one |
| Already built | `images` with photos straight from a phone | show them the right way up |
| Already built | `mantel uninstall`, then install again | leave the config alone |
