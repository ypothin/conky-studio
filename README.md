# conky studio

[![CI](https://github.com/ypothin/conky-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/ypothin/conky-studio/actions/workflows/ci.yml)
[![Release](https://github.com/ypothin/conky-studio/actions/workflows/release.yml/badge.svg)](https://github.com/ypothin/conky-studio/actions/workflows/release.yml)
[![Latest release](https://img.shields.io/github/v/release/ypothin/conky-studio?display_name=tag&sort=semver)](https://github.com/ypothin/conky-studio/releases/latest)
[![License: GPL v3](https://img.shields.io/github/license/ypothin/conky-studio)](LICENSE)
[![Rust 1.93+](https://img.shields.io/badge/rust-1.93%2B-orange?logo=rust)](Cargo.toml)

Start, place and design [Conky](https://github.com/brndnmtthws/conky) desktop widgets,
on X11, Wayland and GNOME. Written in Rust, with GTK4 and libadwaita.

![Main window: gallery of themes with previews](docs/screenshots/main-window.png)

## What it does

- **Runs your widgets**: start, stop, place on any screen, below or above the windows,
  and start them at login. Position and opacity change live.
- **Designs new ones** with the mouse: clocks, gauges, graphs, weather, a calendar dial,
  disks and external drives, layers, ready-made looks, undo, and a preview on the desktop.
  Zoom up to 3200 % with a pixel grid to place everything to the pixel, and fold the
  side panels to give the frame the whole window.
- **More than a hundred variables** to insert in a text, with their real values on the
  desktop: system, session, world clock, keyboard, sound, graphics card, disks, network…
- **Frosted glass**: the blurred wallpaper behind a block, as in macOS (GNOME only for now).
- **Imports themes** from zip, tar or 7z archives, installs their fonts, repairs their paths
  and converts the old 1.9 syntax. Nothing runs on import, and the commands a theme
  will run are listed first.
- **Keeps previous versions** of the themes you edit, and exports them to share.
- **One window**: the gallery, the settings of a theme and the editor are pages of the
  same window. Every keyboard shortcut is listed with Ctrl+?.
- Works from the **command line** too, in English and French.

![Theme editor, Layout tab](docs/screenshots/editor-layout.png)

<details>
<summary>More screenshots</summary>

The launch screen, while the themes and their previews load.

![Launch screen](docs/screenshots/launch-screen.png)

The settings of a theme, as a page of the window: preview, display layer, screen, position.

![Settings page of a theme](docs/screenshots/theme-details.png)

Zoomed in to place to the pixel, with the side panels folded.

![Theme editor zoomed in, with the pixel grid](docs/screenshots/editor-zoom.png)

All the keyboard shortcuts (Ctrl+?).

![Keyboard shortcuts window](docs/screenshots/shortcuts.png)

The calendar dial: months and weekdays around the time, the minute and second
markers, small gauges with icons and the hours of the day.

![Calendar dial element](docs/screenshots/calendar-dial.png)

The conky settings of a theme, as a form.

![Theme editor, Settings tab](docs/screenshots/editor-settings.png)

</details>

## Installation

Download the package for your distribution from the
[latest release](https://github.com/ypothin/conky-studio/releases/latest), then:

```bash
sudo dnf install ./conky-studio-*.x86_64.rpm            # Fedora
sudo apt install ./conky-studio_*_amd64.deb             # Debian 13, Ubuntu 24.04, Mint 22 or later
sudo pacman -U conky-studio-*-x86_64.pkg.tar.zst        # Arch Linux
```

To build it yourself, see [Installation](https://github.com/ypothin/conky-studio/wiki/Installation) in the wiki.

## First steps

1. Open **conky studio** and click **New theme**, or import one from its menu.
2. Change what you like in the editor, with **Preview** on to see it on the desktop.
3. Save, go back, and turn on the switch of the theme.

Press **Ctrl+?** to see every keyboard shortcut.

Or from a terminal:

```bash
conky-studio new "My theme" --template sidebar
conky-studio start "My theme"
conky-studio autostart enable
```

## Documentation

The [wiki](https://github.com/ypothin/conky-studio/wiki) has the user guide:
[getting started](https://github.com/ypothin/conky-studio/wiki/Getting-started),
[theme editor](https://github.com/ypothin/conky-studio/wiki/Theme-editor),
[frosted glass](https://github.com/ypothin/conky-studio/wiki/Frosted-glass),
[variables](https://github.com/ypothin/conky-studio/wiki/Variables),
[importing themes](https://github.com/ypothin/conky-studio/wiki/Importing-themes),
[command line](https://github.com/ypothin/conky-studio/wiki/Command-line),
[autostart](https://github.com/ypothin/conky-studio/wiki/Autostart) and
[troubleshooting](https://github.com/ypothin/conky-studio/wiki/Troubleshooting).

## Supported desktops

| Environment | Method |
|---|---|
| X11 sessions (Xfce, Cinnamon, MATE, i3…) | X11 window |
| KDE, Hyprland, Sway, niri, COSMIC… | Wayland layer-shell |
| GNOME on Wayland | XWayland window, below or above the others |

Starting a theme never modifies it: conky studio loads it through a small temporary file that
sets its place and its layer.

## Contributing

Bug reports and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md) for the
structure of the code, the checks, the packages and the translations. What changed in each
version is in the [CHANGELOG](CHANGELOG.md).

## License

[GPL-3.0-or-later](LICENSE)
