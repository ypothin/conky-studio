#!/usr/bin/env bash
# Fabrique le paquet .deb de conky-studio. À lancer SUR Debian/Ubuntu : le
# paquet dépend des bibliothèques de la machine qui le construit.
#   ./packaging/build-deb.sh        → target/debian/conky-studio_*.deb
# Prérequis (Ubuntu 24.04+, Debian 13+) :
#   sudo apt install build-essential pkg-config gettext libgtk-4-dev \
#        libadwaita-1-dev libgtksourceview-5-dev libwayland-dev
#   Rust ≥ 1.93 avec rustup (https://rustup.rs), puis : cargo install cargo-deb
set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_ID="io.github.conky_studio.ConkyStudio"
ASSETS="$SRC/target/deb-assets"
cd "$SRC"

command -v cargo-deb >/dev/null || {
    echo "✗ cargo-deb introuvable : cargo install cargo-deb" >&2
    exit 1
}

# Les langues de po/LINGUAS doivent toutes figurer dans les assets du paquet.
for lang in $(grep -v '^[[:space:]]*$' po/LINGUAS); do
    grep -q "locale/$lang/LC_MESSAGES" crates/gui/Cargo.toml || {
        echo "✗ langue « $lang » absente de [package.metadata.deb] dans crates/gui/Cargo.toml" >&2
        exit 1
    }
done

echo "→ Compilation (release)"
cargo build --release --locked -p conky-studio -p conky-studio-gui

echo "→ Traductions et entrée de menu"
rm -rf "$ASSETS"
for lang in $(grep -v '^[[:space:]]*$' po/LINGUAS); do
    mkdir -p "$ASSETS/locale/$lang/LC_MESSAGES"
    msgfmt --check -o "$ASSETS/locale/$lang/LC_MESSAGES/conky-studio.mo" "po/$lang.po"
done
sed "s|@BINDIR@|/usr/bin|g" "data/$APP_ID.desktop.in" > "$ASSETS/$APP_ID.desktop"

echo "→ Paquet"
cargo deb -p conky-studio-gui --no-build --output target/debian/
echo "✓ Installation : sudo apt install ./target/debian/conky-studio_*.deb"
