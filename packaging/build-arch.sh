#!/usr/bin/env bash
# Fabrique le paquet Arch de conky-studio depuis ce dépôt. À lancer SUR Arch
# (ou une dérivée) : ./packaging/build-arch.sh → target/arch/conky-studio-*.pkg.tar.zst
# Prérequis : sudo pacman -S --needed base-devel cargo gettext
set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NAME=conky-studio
VERSION="$(sed -n 's/^pkgver=//p' "$SRC/packaging/arch/PKGBUILD")"
WORK="$SRC/target/arch"

command -v makepkg >/dev/null || {
    echo "✗ makepkg introuvable : ce script se lance sur Arch Linux" >&2
    exit 1
}

rm -rf "$WORK"
mkdir -p "$WORK/stage/$NAME-$VERSION"
echo "→ Archive des sources (fichiers du dépôt, hors fichiers ignorés)"
git -C "$SRC" ls-files -z --cached --others --exclude-standard \
    | (cd "$SRC" && xargs -0 cp --parents -t "$WORK/stage/$NAME-$VERSION")
tar -C "$WORK/stage" -czf "$WORK/$NAME-$VERSION.tar.gz" "$NAME-$VERSION"
rm -rf "$WORK/stage"
cp "$SRC/packaging/arch/PKGBUILD" "$WORK/"

echo "→ makepkg"
(cd "$WORK" && makepkg --force --cleanbuild)
echo "✓ Installation : sudo pacman -U $WORK/$NAME-$VERSION-*.pkg.tar.zst"
