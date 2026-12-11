#!/usr/bin/env bash
# Builds the .deb package of conky-studio. Run it ON Debian/Ubuntu: the
# package depends on the libraries of the machine that builds it.
#   ./packaging/build-deb.sh        → target/debian/conky-studio_*.deb
# Requirements (Ubuntu 24.04+, Debian 13+):
#   sudo apt install build-essential pkg-config gettext libgtk-4-dev \
#        libadwaita-1-dev libgtksourceview-5-dev libwayland-dev
#   Rust ≥ 1.93 with rustup (https://rustup.rs), then: cargo install cargo-deb
set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_ID="io.github.conky_studio.ConkyStudio"
ASSETS="$SRC/target/deb-assets"
cd "$SRC"

command -v cargo-deb >/dev/null || {
    echo "✗ cargo-deb not found: cargo install cargo-deb" >&2
    exit 1
}

# Every language in po/LINGUAS must be listed in the package assets.
for lang in $(grep -v '^[[:space:]]*$' po/LINGUAS); do
    grep -q "locale/$lang/LC_MESSAGES" crates/gui/Cargo.toml || {
        echo "✗ language \"$lang\" missing from [package.metadata.deb] in crates/gui/Cargo.toml" >&2
        exit 1
    }
done

echo "→ Build (release)"
cargo build --release --locked -p conky-studio -p conky-studio-gui

echo "→ Translations and menu entry"
rm -rf "$ASSETS"
for lang in $(grep -v '^[[:space:]]*$' po/LINGUAS); do
    mkdir -p "$ASSETS/locale/$lang/LC_MESSAGES"
    msgfmt --check -o "$ASSETS/locale/$lang/LC_MESSAGES/conky-studio.mo" "po/$lang.po"
done
sed "s|@BINDIR@|/usr/bin|g" "data/$APP_ID.desktop.in" > "$ASSETS/$APP_ID.desktop"

echo "→ Package"
cargo deb -p conky-studio-gui --no-build --output target/debian/
echo "✓ Install with: sudo apt install ./target/debian/conky-studio_*.deb"
