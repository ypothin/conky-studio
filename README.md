# conky-studio

Gestionnaire de thèmes [Conky](https://github.com/brndnmtthws/conky) moderne, écrit en Rust,
qui vise à fonctionner sur un maximum d'environnements : X11, Wayland (layer-shell) et GNOME.

## Structure

```
crates/
├── core/   bibliothèque : thèmes, détection du backend, processus conky
└── cli/    binaire `conky-studio`
```

## Backends

| Environnement | Méthode |
|---|---|
| Sessions X11 (Xfce, Cinnamon, MATE, i3…) | `out_to_x` |
| KDE, Hyprland, Sway, niri, COSMIC… | `out_to_wayland` (layer-shell) |
| GNOME Wayland | XWayland, fenêtre `normal` + hints (extension GNOME Shell prévue) |

Les thèmes ne sont jamais modifiés : au lancement, conky-studio génère un petit wrapper Lua
dans `$XDG_RUNTIME_DIR/conky-studio/` qui charge le thème (`dofile`) puis ajuste
`conky.config` pour le backend détecté. Les configs à l'ancienne syntaxe (1.9) sont lancées telles quelles.

## Prérequis (Fedora)

```bash
sudo dnf install conky rust cargo
```

## Utilisation

```bash
cargo run -- detect          # environnement et backend détectés
cargo run -- list            # thèmes installés (● = lancé)
cargo run -- start gotham    # lance un thème (nom, morceau de nom ou chemin)
cargo run -- start gotham --layer above   # toujours visible au-dessus des fenêtres
cargo run -- start gotham --screen 1      # sur le 2ᵉ écran (ordre de `xrandr --listmonitors`)
cargo run -- status          # conky en cours
cargo run -- stop gotham     # arrête un thème
cargo run -- stop --all      # arrête tous les conky
```

Sous GNOME, la couche `desktop` (par défaut) range le widget sous toutes les fenêtres :
il n'est visible que sur un bureau dégagé. Utilise `--layer above` pour le garder visible.

Les journaux de conky sont dans `$XDG_RUNTIME_DIR/conky-studio/*.log`.

## Feuille de route

1. ~~Core + CLI : découverte, détection du backend, start/stop~~
2. Édition des configs (position, transparence, taille) avec `full_moon`
3. Interface GTK4 / libadwaita
4. Démarrage automatique (service `systemd --user`)
5. Extension GNOME Shell
6. Convertisseur 1.9 → 1.10, multi-écran, éditeur visuel de position
