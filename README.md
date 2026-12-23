# mantel

A customizable always-on dashboard for the Raspberry Pi, written in Rust with
[Rune](https://github.com/anomalyco/rune).

It is at an early stage: there is a flip clock and a date, and no release to install yet.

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

Save the file and the screen changes. If there is a mistake in it, the screen says what is wrong and
keeps the last layout that worked.
