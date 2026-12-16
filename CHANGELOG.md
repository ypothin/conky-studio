# Changelog

All notable changes to conky studio are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[semantic versioning](https://semver.org/).

## [Unreleased]

### Added
- **Variables** to insert in any text of an element and in the code: a
  searchable list by category (system, user and session, date and time,
  processor, memory, disks, network, battery), including what conky has no
  variable for, such as the operating system, the user's name, the desktop
  or the Wi-Fi network.

### Changed
- The editor no longer starts the widget, in the foreground, as soon as it
  opens: a **Preview** on/off switch shows the theme on the desktop when
  asked, with its own layer and position, and follows each change.
- Generic sample values in the editor preview (address, memory, kernel).
- README screenshots of the application.

### Fixed
- Closing the main window while an editor was open quit at once and left the
  editor's widget running; the application now waits for the editor, and a
  leftover widget is stopped when the theme is opened again.
- `${execi …}` in the text of an element stayed empty: the layout script
  now runs the command itself and keeps its output for the given interval.
- The Arch Linux package no longer comes with a separate `-debug` package.

## [0.2.0] - 2026-12-12

### Added
- **Analog clock** element: classic, Roman, modern or minimal dial; sword
  or baton hands; seconds hand with counterweight, date window, tinted face
  and a text under the center. Bevelled rim, hand shadows, and the glow and
  glossy glass styles. Drawn live at the current time.
- **Proportional resizing** in the layout editor: a corner handle on the
  selected element, the <kbd>+</kbd> and <kbd>−</kbd> keys and "Size, keeping
  proportions" buttons. Text, bars, graphs and gauges grow together; a whole
  block can be scaled with its elements.
- GitHub Actions: continuous integration (format, lint, tests, minimum Rust
  version, translations) and releases that build the `.deb`, RPM and Arch
  packages.

### Changed
- README and code comments are in English.

## [0.1.0] - 2026-12-11

First release.

### Added
- Start, stop and place Conky widgets on X11, Wayland (layer-shell) and
  GNOME (XWayland), with live position, gaps, screen and background opacity.
- Autostart at login (systemd user service or XDG autostart).
- Secure theme import from archives (zip, tar, 7z), folders or single
  configs, with font installation and repair of hard-coded paths.
- Conversion of Conky 1.9 configs to the Lua syntax.
- Theme previews: bundled image or a capture of the widget.
- Theme editor: settings form, code view with highlighting and
  autocompletion, live preview, and a layout editor with blocks, elements,
  bar, graph and ring styles, looks, glossy and glass effects, and conversion
  of existing themes into elements.
- Version history of edited themes and export to a zip archive.
- GTK4 / libadwaita interface, `conky-studio` command line, English and
  French.
- RPM, `.deb` and Arch Linux packages.

[Unreleased]: https://github.com/ypothin/conky-studio/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/ypothin/conky-studio/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ypothin/conky-studio/releases/tag/v0.1.0
