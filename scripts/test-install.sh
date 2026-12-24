#!/usr/bin/env bash
# Tests install.sh with made-up releases, in a home folder of its own and without the network.
# shellcheck disable=SC2016  # The stand-ins read their variables when they run.
set -euo pipefail
cd "$(dirname "$0")/.."

script=$PWD/install.sh
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir "$root/bin" "$root/web"
export ROOT=$root ARCH=aarch64

stand_in() {
    cat >"$root/bin/$1"
    chmod +x "$root/bin/$1"
}
stand_in uname <<<'#!/bin/sh
[ "$1" = -m ] && echo "$ARCH" || echo Linux'
stand_in getconf <<<'#!/bin/sh
echo "${BITS:-64}"'
stand_in id <<<'#!/bin/sh
echo 1000'
stand_in systemctl <<<'#!/bin/sh
[ -e "$ROOT/running" ]'
stand_in curl <<<'#!/bin/bash
while [ $# -gt 1 ]; do
    if [ "$1" = -o ]; then to=$2; fi
    shift
done
case $1 in
*api.github.com*) cat "$ROOT/web/list" ;;
*) cp "$ROOT/web/${1##*/download/}" "$to" 2>/dev/null || exit 22 ;;
esac'

# Makes the releases that GitHub has, in the order of its list.
releases() {
    local tag beta folder file
    for tag in "$@"; do
        folder=$root/web/$tag
        mkdir -p "$folder"
        cat >"$folder/mantel" <<<"#!/bin/sh
case \$1 in
--version) echo 'mantel ${tag#v}' ;;
*) echo \"\$1\" >>\"\$ROOT/ran\" ;;
esac"
        chmod +x "$folder/mantel"
        echo licenses >"$folder/THIRD-PARTY.md"
        for file in mantel-{aarch64,x86_64}-linux.tar.gz; do
            (cd "$folder" && tar czf "$file" THIRD-PARTY.md mantel && sha256sum "$file" >"$file.sha256")
        done
    done
    for tag in "$@"; do
        beta=false
        if [[ $tag == *-* ]]; then beta=true; fi
        cat <<<"  {
    \"tag_name\": \"$tag\",
    \"name\": \"$tag\",
    \"draft\": false,
    \"prerelease\": $beta,
    \"body\": \"The \\\"tag_name\\\": \\\"v9.9.9\\\" is not a release\"
  },"
    done >"$root/web/list"
}

# Starts over with a version installed, or with none.
home() {
    export HOME=$root/home
    rm -rf "$HOME" "$root/ran" "$root/running"
    mkdir -p "$HOME/.local/bin"
    if [ $# = 1 ]; then cp "$root/web/$1/mantel" "$HOME/.local/bin/"; fi
}

# Runs the script with the settings given, and compares the version that is installed after it.
expect() {
    local version=$1 says=$2 output got
    shift 2
    output=$(env PATH="$root/bin:$PATH" "$@" bash "$script" 2>&1) || true
    got=$("$HOME/.local/bin/mantel" --version 2>/dev/null) || got="mantel none"
    if [ "$got" != "mantel ${version#v}" ] || [[ $output != *"$says"* ]]; then
        echo "test-install: line ${BASH_LINENO[0]}: expected $version and \"$says\", got $got and:" >&2
        echo "$output" >&2
        exit 1
    fi
}

echo "Only betas"
releases v0.1.0-beta.10 v0.1.0-beta.9
home
expect v0.1.0-beta.10 "Installed mantel v0.1.0-beta.10"
[ "$(cat "$root/ran")" = init ]
expect v0.1.0-beta.10 "it is the newest version"
home v0.1.0-beta.9
expect v0.1.0-beta.10 "Installed"

echo "A stable release and newer betas"
releases v0.2.0-beta.2 v0.2.0-beta.1 v0.1.0 v0.1.0-beta.10
home
expect v0.1.0 "Installed"
expect v0.2.0-beta.2 "Installed" MANTEL_BETA=1
expect v0.2.0-beta.2 "newer than v0.1.0. Nothing changes"
expect v0.2.0-beta.2 "it is the newest version" MANTEL_BETA=1
home v0.2.0-beta.1
expect v0.2.0-beta.1 "MANTEL_BETA=1 mantel update"
expect v0.2.0-beta.2 "Installed" MANTEL_BETA=1
home v0.1.0-beta.10
expect v0.1.0 "Installed"

echo "The stable release of a beta, and a fix for an older version after it"
releases v0.1.1 v0.2.0 v0.2.0-beta.2 v0.1.0
home v0.2.0-beta.2
expect v0.2.0 "Installed"
expect v0.2.0 "it is the newest version" MANTEL_BETA=1

echo "A version that was asked for"
expect v0.1.0 "Installed" MANTEL_VERSION=v0.1.0
expect v0.1.0 "already installed." MANTEL_VERSION=v0.1.0
expect v0.2.0-beta.2 "Installed" MANTEL_VERSION=v0.2.0-beta.2 MANTEL_BETA=0
expect v0.2.0-beta.2 "cannot download mantel v7" MANTEL_VERSION=v7

echo "A dashboard that is running, and a config that is there"
home v0.1.0
touch "$root/running"
expect v0.2.0 "Installed"
[ "$(cat "$root/ran")" = start ]
home v0.1.0
mkdir "$HOME/.config"
echo mine >"$HOME/.config/mantel.toml"
expect v0.2.0 "Your config is still"
[ "$(cat "$HOME/.config/mantel.toml")" = mine ]
[ ! -e "$root/ran" ]

echo "A PC"
home
expect v0.2.0 "Run \`" ARCH=x86_64
home
expect v0.2.0 "prepares its graphics"
home v0.1.0
rm "$root"/web/v0.2.0/mantel-x86_64-linux.tar.gz*
expect v0.1.0 "only for the Raspberry Pi" ARCH=x86_64

echo "Things that go wrong"
home v0.1.0
echo damage >>"$root/web/v0.2.0/mantel-aarch64-linux.tar.gz"
expect v0.1.0 "the download is damaged"
expect v0.1.0 "64-bit Raspberry Pi OS" ARCH=armv7l
expect v0.1.0 "64-bit Raspberry Pi OS" BITS=32
echo "[]" >"$root/web/list"
expect v0.1.0 "there are no releases yet"
rm "$root/web/list"
expect v0.1.0 "cannot get the list"
[ "$(ls -A "$HOME/.local/bin")" = mantel ]
echo "install.sh works"
