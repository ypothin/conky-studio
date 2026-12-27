# Changelog

All notable changes to conky studio are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[semantic versioning](https://semver.org/).

## [Unreleased]

## [0.7.0] - 2026-12-27

### Added
- **Calendar dial**: icons in the small gauges (disk, memory, processor,
  temperature, battery) instead of their short names, and hour bars filled
  with a gradient. Both are on by default and can be turned off in the
  settings of the element.

## [0.6.0] - 2026-12-24

### Added
- **Save in the theme** writes the position and transparency you chose in the
  theme itself, so that they go with it when you share it. The previous version
  is kept in the history, and the screen is not written: it depends on the
  computer. Also `conky-studio set <theme> --save-in-theme`.
- **Disks and drives** element: the space used on each disk, and the external
  drives (USB keys, external disks) as soon as they are plugged in, marked with
  a dot. It can also show the external drives only.
- **Move a widget to another screen with the mouse**: drop the blue rectangle
  on it, in the settings of the theme.
- **Launch screen**: the logo in a spinning ring and a progress bar, while the
  themes load. The missing previews are now drawn in the background, so the
  window no longer freezes at start.
- **Zoom in the layout editor**, to place elements to the pixel: Ctrl + wheel
  or pinch around the pointer, up to 3200 %, Ctrl + drag (or the wheel, or
  the middle button) to move the view, a pixel grid from 800 %, the position
  of the pointer, and buttons to fit or show the actual size. The zoom bar
  moves by its handle.
- The side panels of the layout editor fold away (buttons in the bar, F9 and
  Shift+F9), to give the whole width to the frame.
- **Keyboard shortcuts** window (Ctrl+? or the main menu), with every
  shortcut of the application.
- A button next to **Preview** minimizes the window to see the widget on the
  desktop.
- More variables to insert: time in 11 cities of the world, keyboard locks,
  workspace, sound volume, graphics card (NVIDIA or AMD, only when there is
  one), memory cache and free memory, free space in %, IPv6 addresses, DNS
  server, CPU frequency governor, threads.
- AppStream description (`metainfo.xml`), installed with every package: software
  centres show the description, screenshots and versions. The About window
  links to the site, the wiki and the issues.

### Changed
- One window: the settings of a theme open as a page of the window, like the
  editor, which goes back to them. Launching conky studio again brings its
  window back instead of opening a second one.
- The menu entry describes conky studio as a widget editor, with more keywords.
- Everything the command line writes is translated, its help and errors included.

### Fixed
- Exporting a theme whose config is directly in a shared folder (the home
  folder, `~/.config/conky`, Downloads…) put every file of that folder in the
  archive, private ones included. Only the config and its layout are exported
  now, and conky studio says so.

## [0.5.0] - 2026-12-17

### Added
- **Frosted glass** effect for the blocks of the layout editor: the wallpaper,
  blurred, shows behind the block, exactly where the widget is. Blur,
  saturation, tint and its opacity, and light on the edge can be set. Two
  looks use it, dark and light, in the style of macOS.
- The glass follows the wallpaper, the light or dark mode, the position of the
  widget and the screens. The images are prepared once and kept in the cache:
  conky blurs nothing, and no GNOME extension is needed. GNOME only for now;
  elsewhere the block is simply transparent.

## [0.4.0] - 2026-12-17

### Added
- **Delay at login** before the widgets start (5 seconds by default), in the Autostart section of
  the main window or with `conky-studio autostart delay <seconds>`.
- **Layers** tab in the layout editor: the blocks and their elements as a
  tree, the top one first. Select, hide (eye), lock (the mouse ignores it),
  rename (double click or F2), fold, duplicate, remove, and drag to change
  the order or move an element to another block.
- Ctrl+P starts or stops the preview on the desktop.

### Changed
- The editor opens in the main window, with a back button, instead of a
  second window, and directly on the **Layout** tab.
- A click on the image of a theme opens the editor. The settings dialog no
  longer opens by itself after creating a theme or leaving the editor.
- Themes made with the layout editor get their image in the gallery without
  starting conky, redrawn when their layout changes.
- Overlapping blocks are drawn by conky in the order of the layers, as in the
  editor: a block covers the text of those under it.

### Fixed
- With GNOME, the widgets started at login stayed invisible although they
  were running: conky was the first X program, and its window was created
  before GNOME managed the X windows. conky studio now waits for the window
  manager before starting conky.
- A layout could stop showing once the window manager resized its window:
  conky does not renew the drawing surface it gives to the scripts. Existing
  themes are fixed without saving them again.

## [0.3.0] - 2026-12-17

### Added
- **Variables** to insert in any text of an element and in the code: a
  searchable list by category (system, user and session, date and time,
  processor, memory, disks, network, battery), including what conky has no
  variable for, such as the operating system, the user's name, the desktop
  or the Wi-Fi network.
- **Copy and paste** of elements and blocks (Ctrl+C, Ctrl+X, Ctrl+V,
  Ctrl+D, or the buttons of the selection), from one block or theme to
  another: a pasted element goes right below the selected one, so pasting
  again stacks copies.
- **Rings** face for the analog clock: coloured arcs that fill clockwise
  around a plain face, for the day (24 h), the hours, the minutes and the
  seconds.
- **Calendar dial** element: the months and the weekdays on two rings
  around the time (the current ones lit), ticks with the current minute
  and second, up to three small gauges (disk, memory, temperature…) and the
  24 hours of the day as small bars.
- **Weather** element: current weather (drawn icon, temperature,
  description, highest and lowest of the day, humidity, wind) and up to
  seven days of forecast, for a city or coordinates. Data come from
  Open-Meteo (no account or key), fetched in the background with curl every
  30 minutes and cached, so drawing never waits for the network.
- **Element palette** in the layout editor: the elements as tiles, with a
  search, to click (added to the selected block) or drag onto the frame
  (dropped where you let go, in the block under the pointer or in a new
  one), and the list of blocks and their elements to select them.
- Block **shadow**, **gradient background** and **neon edge** effect.
- Modern **looks** with their own font, gradient and shadow: Arctic,
  Midnight purple, Mocha, Cyber, Paper.
- **Centering** an element in its block, or a block in the frame,
  horizontally, vertically or both.
- **Center guides** in the layout editor (grid button or G): the middle
  lines of the frame and of the selected block; a dragged block or element
  sticks to them, and the line turns solid once it is centered.

### Changed
- The main window is a **gallery** of theme cards (large preview, name,
  origin, switch, edit and settings buttons); a theme's settings and
  details open in a dialog. "New theme" is the main button, with the
  imports in its menu; "Refresh" moved to the main menu (Ctrl+R).
- The layout editor's "Add" section moved to the palette.
- An element that grows (scaling, text size…) makes its block grow, and the
  blocks below move down, instead of being stopped at the block's edge.
- The editor no longer starts the widget, in the foreground, as soon as it
  opens: a **Preview** on/off switch shows the theme on the desktop when
  asked, with its own layer and position, and follows each change.
- Generic sample values in the editor preview (address, memory, kernel).
- README screenshots of the application (gallery, settings dialog, layout
  editor with its palette, settings form), with sample values only.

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

[Unreleased]: https://github.com/ypothin/conky-studio/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/ypothin/conky-studio/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/ypothin/conky-studio/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/ypothin/conky-studio/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/ypothin/conky-studio/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/ypothin/conky-studio/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/ypothin/conky-studio/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ypothin/conky-studio/releases/tag/v0.1.0
