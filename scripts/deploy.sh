#!/usr/bin/env bash
# Builds mantel for the Pi, copies it over and restarts it there.
#   MANTEL_PI=<ssh host> scripts/deploy.sh [mantel options]
set -euo pipefail
cd "$(dirname "$0")/.."

host=${MANTEL_PI:?set MANTEL_PI to the SSH host of the Pi}
target=aarch64-unknown-linux-gnu
options=
if (($#)); then options=$(printf ' %q' "$@"); fi

# 2.31 is the oldest glibc the binary will run on.
cargo zigbuild --release --locked --target "$target.2.31"

gzip -c "target/$target/release/mantel" |
    ssh "$host" 'gunzip > ~/mantel-arm64.new && chmod +x ~/mantel-arm64.new && mv ~/mantel-arm64.new ~/mantel-arm64'
ssh "$host" "systemctl --user stop mantel 2>/dev/null
systemd-run --user --collect --unit=mantel -E WAYLAND_DISPLAY=wayland-0 \
    ~/mantel-arm64 --log ~/mantel-test.log$options"
