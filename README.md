# conky studio

Gestionnaire de thèmes [Conky](https://github.com/brndnmtthws/conky) moderne, écrit en Rust,
qui vise à fonctionner sur un maximum d'environnements : X11, Wayland (layer-shell) et GNOME.

## Structure

```
crates/
├── core/   bibliothèque : thèmes, backends, processus, réglages, autostart
├── cli/    binaire `conky-studio` (ligne de commande)
└── gui/    binaire `conky-studio-gui` (GTK4 / libadwaita)
```

## Backends

| Environnement | Méthode |
|---|---|
| Sessions X11 (Xfce, Cinnamon, MATE, i3…) | `out_to_x` |
| KDE, Hyprland, Sway, niri, COSMIC… | `out_to_wayland` (layer-shell) |
| GNOME Wayland | XWayland : fenêtre `normal` + hints sur le bureau, `utility` au premier plan (transparente aux clics) |

Les thèmes ne sont jamais modifiés : au lancement, conky-studio génère un petit wrapper Lua
dans `$XDG_RUNTIME_DIR/conky-studio/` qui charge le thème (`dofile`) puis ajuste
`conky.config` pour le backend détecté. Les configs à l'ancienne syntaxe (1.9) sont lancées telles quelles.

## Prérequis (Fedora)

```bash
sudo dnf install conky rust cargo
```

Versions minimales : Rust 1.93 (compilation), GTK 4.10, libadwaita 1.5 et
GtkSourceView 5.4 (interface graphique). Elles sont présentes sur Fedora 40 et
suivantes, Debian 13, Ubuntu 24.04 et suivantes, Linux Mint 22, Arch et
openSUSE Tumbleweed (sur Debian et Ubuntu, Rust s'installe avec rustup).

## Installation

```bash
sudo dnf install conky rust cargo gtk4-devel libadwaita-devel
./install.sh                 # binaires dans ~/.local/bin, entrée du menu Applications + icône
./install.sh --uninstall     # désinstalle (garde réglages et démarrage automatique)
```

`PREFIX=/autre/chemin ./install.sh` change le dossier d'installation (par défaut `~/.local`).

### Paquet RPM (Fedora)

```bash
sudo dnf install rpm-build gtk4-devel libadwaita-devel gtksourceview5-devel wayland-devel gettext desktop-file-utils
./packaging/build-rpm.sh     # paquets dans target/rpm/RPMS et target/rpm/SRPMS
sudo dnf install target/rpm/RPMS/x86_64/conky-studio-*.rpm
```

La compilation se fait hors ligne : les crates sont fournies dans une archive « vendor »
à côté des sources. Le paquet source (`.src.rpm`) peut être envoyé tel quel sur COPR.

### Paquet Debian / Ubuntu (.deb)

À construire **sur** Debian 13+ ou Ubuntu 24.04+ (le paquet dépend des bibliothèques
de la machine qui le construit) :

```bash
sudo apt install build-essential pkg-config gettext libgtk-4-dev libadwaita-1-dev \
     libgtksourceview-5-dev libwayland-dev
# Rust ≥ 1.93 avec rustup (https://rustup.rs), puis :
cargo install cargo-deb
./packaging/build-deb.sh     # paquet dans target/debian/
sudo apt install ./target/debian/conky-studio_*.deb
```

### Paquet Arch Linux

```bash
sudo pacman -S --needed base-devel cargo gettext
./packaging/build-arch.sh    # paquet dans target/arch/
sudo pacman -U target/arch/conky-studio-*.pkg.tar.zst
```

`packaging/arch/PKGBUILD` sert aussi pour l'AUR, une fois `url` et `source`
remplis avec l'adresse du dépôt publié.

## Interface graphique

```bash
sudo dnf install gtk4-devel libadwaita-devel   # dépendances de compilation
cargo run -p conky-studio-gui
```

Pour chaque thème : interrupteur lancer/arrêter, couche d'affichage, écran, et accès
rapide à la config, au dossier et au journal. L'état est resynchronisé toutes les 2 s
avec les processus (un conky lancé ou arrêté depuis la CLI apparaît dans l'interface).
Le démarrage automatique s'active d'un clic (il utilise le programme `conky-studio`).

## Utilisation

```bash
cargo run -- detect                       # environnement et backend détectés
cargo run -- list                         # thèmes installés (● lancé, ↻ relancé par restore)
cargo run -- start gotham                 # lance un thème avec ses réglages mémorisés
cargo run -- start gotham --layer above   # … en le gardant au-dessus des fenêtres
cargo run -- start gotham --screen 1      # … sur le 2ᵉ écran (ordre de `xrandr --listmonitors`)
cargo run -- set gotham                   # affiche les réglages d'un thème
cargo run -- set gotham --layer desktop   # modifie les réglages (relance s'il tourne)
cargo run -- set gotham --align top-right --gap-x 40 --opacity 60   # position, décalage, fond
cargo run -- set gotham --reset-placement # revient à la position et au fond du thème
cargo run -- status                       # conky en cours
cargo run -- stop gotham                  # arrête un thème et le retire de restore
cargo run -- stop --all                   # arrête tous les conky
cargo run -- restore                      # relance tous les widgets actifs
```

Les réglages de chaque widget (couche, écran, position, décalages, opacité du fond, mode brut, présence dans `restore`) sont
mémorisés dans `~/.config/conky-studio/settings.toml`. Une option non précisée garde sa
valeur mémorisée ; `--any-screen` et `--no-raw` annulent `--screen` et `--raw`.

Sous GNOME, la couche `desktop` (par défaut) range le widget sous toutes les fenêtres :
il n'est visible que sur un bureau dégagé. Utilise `--layer above` pour le garder visible.

Position, décalages et opacité sont **appliqués à chaud** : conky-studio réécrit le
wrapper et conky recharge sa config sans redémarrer. Les valeurs d'origine du thème sont
lues sans exécuter son code (analyse syntaxique avec `full_moon`).

## Import de thèmes

```bash
conky-studio import ~/Téléchargements/Gotham.zip           # zip, tar(.gz/.bz2/.xz), 7z, dossier ou config
conky-studio import ~/Téléchargements/Gotham.7z --fonts    # installe aussi ses polices
conky-studio remove Gotham                                 # supprime un thème importé
```

Dans l'interface : bouton « + », glisser-déposer sur la fenêtre, ou menu « Importer un dossier ».
Les polices fournies dans un `.zip` à l'intérieur du thème sont extraites ; la fiche d'un
thème signale ses polices non installées (« Installer »).

Les chemins écrits pour l'installation de l'auteur (`~/.config/conky/<thème>/…`,
`~/.conky/…`, `~/conky/…`) sont redirigés vers le dossier du thème quand le fichier y
existe ; pour un thème déjà importé, la fiche propose « Réparer » (copie `.bak`). Les
modèles à remplir par un script (`#{{ CPU }}`…) ne sont pas listés comme thèmes.
Les thèmes sont installés dans `~/.local/share/conky-studio/themes/`, leurs polices dans
`~/.local/share/fonts/conky-studio/`.

Les archives sont traitées comme non fiables : chemins `..`/absolus refusés, liens symboliques
ignorés, tailles plafonnées (bombes de décompression), droits réduits, extraction dans un dossier
temporaire. Rien n'est exécuté à l'import, et le bilan signale les commandes que le thème lancera
(`${exec}`, `lua_load`, `os.execute`, scripts…).

## Versions et export

```bash
conky-studio history Gotham                    # versions enregistrées
conky-studio history Gotham --restore 1765...  # revient à une version
conky-studio export Gotham ~/gotham.zip        # archive à partager (sans les .bak)
```

Chaque enregistrement dans l'éditeur garde la version précédente (config et
disposition) dans `~/.local/share/conky-studio/history/` ; les 30 dernières sont
conservées. Revenir à une version garde d'abord l'état actuel, et relance le widget
s'il tourne. Dans l'interface : lignes « Versions » et bouton d'export de la fiche du thème.

## Conversion des thèmes 1.9

```bash
conky-studio convert Gotham                 # convertit sur place (sauvegarde *.conky19.bak)
conky-studio convert Gotham -o gotham.conf  # écrit le résultat ailleurs
```

Dans l'interface : bouton « Convertir » sur les thèmes à l'ancienne syntaxe, ou
« Convertir et éditer ». Les règles
suivent le script `convert.lua` de conky (types des réglages, couleurs, tailles éclatées,
`xftfont` → `font`, commentaires conservés) ; le résultat est vérifié avant écriture et un
widget lancé est relancé avec la version convertie, qui profite alors de tous les réglages.

## Éditeur de thème

Bouton « Éditer » sur chaque thème Lua (les thèmes 1.9 se convertissent d'abord).
Bouton 📄 « Nouveau thème » : un nom et un modèle (vide, barre latérale, cartes, jauges),
puis ouverture dans l'éditeur (`conky-studio new "Mon thème" --template cards`).

- **Réglages** : formulaire (rafraîchissement, taille et marges, bordures et effets,
  polices, couleurs). Chaque valeur est réécrite à sa place dans le fichier, commentaires
  et mise en forme conservés ; ↺ revient à la valeur par défaut de conky.
- **Code** : GtkSourceView, coloration des variables `${…}` (commandes `${exec…}` en
  rouge), autocomplétion des variables et réglages conky, numéros de ligne.
- **Aperçu en direct** : le widget tourne sur une copie de travail et suit chaque
  modification ; le thème n'est écrit qu'à l'enregistrement (Ctrl+S). Erreurs de syntaxe
  et de conky affichées dans une bannière (« Aller à la ligne », « Relancer »).
- Thème en lecture seule (`/etc/conky`…) : « Créer une copie modifiable ».
- **Disposition** : le cadre du widget à l'échelle, où l'on place à la souris des
  **blocs** (cadres avec fond, bordure, coins arrondis) contenant des **éléments**
  (horloge, système, processeur, cœurs, mémoire, disque, réseau, batterie, processus,
  titre, séparateur), détectés pour la machine (interface réseau, disques, batterie,
  capteur), et **jauges circulaires** (cercle, 270°, demi-cercle, anneau intérieur
  optionnel). Opacité du fond et de la bordure de chaque bloc. Tailles en fractions
  façon Tailwind : cadre en 1/4 … plein de la zone utilisable de l'écran (sans la barre
  du haut ; « Plein écran » place aussi le widget dans son coin haut-gauche),
  bloc en fraction du cadre, élément en fraction de son bloc. Réduire le cadre ramène
  les blocs et leurs éléments dedans, avec un avertissement.
  Éléments libres : **texte libre** (variables conky, `${iface}` pour l'interface réseau
  de la route par défaut), **barre ou graphique** de n'importe quelle variable, **image** PNG.
  **Styles** : barres plates, arrondies, en dégradé ou LED ; graphiques en aire, courbe
  lissée, ligne ou colonnes ; jauges pleines, en dégradé ou segmentées ; halo, reflet
  brillant, couleur selon le niveau (seuils d'attention et d'alerte). **Effets** de bloc
  brillant ou verre. **Ambiances** en un clic (élément, bloc ou toute la disposition) :
  Bleu GNOME, Océan, Coucher de soleil, Menthe, Néon, Monochrome, Verre sombre, Verre
  clair, Aqua. Ctrl+Z / Ctrl+Maj+Z annulent et rétablissent.
- **Conversion d'un thème existant** : « Convertir en éléments » transforme le
  `conky.text` en éléments placés comme conky le ferait (police, couleur, `offset`,
  `voffset`, `goto`, `alignr`, conditions, commentaires, mesures réelles des polices) ;
  variables et scripts continuent de marcher, les interfaces réseau écrites en dur
  deviennent `${iface}`, le dessin Lua du thème (anneaux…) passe sous les éléments et
  au-dessus des images. La config d'origine est gardée en `.text.bak`.
  La disposition est enregistrée dans `<config>.layout.toml` et dessinée par un script
  Lua/cairo généré (`<config>.layout.lua`, branché via `lua_load` et
  `lua_draw_hook_post` ; un hook existant du thème continue d'être appelé).

Les scripts Lua des thèmes reçoivent le module `cairo_xlib` (chargé avant eux), dont les
anciens scripts d'anneaux ont besoin avec conky ≥ 1.22.

Prérequis de compilation : `sudo dnf install gtksourceview5-devel`.

## Aperçus

Chaque thème affiche une miniature ; un clic l'ouvre en grand dans la visionneuse d'images.
L'image vient du thème s'il en fournit une (`<config>.png`, `preview.*`, `screenshot.*`…),
sinon d'une capture du widget : automatique quand il tourne, ou à la demande (bouton
« Générer l'aperçu », qui le lance quelques secondes). Captures rangées dans
`~/.cache/conky-studio/previews`.

```bash
conky-studio preview Gotham                # affiche ou génère l'aperçu
conky-studio preview Gotham --regenerate   # refait la capture
```

## Traductions

Les textes du code sont en anglais ; la langue suit celle de la session (`LANG`,
`LANGUAGE`). Langues : anglais (textes d'origine) et français (`po/fr.po`).

```bash
./po/update.sh                         # réextrait les textes et met à jour po/*.po
LANGUAGE=en conky-studio-gui           # forcer l'anglais pour essayer
```

Pour ajouter une langue : ajouter son code à `po/LINGUAS`, lancer `./po/update.sh`,
traduire `po/<code>.po` (avec Poedit, GNOME Translation Editor…), puis `./install.sh`.

## Démarrage automatique

```bash
cargo install --path crates/cli --root ~/.local   # installe ~/.local/bin/conky-studio
conky-studio autostart enable    # relance `restore` à chaque ouverture de session
conky-studio autostart status
conky-studio autostart disable
```

La méthode est choisie automatiquement (forçable avec `--method`) :

| Méthode | Environnements | Fichier |
|---|---|---|
| `systemd` | GNOME, KDE, toute session avec `graphical-session.target` | `~/.config/systemd/user/conky-studio.service` |
| `xdg` | Xfce, MATE, Cinnamon, LXQt, i3/Openbox avec `dex`… | `~/.config/autostart/conky-studio.desktop` |

Avec systemd, le service est de type `oneshot` + `RemainAfterExit` : les conky restent
dans le groupe du service et sont arrêtés proprement à la fermeture de session.

Les journaux de conky sont dans `$XDG_RUNTIME_DIR/conky-studio/*.log`.

## Feuille de route

1. ~~Core + CLI : découverte, détection du backend, start/stop~~
   - ~~Réglages persistants par widget, `set` et `restore`~~
2. ~~Position, décalages et transparence (appliqués à chaud)~~ — reste : enregistrer dans le thème lui-même
3. ~~Interface GTK4 / libadwaita~~ (première version)
4. ~~Démarrage automatique (service `systemd --user` ou XDG autostart)~~
5. ~~Extension GNOME Shell~~ : inutile, la transparence aux clics passe par le type `utility`
6. ~~Convertisseur 1.9 → 1.10~~, ~~placement à la souris~~ ; glisser d'un écran à l'autre
7. ~~Éditeur de thème~~ : réglages, code, disposition, styles, conversion des thèmes existants
8. ~~Historique des versions et export~~, ~~paquets RPM, .deb et Arch~~ — reste : publication (COPR, AUR, OBS)
