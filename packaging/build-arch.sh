#!/usr/bin/env bash
# Builds the Arch package of conky-studio from this repository. Run it ON Arch
# (or a derivative): ./packaging/build-arch.sh → target/arch/conky-studio-*.pkg.tar.zst
# Requirements: sudo pacman -S --needed base-devel cargo gettext
set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NAME=conky-studio
VERSION="$(sed -n 's/^pkgver=//p' "$SRC/packaging/arch/PKGBUILD")"
WORK="$SRC/target/arch"

command -v makepkg >/dev/null || {
    echo "✗ makepkg not found: run this script on Arch Linux" >&2
    exit 1
}

rm -rf "$WORK"
mkdir -p "$WORK/stage/$NAME-$VERSION"
echo "→ Source archive (repository files, ignored files excluded)"
git -C "$SRC" ls-files -z --cached --others --exclude-standard \
    | (cd "$SRC" && xargs -0 cp --parents -t "$WORK/stage/$NAME-$VERSION")
tar -C "$WORK/stage" -czf "$WORK/$NAME-$VERSION.tar.gz" "$NAME-$VERSION"
rm -rf "$WORK/stage"
cp "$SRC/packaging/arch/PKGBUILD" "$WORK/"

echo "→ makepkg"
(cd "$WORK" && makepkg --force --cleanbuild)
echo "✓ Install with: sudo pacman -U $WORK/$NAME-$VERSION-*.pkg.tar.zst"
