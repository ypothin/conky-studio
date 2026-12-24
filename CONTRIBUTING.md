# Contributing

Thank you for your help. Bug reports, translations and code are all welcome.

- **A bug or an idea**: [open an issue](https://github.com/ypothin/conky-studio/issues). The
  [troubleshooting page](https://github.com/ypothin/conky-studio/wiki/Troubleshooting#report-a-bug)
  lists what to include.
- **A change**: open a pull request on `master`. For a large one, open an issue first, so we
  can agree on the approach.

The code, its comments and the commit messages are in English.

## Build and run

You need Rust 1.93, GTK 4.10, libadwaita 1.5 and GtkSourceView 5.4, or later.

```bash
# Fedora
sudo dnf install conky rust cargo gettext gtk4-devel libadwaita-devel gtksourceview5-devel wayland-devel
# Debian, Ubuntu (Rust with https://rustup.rs)
sudo apt install conky-all build-essential pkg-config gettext libgtk-4-dev libadwaita-1-dev \
     libgtksourceview-5-dev libwayland-dev

cargo run -p conky-studio-gui       # graphical interface
cargo run -p conky-studio -- list   # command line
./install.sh                        # installs into ~/.local
```

## Before a pull request

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
./po/update.sh                      # if you changed a text of the interface
```

GitHub runs the same checks, with the minimum Rust version too. They must pass, and the
maintainer must approve the pull request before it is merged.

Tests that need a display are skipped by default. To run them:
`cargo test -p conky-studio-gui -- --ignored`.

For a change that users will notice, add a line under `[Unreleased]` in
[CHANGELOG.md](CHANGELOG.md).

## Structure

```
crates/
├── core/   library: everything that does not need GTK
├── cli/    `conky-studio`, the command line
└── gui/    `conky-studio-gui`, the interface
data/
└── layout.lua   draws the layouts in conky
```

| In `core` | What it does |
|---|---|
| `theme`, `import`, `convert`, `history` | Find, import, convert and keep the themes |
| `backend`, `process`, `manager`, `autostart` | Choose the display method, run conky |
| `blocks/` | The catalog of elements, one file per family |
| `layout/` | The layouts: model, geometry, editing operations, Lua script |
| `text_import/` | Turns a `conky.text` into elements |
| `glass/` | The blurred wallpaper |

Some rules keep it easy to change:

- **No circular dependency** between the modules of `core`. `tests/modules.rs` checks it.
- **The logic goes in `core`**, where it can be tested. The interface passes on clicks and
  shows the result.
- **Every layout is drawn twice**: by `data/layout.lua` in conky, and by
  `crates/gui/src/layout_view/render/` in the editor. Change both. A test
  (`layout_view/parity.rs`) draws with each and compares the images.

### How a theme is started

Starting a theme does not modify it. conky studio writes a small Lua file in
`$XDG_RUNTIME_DIR/conky-studio/`, which loads the theme and then adjusts `conky.config` for the
display method: `out_to_x` on X11, `out_to_wayland` with layer-shell, XWayland on GNOME. The
settings of a theme are read without running its code.

### Add a desktop to the frosted glass

Write one more `Source` in `crates/core/src/glass/wallpaper.rs`.

## Translations

The texts in the code are in English. To add a language:

1. Add its code to `po/LINGUAS`.
2. Run `./po/update.sh`.
3. Translate `po/<code>.po`, with Poedit or GNOME Translation Editor for instance.
4. Run `./install.sh`, then `LANGUAGE=<code> conky-studio-gui` to try it.

Every new source file must be listed in `po/POTFILES`, except `lib.rs` and `i18n.rs`.

## Packages

Build each package on the distribution it is for.

```bash
# Fedora: packages in target/rpm/
sudo dnf install rpm-build gtk4-devel libadwaita-devel gtksourceview5-devel wayland-devel gettext desktop-file-utils
./packaging/build-rpm.sh

# Debian 13, Ubuntu 24.04 or later: package in target/debian/
cargo install cargo-deb
./packaging/build-deb.sh

# Arch Linux: package in target/arch/
sudo pacman -S --needed base-devel cargo gettext
./packaging/build-arch.sh
```

The RPM is built offline, from an archive of the crates. Its source package can be sent to COPR:
`./packaging/build-rpm.sh --source` builds it alone, and `.copr/Makefile` does so on COPR.

## Releases

For the maintainer:

1. Set the version in `Cargo.toml`, `packaging/conky-studio.spec` and `packaging/arch/PKGBUILD`,
   add an entry to the `%changelog` of the spec, and date the section of `CHANGELOG.md`.
2. Commit, push, and wait for the checks to pass.
3. Push the tag: `git tag v1.2.3 && git push origin v1.2.3`.

The tag runs the `Release` workflow, which builds the three packages and publishes them. To try
it without publishing, run the workflow by hand (Actions → Release → Run workflow): the packages
are kept as workflow artifacts.

After the release, the workflow also updates the AUR and COPR, if these secrets exist
(Settings → Secrets and variables → Actions):

- `AUR_SSH_KEY`: private key of an AUR account that maintains `conky-studio`. The files come
  from `./packaging/build-aur.sh`.
- `COPR_WEBHOOK`: address of the custom webhook of the COPR project, ending with
  `/conky-studio/`. The package there has the source type SCM, the address of this repository and
  the method `make srpm`.

## Screenshots

Development builds can capture their own windows. Use a throwaway HOME with sample themes, so
that nothing personal shows up:

```bash
export HOME=/tmp/shots-home
target/debug/conky-studio new Sidebar -t sidebar
gtk4-broadwayd :7 &
GDK_BACKEND=broadway BROADWAY_DISPLAY=:7 ADW_DEBUG_COLOR_SCHEME=prefer-dark \
CONKY_STUDIO_SCREENSHOTS=docs/screenshots dbus-run-session -- target/debug/conky-studio-gui
```

This saves the launch screen, the main window, the keyboard shortcuts, the page of the
"Sidebar" theme and its editor (zoomed in, panels folded), then quits. If the broadway captures
come out a step late (an empty first one), use a headless mutter instead:
`mutter --headless --wayland --virtual-monitor 1024x768` inside the same `dbus-run-session`. `CONKY_STUDIO_SCREENSHOTS_THEME` chooses another theme.
