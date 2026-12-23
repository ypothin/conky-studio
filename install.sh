#!/usr/bin/env bash
# Installs conky-studio for the current user (without sudo):
#   - conky-studio and conky-studio-gui binaries in $PREFIX/bin
#   - Applications menu entry and icons in $PREFIX/share
#
# Usage:
#   ./install.sh               installs into ~/.local
#   ./install.sh --uninstall   uninstalls
#   PREFIX=/path ./install.sh
set -euo pipefail

APP_ID="io.github.conky_studio.ConkyStudio"
PREFIX="${PREFIX:-$HOME/.local}"
BINDIR="$PREFIX/bin"
APPS_DIR="$PREFIX/share/applications"
ICONS_DIR="$PREFIX/share/icons/hicolor"
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

DESKTOP_FILE="$APPS_DIR/$APP_ID.desktop"
ICON_FILE="$ICONS_DIR/scalable/apps/$APP_ID.svg"
SYMBOLIC_FILE="$ICONS_DIR/symbolic/apps/$APP_ID-symbolic.svg"
LOCALE_DIR="$PREFIX/share/locale"
METAINFO_FILE="$PREFIX/share/metainfo/$APP_ID.metainfo.xml"

languages() {
    grep -v '^[[:space:]]*$' "$SRC/po/LINGUAS"
}

refresh_caches() {
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database -q "$APPS_DIR" || true
    fi
    if command -v gtk4-update-icon-cache >/dev/null; then
        gtk4-update-icon-cache -q -t -f "$ICONS_DIR" || true
    elif command -v gtk-update-icon-cache >/dev/null; then
        gtk-update-icon-cache -q -t -f "$ICONS_DIR" || true
    fi
}

do_uninstall() {
    rm -fv "$DESKTOP_FILE" "$ICON_FILE" "$SYMBOLIC_FILE" "$METAINFO_FILE" \
        "$BINDIR/conky-studio" "$BINDIR/conky-studio-gui"
    for lang in $(languages); do
        rm -fv "$LOCALE_DIR/$lang/LC_MESSAGES/conky-studio.mo"
    done
    refresh_caches
    echo "✓ conky studio uninstalled."
    echo "  Autostart and ~/.config/conky-studio are left untouched:"
    echo "  run \`conky-studio autostart disable\` first if needed."
}

do_install() {
    # The path is written into the .desktop file: refuse anything that would need
    # escaping (see the Desktop Entry specification).
    if [[ "$BINDIR" =~ [[:space:]\"\'\\\$\`%\;] ]]; then
        echo "✗ PREFIX contains unsupported characters: $PREFIX" >&2
        exit 1
    fi

    # Build in the project's target/ folder: later builds
    # reuse the cache (unlike `cargo install`).
    echo "→ Build (release)"
    cargo build --release --locked --manifest-path "$SRC/Cargo.toml" \
        -p conky-studio -p conky-studio-gui

    echo "→ Installing the binaries into $BINDIR"
    command install -Dm755 "$SRC/target/release/conky-studio" "$BINDIR/conky-studio"
    command install -Dm755 "$SRC/target/release/conky-studio-gui" "$BINDIR/conky-studio-gui"

    echo "→ Translations"
    for lang in $(languages); do
        mkdir -p "$LOCALE_DIR/$lang/LC_MESSAGES"
        msgfmt --check -o "$LOCALE_DIR/$lang/LC_MESSAGES/conky-studio.mo" "$SRC/po/$lang.po"
    done

    echo "→ Applications menu entry and icons"
    command install -Dm644 "$SRC/data/icons/hicolor/scalable/apps/$APP_ID.svg" "$ICON_FILE"
    command install -Dm644 "$SRC/data/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg" "$SYMBOLIC_FILE"
    mkdir -p "$APPS_DIR"
    sed "s|@BINDIR@|$BINDIR|g" "$SRC/data/$APP_ID.desktop.in" > "$DESKTOP_FILE"
    chmod 644 "$DESKTOP_FILE"
    command install -Dm644 "$SRC/data/$APP_ID.metainfo.xml" "$METAINFO_FILE"
    if command -v desktop-file-validate >/dev/null; then
        desktop-file-validate "$DESKTOP_FILE"
    fi
    refresh_caches

    echo "✓ conky studio installed. Look for \"conky studio\" in the Applications menu."
    case ":$PATH:" in
        *":$BINDIR:"*) ;;
        *) echo "ℹ $BINDIR is not in your PATH: add it to use the conky-studio command." ;;
    esac
}

case "${1:-}" in
    "") do_install ;;
    --uninstall) do_uninstall ;;
    *) echo "Usage: $0 [--uninstall]" >&2; exit 2 ;;
esac
