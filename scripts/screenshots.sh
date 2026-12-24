#!/usr/bin/env bash
# Makes the pictures in docs/images of the example layouts and of docs/sample.toml, with made-up data.
# It needs python3 and faketime, and no screen.
set -euo pipefail
cd "$(dirname "$0")/.."

port=8097
web=
folder=$(mktemp -d)
# faketime runs the server as a child of its own.
trap '[ -z "$web" ] || pkill -P "$web" || true; rm -rf "$folder"' EXIT
export TZ=America/New_York FAKETIME_DONT_FAKE_MONOTONIC=1

cargo build --locked
mkdir -p "$folder/Pictures" docs/images
python3 - "$folder/Pictures/hills.png" <<'PYTHON'
"""Draws hills in the evening."""
import math
import struct
import sys
import zlib

WIDTH, HEIGHT = 1280, 720
SKY = [(38, 48, 92), (236, 140, 104)]
HILLS = [(150, 92, 112), (104, 70, 104), (66, 52, 86), (30, 30, 56)]


def ridge(hill, x):
    waves = sum(math.sin(x / (190 / n) + hill * 2.1 * n) / n for n in (1, 2, 3))
    return HEIGHT * (0.56 + hill * 0.11) + waves * (34 - hill * 4)


ridges = [[ridge(hill, x) for x in range(WIDTH)] for hill in range(len(HILLS))]
lines = bytearray()
for y in range(HEIGHT):
    down = min(1, y / HEIGHT / 0.62)
    sky = bytes(int(a + (b - a) * down) for a, b in zip(*SKY))
    lines += b"\0"
    for x in range(WIDTH):
        color = sky
        if math.hypot(x - WIDTH * 0.68, y - HEIGHT * 0.45) < 46:
            color = b"\xff\xd8\xa0"
        for hill, line in zip(HILLS, ridges):
            if y > line[x]:
                color = bytes(hill)
        lines += color


def chunk(kind, data):
    check = struct.pack(">I", zlib.crc32(kind + data))
    return struct.pack(">I", len(data)) + kind + data + check


head = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 2, 0, 0, 0)
with open(sys.argv[1], "wb") as file:
    file.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head))
    file.write(chunk(b"IDAT", zlib.compress(lines)) + chunk(b"IEND", b""))
PYTHON

faketime -f '@2027-01-15 10:08:20' python3 scripts/fake-web.py $port 2>/dev/null &
web=$!

cp src/layouts/todo.md "$folder"

# Draws a config at a time of day, 1280x720 unless it gets a size.
draw() {
    local config=$folder/$1.toml
    # Real logos are trademarked, and made-up ones say nothing.
    sed -i '/^logos = /d; s/^teams = .*/&\nlogos = false/' "$config"
    HOME=$folder DISPLAY=none MANTEL_WEB=http://127.0.0.1:$port \
        faketime -f "@2027-01-15 $2" target/debug/mantel run --windowed --config "$config" \
        --realtime --fps 1 --frames 8 --size "${3:-1280x720}" --scale 1 --out "$folder/$1" >"$folder/$1.log" 2>&1 ||
        { cat "$folder/$1.log" >&2 && exit 1; }
    # The last one, once everything has loaded.
    cp "$(printf '%s\n' "$folder/$1"/*.png | tail -n 1)" "docs/images/$1.png"
}
cp src/layouts/*.toml "$folder"
# One page of the sample each, with the modules that need a key, and without what is only true of this machine.
for page in time weather news home; do
    awk -v RS= -v ORS='\n\n' -v page="[pages.$page]" '/\[night]/ || /\[pages\./ && !index($0, page) { next } 1' \
        docs/sample.toml |
        sed 's/"todo", /&"home-assistant", "now-playing", "assistant", /; s/"sports", /&"stocks", "traffic", /; s/^show = .*/show = ["memory", "disk", "uptime"]/' \
            >"$folder/sample-$page.toml"
done
pids=()
for layout in family desk agenda kitchen; do draw $layout 10:08:20 & pids+=($!); done
draw hallway 10:08:20 720x1280 & pids+=($!)
for page in time weather news home; do draw sample-$page 10:08:20 & pids+=($!); done
for layout in photos pages; do draw $layout 20:08:20 & pids+=($!); done
for pid in "${pids[@]}"; do wait "$pid"; done
du -k docs/images/*.png
