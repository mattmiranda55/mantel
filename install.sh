#!/usr/bin/env bash
# Installs mantel, or updates it, in ~/.local/bin:
#   curl -fsSL https://raw.githubusercontent.com/mattmiranda55/mantel/main/install.sh | bash
# Set MANTEL_VERSION to a tag like v0.1.0 to get that release instead of the newest one.
set -euo pipefail

repo=mattmiranda55/mantel
file=mantel-aarch64-linux.tar.gz

fail() {
    echo "mantel: $1" >&2
    exit 1
}

newest() {
    # The "latest" release on GitHub leaves out betas, so this reads the list.
    curl -fsSL "https://api.github.com/repos/$repo/releases?per_page=1" |
        sed -n 's/^ *"tag_name": *"\([^"]*\)".*/\1/p'
}

# It all runs from here, so that a download that is cut short does nothing.
main() {
    [ "$(uname -s)" = Linux ] || fail "this only runs on Linux"
    [ "$(uname -m)" = aarch64 ] || fail "this needs a 64-bit Raspberry Pi OS"
    [ "$(id -u)" != 0 ] || fail "run this without sudo, as the user who logs in to the desktop"

    local version folder link
    version=${MANTEL_VERSION:-$(newest)}
    [ -n "$version" ] || fail "there are no releases yet"
    folder=$(mktemp -d)
    # shellcheck disable=SC2064
    trap "rm -rf '$folder'" EXIT

    echo "Downloading mantel $version"
    link=https://github.com/$repo/releases/download/$version/$file
    curl -fsSL -o "$folder/$file" "$link"
    curl -fsSL -o "$folder/$file.sha256" "$link.sha256"
    (cd "$folder" && sha256sum --check --quiet "$file.sha256") ||
        fail "the download is damaged. Try again"
    tar xzf "$folder/$file" -C "$folder"

    mkdir -p ~/.local/bin
    # Renaming works while the old version is running.
    mv "$folder/mantel" ~/.local/bin/mantel.new
    mv ~/.local/bin/mantel.new ~/.local/bin/mantel
    echo "Installed mantel $version in ~/.local/bin"

    if systemctl --user --quiet is-active mantel.service; then
        ~/.local/bin/mantel start
        return
    fi
    if [ -e ~/.config/mantel.toml ]; then
        echo "Your config is still at ~/.config/mantel.toml."
    else
        ~/.local/bin/mantel init
    fi
    case ":$PATH:" in
    *":$HOME/.local/bin:"*) echo "Run \`mantel start\` to show it." ;;
    *) echo "Run \`~/.local/bin/mantel start\` to show it. After your next login, \`mantel\` is enough." ;;
    esac
    echo "The screen stays black for about four minutes the first time, while the Pi prepares its graphics."
}

main
