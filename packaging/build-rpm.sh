#!/usr/bin/env bash
# Fabrique le paquet RPM (source et binaire) de conky-studio, hors ligne.
#   ./packaging/build-rpm.sh          → target/rpm/RPMS/<arch>/conky-studio-*.rpm
# Prérequis : sudo dnf install rpm-build rpmdevtools gtk4-devel libadwaita-devel \
#             gtksourceview5-devel wayland-devel gettext desktop-file-utils
set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NAME=conky-studio
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$SRC/Cargo.toml" | head -1)"
TOP="$SRC/target/rpm"
STAGE="$TOP/stage/$NAME-$VERSION"

command -v rpmbuild >/dev/null || {
    echo "✗ rpmbuild introuvable : sudo dnf install rpm-build" >&2
    exit 1
}

rm -rf "$TOP"
mkdir -p "$TOP"/{SOURCES,SPECS,BUILD,RPMS,SRPMS} "$STAGE"

echo "→ Archive des sources (fichiers du dépôt, hors fichiers ignorés)"
git -C "$SRC" ls-files -z --cached --others --exclude-standard | (cd "$SRC" && xargs -0 cp --parents -t "$STAGE")
tar -C "$TOP/stage" -czf "$TOP/SOURCES/$NAME-$VERSION.tar.gz" "$NAME-$VERSION"

echo "→ Crates Rust pour une compilation hors ligne"
(cd "$STAGE" && cargo vendor --locked --versioned-dirs vendor >/dev/null)
tar -C "$STAGE" -cJf "$TOP/SOURCES/$NAME-$VERSION-vendor.tar.xz" vendor

cp "$SRC/packaging/$NAME.spec" "$TOP/SPECS/"
echo "→ rpmbuild"
rpmbuild --define "_topdir $TOP" -ba "$TOP/SPECS/$NAME.spec"

echo "✓ Paquets :"
find "$TOP/RPMS" "$TOP/SRPMS" -name '*.rpm' -printf '  %p\n'
echo "  Installation : sudo dnf install $TOP/RPMS/$(uname -m)/$NAME-$VERSION-*.rpm"
