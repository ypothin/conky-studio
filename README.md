# conky studio

[![CI](https://github.com/ypothin/conky-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/ypothin/conky-studio/actions/workflows/ci.yml)
[![Release](https://github.com/ypothin/conky-studio/actions/workflows/release.yml/badge.svg)](https://github.com/ypothin/conky-studio/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/ypothin/conky-studio?display_name=tag&sort=semver)](https://github.com/ypothin/conky-studio/releases/latest)
[![License: GPL v3](https://img.shields.io/github/license/ypothin/conky-studio)](LICENSE)
[![Rust 1.93+](https://img.shields.io/badge/rust-1.93%2B-orange?logo=rust)](Cargo.toml)

A modern [Conky](https://github.com/brndnmtthws/conky) theme manager, written in Rust,
that aims to work in as many environments as possible: X11, Wayland (layer-shell) and GNOME.

## Screenshots

The gallery of themes, with a preview of each:

![Main window: gallery of themes with previews](docs/screenshots/main-window.png)

The settings of a theme: preview, display layer, screen, position:

![Settings dialog of a theme](docs/screenshots/theme-details.png)

The layout editor: the layers on the left, blocks and elements placed freely, and the properties of the selection:

![Theme editor, Layout tab](docs/screenshots/editor-layout.png)

The theme settings, as a form:

![Theme editor, Settings tab](docs/screenshots/editor-settings.png)

What changed in each version: [CHANGELOG.md](CHANGELOG.md).

## Structure

```
crates/
├── core/   library: themes, backends, processes, settings, autostart
├── cli/    `conky-studio` binary (command line)
└── gui/    `conky-studio-gui` binary (GTK4 / libadwaita)
```

## Backends

| Environment | Method |
|---|---|
| X11 sessions (Xfce, Cinnamon, MATE, i3…) | `out_to_x` |
| KDE, Hyprland, Sway, niri, COSMIC… | `out_to_wayland` (layer-shell) |
| GNOME Wayland | XWayland: `normal` window + desktop hints, `utility` in the foreground (click-through) |

Themes are never modified: at launch, conky-studio generates a small Lua wrapper
in `$XDG_RUNTIME_DIR/conky-studio/` that loads the theme (`dofile`) and then adjusts
`conky.config` for the detected backend. Configs in the old syntax (1.9) are started as is.

## Requirements (Fedora)

```bash
sudo dnf install conky rust cargo
```

The weather element also needs `curl` (installed on most systems) and an
Internet connection: it asks [Open-Meteo](https://open-meteo.com) for the
weather of the chosen city every 30 minutes; the city name is sent once to
its geocoding service, unless you give coordinates.

Minimum versions: Rust 1.93 (build), GTK 4.10, libadwaita 1.5 and
GtkSourceView 5.4 (graphical interface). They are available on Fedora 40 and
later, Debian 13, Ubuntu 24.04 and later, Linux Mint 22, Arch and
openSUSE Tumbleweed (on Debian and Ubuntu, install Rust with rustup).

## Installation

```bash
sudo dnf install conky rust cargo gtk4-devel libadwaita-devel
./install.sh                 # binaries in ~/.local/bin, Applications menu entry + icon
./install.sh --uninstall     # uninstalls (keeps settings and autostart)
```

`PREFIX=/other/path ./install.sh` changes the installation folder (`~/.local` by default).

### RPM package (Fedora)

```bash
sudo dnf install rpm-build gtk4-devel libadwaita-devel gtksourceview5-devel wayland-devel gettext desktop-file-utils
./packaging/build-rpm.sh     # packages in target/rpm/RPMS and target/rpm/SRPMS
sudo dnf install target/rpm/RPMS/x86_64/conky-studio-*.rpm
```

The build runs offline: the crates are shipped in a "vendor" archive
next to the sources. The source package (`.src.rpm`) can be sent to COPR as is.

### Debian / Ubuntu package (.deb)

Build it **on** Debian 13+ or Ubuntu 24.04+ (the package depends on the libraries
of the machine that builds it):

```bash
sudo apt install build-essential pkg-config gettext libgtk-4-dev libadwaita-1-dev \
     libgtksourceview-5-dev libwayland-dev
# Rust ≥ 1.93 with rustup (https://rustup.rs), then:
cargo install cargo-deb
./packaging/build-deb.sh     # package in target/debian/
sudo apt install ./target/debian/conky-studio_*.deb
```

### Arch Linux package

```bash
sudo pacman -S --needed base-devel cargo gettext
./packaging/build-arch.sh    # package in target/arch/
sudo pacman -U target/arch/conky-studio-*.pkg.tar.zst
```

### Releases

Pushing a tag such as `v0.1.0` (the same version as in `Cargo.toml`,
`packaging/conky-studio.spec` and `packaging/arch/PKGBUILD`) runs the
`Release` workflow: it builds the `.deb` (Ubuntu 24.04), the RPM (Fedora) and the
Arch package, and publishes them in a GitHub release. To try the packaging
without publishing anything, run the workflow by hand (Actions → Release →
Run workflow): the packages are kept as workflow artifacts.

```bash
git tag v0.1.0 && git push origin v0.1.0
```

`packaging/arch/PKGBUILD` can also be used for the AUR, once `url` and `source`
are filled in with the address of the published repository.

## Graphical interface

```bash
sudo dnf install gtk4-devel libadwaita-devel   # build dependencies
cargo run -p conky-studio-gui
```

The themes are shown as a gallery of cards: a large preview, the name, its
origin (system or personal), a start/stop switch, and buttons to edit the
theme or open its settings (display layer, screen, position, opacity,
preview, repairs, versions, and quick access to the config, the folder and
the log). "New theme" creates one from a template; its menu imports an
archive, a config or a folder. The state is synced with the processes every 2 s
(a conky started or stopped from the CLI shows up in the interface).
Autostart is enabled in one click (it uses the `conky-studio` program).

## Usage

```bash
cargo run -- detect                       # detected environment and backend
cargo run -- list                         # installed themes (● running, ↻ restarted by restore)
cargo run -- start gotham                 # starts a theme with its saved settings
cargo run -- start gotham --layer above   # … keeping it above the windows
cargo run -- start gotham --screen 1      # … on the 2nd screen (order of `xrandr --listmonitors`)
cargo run -- set gotham                   # shows a theme's settings
cargo run -- set gotham --layer desktop   # changes the settings (restarts it if running)
cargo run -- set gotham --align top-right --gap-x 40 --opacity 60   # position, gap, background
cargo run -- set gotham --reset-placement # back to the theme's position and background
cargo run -- status                       # running conky instances
cargo run -- stop gotham                  # stops a theme and removes it from restore
cargo run -- stop --all                   # stops every conky
cargo run -- restore                      # restarts every enabled widget
```

The settings of each widget (layer, screen, position, gaps, background opacity, raw mode,
inclusion in `restore`) are saved in `~/.config/conky-studio/settings.toml`. An option that
is not given keeps its saved value; `--any-screen` and `--no-raw` cancel `--screen` and `--raw`.

On GNOME, the `desktop` layer (the default) puts the widget below every window:
it is only visible on a clear desktop. Use `--layer above` to keep it visible.

Position, gaps and opacity are **applied live**: conky-studio rewrites the
wrapper and conky reloads its config without restarting. The theme's original values are
read without running its code (parsed with `full_moon`).

## Importing themes

```bash
conky-studio import ~/Downloads/Gotham.zip           # zip, tar(.gz/.bz2/.xz), 7z, folder or config
conky-studio import ~/Downloads/Gotham.7z --fonts    # also installs its fonts
conky-studio remove Gotham                           # removes an imported theme
```

In the interface: the "+" button, drag and drop onto the window, or the "Import a theme folder…" menu.
Fonts shipped in a `.zip` inside the theme are extracted; a theme's card
lists its fonts that are not installed ("Install").

Paths written for the author's installation (`~/.config/conky/<theme>/…`,
`~/.conky/…`, `~/conky/…`) are redirected to the theme folder when the file exists
there; for a theme already imported, the card offers "Repair" (`.bak` copy). Templates
meant to be filled by a script (`#{{ CPU }}`…) are not listed as themes.
Themes are installed in `~/.local/share/conky-studio/themes/`, their fonts in
`~/.local/share/fonts/conky-studio/`.

Archives are treated as untrusted: `..`/absolute paths refused, symbolic links
skipped, sizes capped (decompression bombs), permissions reduced, extraction into a temporary
folder. Nothing is run on import, and the summary lists the commands the theme will run
(`${exec}`, `lua_load`, `os.execute`, scripts…).

## Versions and export

```bash
conky-studio history Gotham                    # saved versions
conky-studio history Gotham --restore 1765...  # goes back to a version
conky-studio export Gotham ~/gotham.zip        # archive to share (without the .bak files)
```

Each save in the editor keeps the previous version (config and
layout) in `~/.local/share/conky-studio/history/`; the last 30 are
kept. Going back to a version first keeps the current state, and restarts the widget
if it is running. In the interface: the "Versions" row and the export button on the theme's card.

The archive holds the whole folder of the theme. If the config is in a folder
shared with other files (`~/.config/conky`, the home folder, Downloads…), only the
config and its layout are exported. To export scripts and images too, give the theme a folder of its own.

## Converting 1.9 themes

```bash
conky-studio convert Gotham                 # converts in place (backup *.conky19.bak)
conky-studio convert Gotham -o gotham.conf  # writes the result elsewhere
```

In the interface: the "Convert" button on themes in the old syntax, or
"Convert and edit". The rules
follow conky's `convert.lua` script (setting types, colours, split sizes,
`xftfont` → `font`, comments kept); the result is checked before it is written, and a
running widget is restarted with the converted version, which then benefits from every setting.

## Theme editor

"Edit" button on each Lua theme (1.9 themes are converted first).
📄 "New theme" button: a name and a template (empty, sidebar, cards, gauges),
then opened in the editor (`conky-studio new "My theme" --template cards`).

The editor opens in the main window (a click on the image of a theme is
enough), on the Layout tab; the back button returns to the gallery.

- **Settings**: a form (refresh rate, size and margins, borders and effects,
  fonts, colours). Each value is rewritten in place in the file, comments
  and formatting kept; ↺ goes back to conky's default value.
- **Code**: GtkSourceView, highlighting of `${…}` variables (`${exec…}` commands in
  red), autocompletion of conky variables and settings, line numbers.
- **Preview on the desktop**: nothing is started while you design. The
  **Preview** on/off switch shows the theme with conky, on its own layer
  and position, and the widget follows each change until you turn it off
  (the theme's own widget is paused meanwhile). The theme is only written
  on save (Ctrl+S). Syntax and conky errors are shown in a banner ("Go to
  the line", "Restart"). Ctrl+P does the same as the switch.
- **Variables**: the {x} button next to each text of an element, and on
  the Code tab, lists what can be shown, by category and with a search:
  system (operating system, distribution, kernel, computer name, uptime…),
  user and session (user name, full name, desktop, session type, shell,
  language), date and time, processor (model, cores, frequency,
  temperature…), memory, each disk, network (address, speeds, Wi-Fi) and
  battery. What conky has no variable for is read with a short command
  (`${execi …}`), run once an hour or every 30 seconds. The editor preview
  shows sample values, never those of the machine.
- Read-only theme (`/etc/conky`…): "Create an editable copy".
- **Layout**: on the left, the **palette** of elements (search, click to
  add to the selected block, or drag onto the frame to drop it where you
  want), and the **Layers** tab: the blocks and their elements as a tree, the
  top one first. A click selects, even under another; the eye hides, the
  padlock makes the mouse ignore a layer, a double click (or F2) renames, and
  dragging a row changes the order or moves an element to another block.
  In the middle, the widget frame to scale, where you place with the mouse
  **blocks** (frames with a background, border, rounded corners) containing **elements**
  (clock, **analog clock** with a classic, Roman, modern, minimal or
  **rings** dial, **calendar dial** with the months, weekdays, time, small
  gauges and hours of the day, **weather** with its forecast, system, CPU,
  cores, memory, disk, network, battery, processes, title, separator), detected for the machine (network interface, disks, battery,
  sensor), and **circular gauges** (circle, 270°, half circle, optional inner
  ring). Background and border opacity for each block. Sizes as Tailwind-like
  fractions: the frame from 1/4 … full of the usable screen area (without the top
  bar; "Full screen" also places the widget in its top-left corner),
  a block as a fraction of the frame, an element as a fraction of its block. Shrinking the frame
  brings the blocks and their elements back inside, with a warning.
  Free elements: **free text** (conky variables, `${iface}` for the network interface
  of the default route), **bar or graph** of any variable, PNG **image**.
  **Styles**: flat, rounded, gradient or LED bars; area, smoothed
  curve, line or column graphs; solid, gradient or segmented gauges; glow, glossy
  highlight, colour by level (warning and alert thresholds). Blocks: glossy,
  glass or **neon edge** effects, **gradient background**, soft
  **shadow**. One-click **looks** (element, block or the whole layout):
  GNOME blue, Ocean, Sunset, Mint, Neon, Monochrome, Dark glass, Light
  glass, Aqua, and modern ones with their own font, gradient and shadow:
  Arctic, Midnight purple, Mocha, Cyber, Paper. Ctrl+Z / Ctrl+Shift+Z undo and redo.
  **Resizing**: the corner handle, the + and − keys or the "Size, keeping
  proportions" buttons scale an element with its text, bars and gauges;
  its block grows to fit, and the blocks below move down.
  **Centering**: an element in its block, or a block in the frame,
  horizontally, vertically or both. The center guides (grid button or G)
  show the middle of the frame and of the selected block, and a dragged
  block or element sticks to it.
  **Copy and paste**: Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+D (or the buttons of
  the selection). A pasted element goes right below the selected one, so
  pasting again stacks copies (five separators: five Ctrl+V); the copy can
  go to another block or another theme.
- **Converting an existing theme**: "Convert into elements" turns the
  `conky.text` into elements placed the way conky would (font, colour, `offset`,
  `voffset`, `goto`, `alignr`, conditions, comments, actual font metrics);
  variables and scripts keep working, hard-coded network interfaces
  become `${iface}`, the theme's Lua drawing (rings…) goes below the elements and
  above the images. The original config is kept as `.text.bak`.
  The layout is saved in `<config>.layout.toml` and drawn by a generated
  Lua/cairo script (`<config>.layout.lua`, wired through `lua_load` and
  `lua_draw_hook_post`; an existing hook of the theme is still called).

Themes' Lua scripts get the `cairo_xlib` module (loaded before them), which
old ring scripts need with conky ≥ 1.22.

### Frosted glass

The **Frosted glass** effect of a block shows the blurred wallpaper behind it
(blur, saturation, tint, light on the edge), as in macOS. The looks "Frosted
glass, dark" and "Frosted glass, light" set it in one click.

- conky cannot see the desktop: conky studio reads the wallpaper of GNOME (all
  its placement modes, light and dark images, slideshows, several screens),
  blurs it once for each screen and keeps the images in
  `~/.cache/conky-studio/glass`. conky only draws the part under the block.
- A small process (`conky-studio glass-watch`, started by itself) follows the
  wallpaper, the dark mode, the screens and the position of the widgets. It
  sleeps between two changes and ends with the last widget that needs it.
- The glass shows the wallpaper, not the windows: for a widget above the
  windows, the ones behind it are not seen through the block.
- Without conky studio, on another desktop or without a wallpaper, the block is
  transparent and the theme works as usual. The theme never holds the
  wallpaper, nor a path to it: exporting it is safe. The images of the gallery
  and the README screenshots use a made-up wallpaper.

Another desktop is one more `Source` in `crates/core/src/glass/wallpaper.rs`.

Build requirement: `sudo dnf install gtksourceview5-devel`.

## Previews

Each theme shows an image; a click opens the editor. In the settings dialog, a click opens the image full size.
The image comes from the theme if it ships one (`<config>.png`, `preview.*`, `screenshot.*`…),
otherwise from its layout, drawn with sample values when the theme is made with the
layout editor, or from a capture of the widget: automatic while it runs, or on demand (the
"Generate the preview" button, which starts it for a few seconds). Captures are stored in
`~/.cache/conky-studio/previews`.

```bash
conky-studio preview Gotham                # shows or generates the preview
conky-studio preview Gotham --regenerate   # captures it again
```

## Screenshots for the README

Development builds can capture their own windows, without showing them.
With a throwaway HOME holding sample themes (`conky-studio new … -t sidebar`):

```bash
gtk4-broadwayd :7 &
HOME=/tmp/shots-home GDK_BACKEND=broadway BROADWAY_DISPLAY=:7 ADW_DEBUG_COLOR_SCHEME=prefer-dark \
CONKY_STUDIO_SCREENSHOTS=docs/screenshots dbus-run-session -- target/debug/conky-studio-gui
```

The previews of the themes are first drawn from their layouts with the
editor's sample values (never those of the machine). This then saves the
main window, the settings dialog and the editor of the "Sidebar" theme
(`CONKY_STUDIO_SCREENSHOTS_THEME` to choose another), and quits.

## Translations

The texts in the code are in English; the language follows the session's (`LANG`,
`LANGUAGE`). Languages: English (original texts) and French (`po/fr.po`).

```bash
./po/update.sh                         # extracts the texts again and updates po/*.po
LANGUAGE=fr conky-studio-gui           # force French to try it
```

To add a language: add its code to `po/LINGUAS`, run `./po/update.sh`,
translate `po/<code>.po` (with Poedit, GNOME Translation Editor…), then `./install.sh`.

## Autostart

```bash
cargo install --path crates/cli --root ~/.local   # installs ~/.local/bin/conky-studio
conky-studio autostart enable    # runs `restore` at every login
conky-studio autostart status
conky-studio autostart delay 10  # seconds to wait at login (5 by default, 0 to 120)
conky-studio autostart disable
```

The method is chosen automatically (can be forced with `--method`):

| Method | Environments | File |
|---|---|---|
| `systemd` | GNOME, KDE, any session with `graphical-session.target` | `~/.config/systemd/user/conky-studio.service` |
| `xdg` | Xfce, MATE, Cinnamon, LXQt, i3/Openbox with `dex`… | `~/.config/autostart/conky-studio.desktop` |

With systemd, the service is of type `oneshot` + `RemainAfterExit`: the conky processes stay
in the service's cgroup and are stopped cleanly when the session closes.

The widgets start after a delay, also in the Autostart section of the main window, which
leaves time for the desktop to finish starting.

conky logs are in `$XDG_RUNTIME_DIR/conky-studio/*.log`.

## Roadmap

1. ~~Core + CLI: discovery, backend detection, start/stop~~
   - ~~Persistent per-widget settings, `set` and `restore`~~
2. ~~Position, gaps and transparency (applied live)~~ — left: save them in the theme itself
3. ~~GTK4 / libadwaita interface~~ (first version)
4. ~~Autostart (`systemd --user` service or XDG autostart)~~
5. ~~GNOME Shell extension~~: not needed, click-through works with the `utility` type
6. ~~1.9 → 1.10 converter~~, ~~placement with the mouse~~; dragging from one screen to another
7. ~~Theme editor~~: settings, code, layout, styles, conversion of existing themes
8. ~~Version history and export~~, ~~RPM, .deb and Arch packages~~ — left: publishing (COPR, AUR, OBS)
