#!/usr/bin/env bash
# Builds the RPM package (source and binary) of conky-studio, offline.
#   ./packaging/build-rpm.sh --source → only the source package (used by COPR)
#   ./packaging/build-rpm.sh          → target/rpm/RPMS/<arch>/conky-studio-*.rpm
# Requirements: sudo dnf install rpm-build rpmdevtools gtk4-devel libadwaita-devel \
#               gtksourceview5-devel wayland-devel gettext desktop-file-utils
set -euo pipefail

BUILD=-ba
[ "${1:-}" != --source ] || BUILD=-bs

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NAME=conky-studio
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$SRC/Cargo.toml" | head -1)"
TOP="$SRC/target/rpm"
STAGE="$TOP/stage/$NAME-$VERSION"

command -v rpmbuild >/dev/null || {
    echo "✗ rpmbuild not found: sudo dnf install rpm-build" >&2
    exit 1
}

rm -rf "$TOP"
mkdir -p "$TOP"/{SOURCES,SPECS,BUILD,RPMS,SRPMS} "$STAGE"

echo "→ Source archive (repository files, ignored files excluded)"
git -C "$SRC" ls-files -z --cached --others --exclude-standard | (cd "$SRC" && xargs -0 cp --parents -t "$STAGE")
tar -C "$TOP/stage" -czf "$TOP/SOURCES/$NAME-$VERSION.tar.gz" "$NAME-$VERSION"

echo "→ Rust crates for an offline build"
(cd "$STAGE" && cargo vendor --locked --versioned-dirs vendor >/dev/null)
tar -C "$STAGE" -cJf "$TOP/SOURCES/$NAME-$VERSION-vendor.tar.xz" vendor

cp "$SRC/packaging/$NAME.spec" "$TOP/SPECS/"
echo "→ rpmbuild"
rpmbuild --define "_topdir $TOP" "$BUILD" "$TOP/SPECS/$NAME.spec"

echo "✓ Packages:"
find "$TOP/RPMS" "$TOP/SRPMS" -name '*.rpm' -printf '  %p\n'
[ "$BUILD" = -bs ] || echo "  Install with: sudo dnf install $TOP/RPMS/$(uname -m)/$NAME-$VERSION-*.rpm"
