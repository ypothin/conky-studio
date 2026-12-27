# RPM package of conky-studio. Built offline: the Rust crates are
# shipped in a "vendor" archive (see packaging/build-rpm.sh).

%global app_id io.github.conky_studio.ConkyStudio

Name:           conky-studio
Version:        0.7.0
Release:        1%{?dist}
Summary:        Conky widget manager and theme editor

License:        GPL-3.0-or-later
Source0:        %{name}-%{version}.tar.gz
Source1:        %{name}-%{version}-vendor.tar.xz

ExclusiveArch:  %{rust_arches}

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  gettext
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib
BuildRequires:  pkgconfig(gtk4) >= 4.10
BuildRequires:  pkgconfig(libadwaita-1) >= 1.5
BuildRequires:  pkgconfig(gtksourceview-5) >= 5.4
BuildRequires:  pkgconfig(wayland-client)

Requires:       conky
Requires:       fontconfig
Recommends:     iw
Recommends:     curl

%description
conky studio starts, places and designs Conky desktop widgets, and starts
them at login, on X11, Wayland and GNOME. It imports and repairs themes,
converts old ones, and edits them with a live preview: settings form, code
view and a layout editor with clocks, gauges, graphs, weather and disks.

%prep
%autosetup -n %{name}-%{version}
tar -xJf %{SOURCE1}
mkdir -p .cargo
cat > .cargo/config.toml <<'CFG'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
CFG

%build
export CARGO_HOME="$PWD/.cargo-home"
cargo build --release --locked --offline -p conky-studio -p conky-studio-gui
for lang in $(grep -v '^[[:space:]]*$' po/LINGUAS); do
    mkdir -p locale/$lang/LC_MESSAGES
    msgfmt --check -o locale/$lang/LC_MESSAGES/%{name}.mo po/$lang.po
done

%install
install -Dm755 target/release/conky-studio %{buildroot}%{_bindir}/conky-studio
install -Dm755 target/release/conky-studio-gui %{buildroot}%{_bindir}/conky-studio-gui
install -Dm644 data/icons/hicolor/scalable/apps/%{app_id}.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
install -Dm644 data/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg \
    %{buildroot}%{_datadir}/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg
mkdir -p %{buildroot}%{_datadir}/applications
sed "s|@BINDIR@|%{_bindir}|g" data/%{app_id}.desktop.in \
    > %{buildroot}%{_datadir}/applications/%{app_id}.desktop
install -Dm644 data/%{app_id}.metainfo.xml %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml
mkdir -p %{buildroot}%{_datadir}/locale
cp -a locale/* %{buildroot}%{_datadir}/locale/
%find_lang %{name}

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml

%files -f %{name}.lang
%license LICENSE
%doc README.md
%{_bindir}/conky-studio
%{_bindir}/conky-studio-gui
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/icons/hicolor/symbolic/apps/%{app_id}-symbolic.svg

%changelog
* Sun Dec 27 2026 potpot - 0.7.0-1
- Calendar dial: icons in the small gauges and gradient hour bars

* Thu Dec 24 2026 potpot - 0.6.0-1
- Launch screen, one window, zoom to the pixel and folding panels in the editor
- Disks and drives element, more than a hundred variables to insert
- Save the position in the theme, drag a widget to another screen
- Keyboard shortcuts window, translated command line, AppStream description

* Thu Dec 17 2026 potpot - 0.5.0-1
- Frosted glass effect for the blocks: the blurred wallpaper behind the widget
- Two looks in the style of macOS, dark and light

* Thu Dec 17 2026 potpot - 0.4.0-1
- Editor in the main window, opened by a click on the image of a theme
- Layers tab: select, hide, lock, rename and reorder blocks and elements
- Widgets started at login are visible again on GNOME, configurable delay

* Thu Dec 17 2026 potpot - 0.3.0-1
- Calendar dial and weather elements, rings face for the analog clock
- Gallery of themes, element palette, center guides, copy and paste
- Block shadow, gradient and neon edge, modern looks
- Preview switch in the editor, variables for the texts

* Sat Dec 12 2026 potpot - 0.2.0-1
- Proportional resizing of elements and blocks in the layout editor
- Analog clock element

* Thu Dec 10 2026 potpot - 0.1.0-1
- First package
