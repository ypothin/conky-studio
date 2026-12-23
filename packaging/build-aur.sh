#!/usr/bin/env bash
# Prepares the files to publish on the AUR for a released version: the PKGBUILD
# with the checksum of the archive on GitHub, and .SRCINFO, in target/aur/.
# Run it ON Arch, once the tag v<version> is on GitHub.
set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$SRC/target/aur"

command -v makepkg >/dev/null || {
    echo "✗ makepkg not found: run this script on Arch Linux" >&2
    exit 1
}

rm -rf "$OUT"
mkdir -p "$OUT"
cp "$SRC/packaging/arch/PKGBUILD" "$OUT/"
cd "$OUT"
url="$(bash -c 'source ./PKGBUILD; echo "${source[0]#*::}"')"
sum="$(curl -fsSL "$url" | sha256sum | cut -d' ' -f1)"
sed -i "s/^sha256sums=.*/sha256sums=('$sum')/; /^# Local build/,/^# the AUR/d" PKGBUILD
makepkg --printsrcinfo >.SRCINFO
echo "✓ $OUT/PKGBUILD and .SRCINFO, for $url"
