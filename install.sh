#!/usr/bin/env bash
# Installs mantel, or updates it, in ~/.local/bin:
#   curl -fsSL https://raw.githubusercontent.com/mattmiranda55/mantel/master/install.sh | bash
# Set MANTEL_BETA=1 to get betas as well, or MANTEL_VERSION to a tag like v0.1.0 to get that release.
# `mantel update` runs the copy of this script that was built into it.
set -euo pipefail

repo=mattmiranda55/mantel
bin=~/.local/bin

fail() {
    echo "mantel: $1" >&2
    exit 1
}

# Gives up on a server that doesn't answer or stops sending.
get() {
    curl -fsSL --connect-timeout 20 --speed-time 30 "$@"
}

# Puts versions in order, oldest first. A beta comes before the version that it is for.
in_order() {
    tr - '~' | sort -V | tr '~' -
}

# Prints the newest release as a tag. Betas count if MANTEL_BETA is 1 or there is nothing else.
newest() {
    get "https://api.github.com/repos/$repo/releases?per_page=30" |
        { grep -o '"tag_name": *"[^"]*"\|"prerelease": *[a-z]*' || true; } |
        awk -F '"' -v beta="${MANTEL_BETA:-}" '
            /tag_name/ { tag = $4; next }
            /false/ { stable = stable tag "\n" }
            { all = all tag "\n" }
            END { printf "%s", beta == 1 || stable == "" ? all : stable }' |
        in_order | tail -n 1
}

# Prints the installed version as a tag, or nothing if there is none that runs.
installed_version() {
    "$bin/mantel" --version 2>/dev/null | sed -n 's/^mantel /v/p' || true
}

# It all runs from here, so that a download that is cut short does nothing.
main() {
    [ "$(uname -s)" = Linux ] || fail "this only runs on Linux"
    local arch only_pi=
    arch=$(uname -m)
    case $arch in
    aarch64) ;;
    x86_64) only_pi=". Up to v0.1.0-beta.2 it was only for the Raspberry Pi" ;;
    *) arch= ;;
    esac
    # A 32-bit Raspberry Pi OS can have a 64-bit kernel.
    if [ -z "$arch" ] || [ "$(getconf LONG_BIT)" != 64 ]; then
        fail "this needs a 64-bit Raspberry Pi OS, or a PC with 64-bit Linux"
    fi
    [ "$(id -u)" != 0 ] || fail "run this without sudo, as the user who logs in to the desktop"

    local version installed folder file link
    version=${MANTEL_VERSION:-}
    if [ -z "$version" ]; then
        version=$(newest) || fail "cannot get the list of releases from GitHub. Try again later"
        [ -n "$version" ] || fail "there are no releases yet"
    fi
    installed=$(installed_version)
    if [ "$installed" = "$version" ]; then
        if [ -n "${MANTEL_VERSION:-}" ]; then
            echo "mantel $version is already installed."
        else
            echo "mantel $version is already installed, and it is the newest version."
        fi
        return
    fi
    if [ -z "${MANTEL_VERSION:-}" ] && [ -n "$installed" ] &&
        [ "$(printf '%s\n' "$installed" "$version" | in_order | tail -n 1)" = "$installed" ]; then
        echo "mantel $installed is installed, which is newer than $version. Nothing changes."
        if [[ $installed == *-* && ${MANTEL_BETA:-} != 1 ]]; then
            echo "To look for a newer beta, run \`MANTEL_BETA=1 mantel update\`."
        fi
        return
    fi

    folder=$(mktemp -d)
    # shellcheck disable=SC2064
    trap "rm -rf '$folder' '$bin/mantel.new'" EXIT

    echo "Downloading mantel $version"
    file=mantel-$arch-linux.tar.gz
    link=https://github.com/$repo/releases/download/$version/$file
    get -o "$folder/$file" "$link" || fail "cannot download mantel $version$only_pi"
    get -o "$folder/$file.sha256" "$link.sha256" || fail "cannot download the checksum of mantel $version"
    (cd "$folder" && sha256sum --check --quiet "$file.sha256") ||
        fail "the download is damaged. Try again"
    tar xzf "$folder/$file" -C "$folder"

    mkdir -p "$bin"
    mv "$folder/mantel" "$bin/mantel.new"
    "$bin/mantel.new" --version >/dev/null || fail "mantel $version does not run on this system"
    # Renaming works while the old version is running.
    mv "$bin/mantel.new" "$bin/mantel"
    echo "Installed mantel $version in ~/.local/bin"

    if systemctl --user --quiet is-active mantel.service; then
        "$bin/mantel" start ||
            fail "mantel $version is installed, but it did not start. Fix that, then run \`mantel start\`"
        return
    fi
    if [ -e ~/.config/mantel.toml ]; then
        echo "Your config is still at ~/.config/mantel.toml."
    else
        "$bin/mantel" init
    fi
    case ":$PATH:" in
    *":$bin:"*) echo "Run \`mantel start\` to show it." ;;
    *) echo "Run \`~/.local/bin/mantel start\` to show it. After your next login, \`mantel\` is enough." ;;
    esac
    if [ -z "$installed" ] && [ "$arch" = aarch64 ]; then
        echo "The screen stays black for about four minutes the first time, while the Pi prepares its graphics."
    fi
}

main
