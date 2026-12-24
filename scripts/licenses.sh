#!/usr/bin/env bash
# Writes the licenses of everything in the program to a file. Fails if a crate has one that about.toml
# doesn't accept. It needs cargo-about.
#   scripts/licenses.sh THIRD-PARTY.md
set -euo pipefail
to=$(realpath "$1")
cd "$(dirname "$0")/.."

# Prints the folder of a crate's source.
source_of() {
    cargo metadata --format-version 1 --locked | python3 -c "
import json, pathlib, sys
crates = json.load(sys.stdin)['packages']
print(next(pathlib.Path(c['manifest_path']).parent for c in crates if c['name'] == '$1'))"
}
rune=$(source_of rune)
fonts=$(source_of rune-text-fonts)/assets

cargo about generate --locked --fail scripts/licenses.hbs >"$to"
# Adds a file as it is.
add() {
    printf '## %s\n\n~~~text\n' "$1"
    cat "$2"
    printf '\n~~~\n\n'
}
{
    add "The font Inter" "$fonts/Inter-LICENSE.txt"
    add "The font IBM Plex Mono" "$fonts/IBMPlexMono-LICENSE.txt"
    # cargo-about can't read this one, because it holds many.
    add "AWS-LC" "$(source_of aws-lc-sys)/aws-lc/LICENSE"
    printf '## What Rune is built from\n\n'
    # Its headings go under this one.
    sed 's/^#/###/' "$rune/../../THIRD_PARTY_NOTICES.md"
} >>"$to"
