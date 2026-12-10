#!/usr/bin/env bash
# Installe conky-studio pour l'utilisateur courant (sans sudo) :
#   - binaires conky-studio et conky-studio-gui dans $PREFIX/bin
#   - entrée du menu Applications et icônes dans $PREFIX/share
#
# Usage :
#   ./install.sh               installe dans ~/.local
#   ./install.sh --uninstall   désinstalle
#   PREFIX=/chemin ./install.sh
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
    rm -fv "$DESKTOP_FILE" "$ICON_FILE" "$SYMBOLIC_FILE" \
        "$BINDIR/conky-studio" "$BINDIR/conky-studio-gui"
    for lang in $(languages); do
        rm -fv "$LOCALE_DIR/$lang/LC_MESSAGES/conky-studio.mo"
    done
    refresh_caches
    echo "✓ conky studio désinstallé."
    echo "  Le démarrage automatique et ~/.config/conky-studio ne sont pas touchés :"
    echo "  lance d'abord \`conky-studio autostart disable\` si besoin."
}

do_install() {
    # Le chemin est écrit dans le fichier .desktop : on refuse ce qui demanderait
    # un échappement (voir la spécification Desktop Entry).
    if [[ "$BINDIR" =~ [[:space:]\"\'\\\$\`%\;] ]]; then
        echo "✗ PREFIX contient des caractères non pris en charge : $PREFIX" >&2
        exit 1
    fi

    # Compilation dans le dossier target/ du projet : les compilations suivantes
    # réutilisent le cache (contrairement à `cargo install`).
    echo "→ Compilation (release)"
    cargo build --release --locked --manifest-path "$SRC/Cargo.toml" \
        -p conky-studio -p conky-studio-gui

    echo "→ Installation des binaires dans $BINDIR"
    command install -Dm755 "$SRC/target/release/conky-studio" "$BINDIR/conky-studio"
    command install -Dm755 "$SRC/target/release/conky-studio-gui" "$BINDIR/conky-studio-gui"

    echo "→ Traductions"
    for lang in $(languages); do
        mkdir -p "$LOCALE_DIR/$lang/LC_MESSAGES"
        msgfmt --check -o "$LOCALE_DIR/$lang/LC_MESSAGES/conky-studio.mo" "$SRC/po/$lang.po"
    done

    echo "→ Entrée du menu Applications et icônes"
    command install -Dm644 "$SRC/data/icons/hicolor/scalable/apps/$APP_ID.svg" "$ICON_FILE"
    command install -Dm644 "$SRC/data/icons/hicolor/symbolic/apps/$APP_ID-symbolic.svg" "$SYMBOLIC_FILE"
    mkdir -p "$APPS_DIR"
    sed "s|@BINDIR@|$BINDIR|g" "$SRC/data/$APP_ID.desktop.in" > "$DESKTOP_FILE"
    chmod 644 "$DESKTOP_FILE"
    if command -v desktop-file-validate >/dev/null; then
        desktop-file-validate "$DESKTOP_FILE"
    fi
    refresh_caches

    echo "✓ conky studio installé. Cherche « conky studio » dans le menu Applications."
    case ":$PATH:" in
        *":$BINDIR:"*) ;;
        *) echo "ℹ $BINDIR n'est pas dans ton PATH : ajoute-le pour utiliser la commande conky-studio." ;;
    esac
}

case "${1:-}" in
    "") do_install ;;
    --uninstall) do_uninstall ;;
    *) echo "Usage : $0 [--uninstall]" >&2; exit 2 ;;
esac
