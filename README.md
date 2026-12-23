# mantel

A customizable always-on dashboard for the Raspberry Pi, written in Rust with
[Rune](https://github.com/anomalyco/rune).

This is an early hardware test, not the dashboard yet. It shows a fullscreen flip clock and an
image, and reports frame rate, CPU, memory and temperature.

```sh
cargo run --release
```

Esc or q quits, s toggles the stats line. `cargo run --release -- --help` lists the options.
One line of stats a minute is appended to `mantel-test.log`.
