#!/usr/bin/env bash
# Builds mantel for the Pi, installs it in ~/.local/bin there and restarts it.
#   MANTEL_PI=<ssh host> scripts/deploy.sh
# Set MANTEL_VIA=<ssh host> as well if the Pi is reached from another machine, by that machine's
# own name and keys for it.
# shellcheck disable=SC2029  # The commands are put together here.
set -euo pipefail
cd "$(dirname "$0")/.."

host=${MANTEL_PI:?set MANTEL_PI to the SSH host of the Pi}
target=aarch64-unknown-linux-gnu
on_pi() {
    if [[ -n ${MANTEL_VIA:-} ]]; then
        ssh "$MANTEL_VIA" "ssh $(printf '%q %q' "$host" "$1")"
    else
        ssh "$host" "$1"
    fi
}

# 2.31 is the oldest glibc the binary will run on.
cargo zigbuild --release --locked --target "$target.2.31"

gzip -c "target/$target/release/mantel" |
    on_pi 'mkdir -p ~/.local/bin && cd ~/.local/bin && gunzip > mantel.new && chmod +x mantel.new && mv mantel.new mantel'
on_pi '[ -e ~/.config/mantel.toml ] || ~/.local/bin/mantel init; ~/.local/bin/mantel start'
