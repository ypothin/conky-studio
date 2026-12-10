use std::path::Path;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use conky_studio_core::autostart::{self, Method};
use conky_studio_core::backend::{self, Alignment, Backend, Layer};
use conky_studio_core::convert;
use conky_studio_core::import;
use conky_studio_core::manager::{self, Applied, Launched};
use conky_studio_core::process;
use conky_studio_core::settings::{Settings, WidgetSettings};
use conky_studio_core::{theme, theme_config};

#[derive(Parser)]
#[command(name = "conky-studio", version, about = "Gestionnaire de thèmes Conky")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Affiche l'environnement graphique détecté et le backend choisi
    Detect,
    /// Liste les thèmes installés
    List,
    /// Lance un thème avec ses réglages mémorisés (et l'ajoute à `restore`)
    Start {
        /// Nom, morceau de nom ou chemin du fichier
        theme: String,
        #[command(flatten)]
        opts: WidgetArgs,
    },
    /// Affiche ou modifie les réglages d'un thème (relancé s'il tourne)
    Set {
        /// Nom, morceau de nom ou chemin du fichier
        theme: String,
        #[command(flatten)]
        opts: WidgetArgs,
    },
    /// Arrête un thème (et le retire de `restore`), ou tous avec --all
    Stop {
        #[arg(required_unless_present = "all")]
        theme: Option<String>,
        #[arg(long, conflicts_with = "theme")]
        all: bool,
    },
    /// Relance tous les widgets actifs avec leurs réglages
    Restore,
    /// Importe un thème : archive (zip, tar.gz, tar.xz, tar.bz2, 7z), dossier ou config
    Import {
        /// Fichier ou dossier à importer
        path: std::path::PathBuf,
        /// Installe aussi les polices fournies par le thème
        #[arg(long)]
        fonts: bool,
    },
    /// Convertit une config à l'ancienne syntaxe (1.9) en syntaxe Lua (1.10+)
    Convert {
        /// Nom, morceau de nom ou chemin du fichier
        theme: String,
        /// Écrit le résultat dans ce fichier au lieu de convertir sur place
        #[arg(long, short)]
        output: Option<std::path::PathBuf>,
    },
    /// Supprime un thème importé (arrête ses widgets, efface ses fichiers)
    Remove {
        /// Nom, morceau de nom ou chemin du fichier
        theme: String,
    },
    /// Liste les conky en cours d'exécution
    Status,
    /// Gère le démarrage automatique des widgets à l'ouverture de session
    Autostart {
        #[command(subcommand)]
        action: AutostartCmd,
    },
}

#[derive(Subcommand)]
enum AutostartCmd {
    /// Active le démarrage automatique (lance `restore` à chaque session)
    Enable {
        /// Méthode à utiliser (par défaut : détectée selon la session)
        #[arg(long, value_enum)]
        method: Option<MethodArg>,
    },
    /// Désactive le démarrage automatique (les widgets en cours continuent)
    Disable,
    /// Affiche l'état du démarrage automatique
    Status,
}

#[derive(Clone, Copy, ValueEnum)]
enum MethodArg {
    /// Service utilisateur systemd (GNOME, KDE…)
    Systemd,
    /// Fichier .desktop dans ~/.config/autostart (Xfce, MATE, Cinnamon…)
    Xdg,
}

impl From<MethodArg> for Method {
    fn from(m: MethodArg) -> Self {
        match m {
            MethodArg::Systemd => Method::Systemd,
            MethodArg::Xdg => Method::Xdg,
        }
    }
}

/// Réglages d'un widget passés en ligne de commande. Ce qui n'est pas
/// précisé garde sa valeur mémorisée.
#[derive(Args)]
struct WidgetArgs {
    /// Couche d'affichage du widget
    #[arg(long, value_enum)]
    layer: Option<LayerArg>,
    /// Écran où afficher le widget, numéroté à partir de 0
    /// (même ordre que `xrandr --listmonitors`)
    #[arg(long, value_name = "N", conflicts_with = "any_screen")]
    screen: Option<u32>,
    /// Laisse conky choisir l'écran (oublie --screen)
    #[arg(long)]
    any_screen: bool,
    /// Lance la config telle quelle, sans l'adapter (ignore --layer et --screen)
    #[arg(long, conflicts_with = "no_raw")]
    raw: bool,
    /// Annule --raw
    #[arg(long)]
    no_raw: bool,
    /// Position du widget à l'écran
    #[arg(long, value_enum)]
    align: Option<AlignArg>,
    /// Décalage horizontal depuis le bord, en pixels
    #[arg(long, value_name = "PX", allow_negative_numbers = true)]
    gap_x: Option<i32>,
    /// Décalage vertical depuis le bord, en pixels
    #[arg(long, value_name = "PX", allow_negative_numbers = true)]
    gap_y: Option<i32>,
    /// Opacité du fond, de 0 (transparent) à 100 (opaque) ; le texte reste opaque
    #[arg(long, value_name = "%", value_parser = clap::value_parser!(u8).range(0..=100))]
    opacity: Option<u8>,
    /// Revient à la position et à la transparence du thème
    #[arg(long, conflicts_with_all = ["align", "gap_x", "gap_y", "opacity"])]
    reset_placement: bool,
}

impl WidgetArgs {
    fn is_empty(&self) -> bool {
        self.layer.is_none()
            && self.screen.is_none()
            && !self.any_screen
            && !self.raw
            && !self.no_raw
            && self.align.is_none()
            && self.gap_x.is_none()
            && self.gap_y.is_none()
            && self.opacity.is_none()
            && !self.reset_placement
    }

    fn apply(&self, w: &mut WidgetSettings) {
        if let Some(layer) = self.layer {
            w.layer = layer.into();
        }
        if let Some(screen) = self.screen {
            w.screen = Some(screen);
        }
        if self.any_screen {
            w.screen = None;
        }
        if self.raw {
            w.raw = true;
        }
        if self.no_raw {
            w.raw = false;
        }
        if self.reset_placement {
            w.reset_placement();
        }
        if let Some(align) = self.align {
            w.alignment = Some(align.into());
        }
        if let Some(x) = self.gap_x {
            w.gap_x = Some(x);
        }
        if let Some(y) = self.gap_y {
            w.gap_y = Some(y);
        }
        if let Some(opacity) = self.opacity {
            w.opacity = Some(opacity);
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum AlignArg {
    TopLeft,
    TopMiddle,
    TopRight,
    MiddleLeft,
    Center,
    MiddleRight,
    BottomLeft,
    BottomMiddle,
    BottomRight,
}

impl From<AlignArg> for Alignment {
    fn from(a: AlignArg) -> Self {
        match a {
            AlignArg::TopLeft => Alignment::TopLeft,
            AlignArg::TopMiddle => Alignment::TopMiddle,
            AlignArg::TopRight => Alignment::TopRight,
            AlignArg::MiddleLeft => Alignment::MiddleLeft,
            AlignArg::Center => Alignment::MiddleMiddle,
            AlignArg::MiddleRight => Alignment::MiddleRight,
            AlignArg::BottomLeft => Alignment::BottomLeft,
            AlignArg::BottomMiddle => Alignment::BottomMiddle,
            AlignArg::BottomRight => Alignment::BottomRight,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum LayerArg {
    /// Sous les fenêtres, posé sur le bureau
    Desktop,
    /// Toujours visible au-dessus des fenêtres
    Above,
}

impl From<LayerArg> for Layer {
    fn from(l: LayerArg) -> Self {
        match l {
            LayerArg::Desktop => Layer::Desktop,
            LayerArg::Above => Layer::Above,
        }
    }
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Detect => detect(),
        Cmd::List => list(),
        Cmd::Start { theme, opts } => start(&theme, &opts),
        Cmd::Set { theme, opts } => set(&theme, &opts),
        Cmd::Stop { theme, all } => stop(theme.as_deref(), all),
        Cmd::Restore => restore(),
        Cmd::Import { path, fonts } => import_theme(&path, fonts),
        Cmd::Remove { theme } => remove_theme(&theme),
        Cmd::Convert { theme, output } => convert_theme(&theme, output.as_deref()),
        Cmd::Status => status(),
        Cmd::Autostart { action } => match action {
            AutostartCmd::Enable { method } => autostart_enable(method.map(Into::into)),
            AutostartCmd::Disable => autostart_disable(),
            AutostartCmd::Status => autostart_status(),
        },
    }
}

/// Raccourcit le dossier personnel en `~`.
fn pretty(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(rest) = path.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    }
    path.display().to_string()
}

/// Résumé lisible des réglages d'un widget.
fn describe(w: &WidgetSettings) -> String {
    if w.raw {
        return "config brute".into();
    }
    let layer = match w.layer {
        Layer::Desktop => "bureau",
        Layer::Above => "premier plan",
    };
    let mut parts = vec![layer.to_owned()];
    if let Some(n) = w.screen {
        parts.push(format!("écran {n}"));
    }
    if let Some(a) = w.alignment {
        parts.push(a.label().to_lowercase());
    }
    match (w.gap_x, w.gap_y) {
        (None, None) => {}
        (x, y) => parts.push(format!(
            "décalage {}×{}",
            x.map_or("thème".into(), |v| v.to_string()),
            y.map_or("thème".into(), |v| v.to_string())
        )),
    }
    if let Some(o) = w.opacity {
        parts.push(format!("fond {o} %"));
    }
    parts.join(", ")
}

/// Affiche les avertissements d'un lancement.
fn print_warnings(launched: &Launched) {
    for w in &launched.warnings {
        eprintln!("⚠ {w}");
    }
}

fn detect() -> Result<()> {
    let d = backend::detect();
    let or_dash = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
    println!("Session        : {}", or_dash(&d.session_type));
    println!("Bureau         : {}", or_dash(&d.desktop));
    println!("WAYLAND_DISPLAY: {}", if d.wayland_display { "oui" } else { "non" });
    println!("DISPLAY (X)    : {}", if d.x_display { "oui" } else { "non" });
    if let Some(ls) = d.layer_shell {
        println!("layer-shell    : {}", if ls { "oui" } else { "non" });
    }
    println!("Backend choisi : {}", d.backend);

    if let Backend::XWayland { gnome } = d.backend {
        println!();
        if !d.x_display {
            println!("⚠ XWayland ne semble pas disponible (DISPLAY vide) : conky ne pourra pas s'afficher.");
        }
        if gnome {
            println!("ℹ GNOME : avec la couche « bureau », les widgets sont cachés dès qu'une fenêtre");
            println!("  les recouvre. Utilise `--layer above` pour les garder visibles.");
        }
    }
    Ok(())
}

fn list() -> Result<()> {
    let themes = theme::discover();
    if themes.is_empty() {
        println!("Aucun thème trouvé. Dossiers parcourus :");
        for p in theme::search_paths() {
            println!("  {}", pretty(&p));
        }
        return Ok(());
    }
    let settings = Settings::load()?;
    let running = process::running();
    let width = themes.iter().map(|t| t.name.chars().count()).max().unwrap_or(0);
    for t in &themes {
        let on = running.iter().any(|r| r.config.as_deref() == Some(t.path.as_path()));
        let enabled = settings.get(&t.path).is_some_and(|w| w.enabled);
        println!(
            "{}{} {:<4} {:<width$}  {}",
            if on { "●" } else { "○" },
            if enabled { "↻" } else { " " },
            t.format.label(),
            t.name,
            pretty(&t.path),
        );
    }
    println!("\n● lancé   ↻ relancé par `restore`");
    Ok(())
}

fn start(query: &str, opts: &WidgetArgs) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    if process::is_running(&t) && !opts.is_empty() {
        bail!(
            "« {} » est déjà lancé : utilise `conky-studio set {query} ...` pour changer ses réglages",
            t.name
        );
    }
    let (launched, w) = manager::start(&t, |w| opts.apply(w))?;
    print_warnings(&launched);
    println!(
        "✓ « {} » lancé (PID {}, {}, backend {})",
        t.name,
        launched.pid,
        describe(&w),
        launched.backend
    );
    println!("  journal : {}", pretty(&process::log_path(&t)));
    Ok(())
}

fn set(query: &str, opts: &WidgetArgs) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;

    if opts.is_empty() {
        let w = Settings::load()?.get_or_default(&t.path);
        let cfg = theme_config::read(&t);
        println!("« {} »", t.name);
        println!("  réglages : {}", describe(&w));
        println!(
            "  thème    : {}, décalage {}×{}, fond {} %",
            cfg.alignment.map_or("position par défaut", |a| a.label()).to_lowercase(),
            cfg.gap_x.unwrap_or(0),
            cfg.gap_y.unwrap_or(0),
            cfg.opacity()
        );
        println!("  restore  : {}", if w.enabled { "oui" } else { "non" });
        println!("  lancé    : {}", if process::is_running(&t) { "oui" } else { "non" });
        return Ok(());
    }

    let (w, applied) = manager::update(&t, |w| opts.apply(w))?;
    println!("✓ Réglages de « {} » : {}", t.name, describe(&w));
    match applied {
        Applied::Saved => {}
        Applied::Reloaded => println!("  appliqués à chaud (conky recharge sa config)"),
        Applied::Restarted(launched) => {
            print_warnings(&launched);
            println!("  relancé (PID {})", launched.pid);
        }
    }
    Ok(())
}

fn stop(query: Option<&str>, all: bool) -> Result<()> {
    if all {
        let n = manager::stop_all()?;
        println!("✓ {n} conky arrêté(s)");
        return Ok(());
    }
    let Some(query) = query else {
        bail!("indique un thème ou --all");
    };
    let t = theme::find(&theme::discover(), query)?;
    let stopped = manager::stop(&t)?;
    match stopped.instances {
        0 => println!("« {} » n'était pas lancé", t.name),
        n => println!("✓ « {} » arrêté ({n} instance(s))", t.name),
    }
    if stopped.was_enabled {
        println!("  il ne sera plus relancé par `restore`");
    }
    Ok(())
}

fn restore() -> Result<()> {
    let report = manager::restore()?;
    if report.is_empty() {
        println!("Aucun widget à relancer (lance-en un avec `conky-studio start`).");
        return Ok(());
    }
    for (t, w, launched) in &report.started {
        print_warnings(launched);
        println!("✓ « {} » lancé (PID {}, {})", t.name, launched.pid, describe(w));
    }
    for (path, err) in &report.failed {
        eprintln!("✗ {} : {err}", pretty(path));
    }
    let failed = report.failed.len();
    println!(
        "{} lancé(s), {} déjà en cours, {failed} en échec",
        report.started.len(),
        report.already_running
    );
    if failed > 0 {
        bail!("{failed} widget(s) n'ont pas pu être relancés");
    }
    Ok(())
}

fn status() -> Result<()> {
    let running = process::running();
    if running.is_empty() {
        println!("Aucun conky en cours.");
        return Ok(());
    }
    let settings = Settings::load()?;
    for r in &running {
        let config = r
            .config
            .as_deref()
            .map(pretty)
            .unwrap_or_else(|| "(config par défaut)".into());
        let tag = if r.managed { "conky-studio" } else { "externe" };
        let details = r
            .config
            .as_deref()
            .and_then(|c| settings.get(c))
            .filter(|_| r.managed)
            .map(|w| format!("  [{}]", describe(w)))
            .unwrap_or_default();
        println!("{:>7}  {:<12}  {config}{details}", r.pid, tag);
    }
    Ok(())
}

/// Le binaire est-il une sortie de compilation de cargo (qui peut disparaître
/// avec `cargo clean`) ?
fn is_build_output(exe: &Path) -> bool {
    exe.components().any(|c| c.as_os_str() == "target")
}

fn autostart_enable(method: Option<Method>) -> Result<()> {
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let method = method.unwrap_or_else(autostart::recommended_method);
    let file = autostart::enable(method, &exe)?;
    println!("✓ Démarrage automatique activé : {method}");
    println!("  fichier   : {}", pretty(&file));
    println!("  programme : {}", pretty(&exe));
    if is_build_output(&exe) {
        eprintln!("⚠ Ce programme est une sortie de compilation (dossier target/) : il peut");
        eprintln!("  disparaître avec `cargo clean`. Installe conky-studio puis relance la commande :");
        eprintln!("    cargo install --path crates/cli --root ~/.local");
        eprintln!("    conky-studio autostart enable");
    }
    let settings = Settings::load()?;
    if settings.enabled().next().is_none() {
        println!("ℹ Aucun widget actif pour l'instant : lance-en un avec `conky-studio start`.");
    }
    Ok(())
}

fn autostart_disable() -> Result<()> {
    let removed = autostart::disable()?;
    if removed.is_empty() {
        println!("Le démarrage automatique n'était pas activé.");
    } else {
        println!("✓ Démarrage automatique désactivé");
        for f in &removed {
            println!("  supprimé : {}", pretty(f));
        }
    }
    Ok(())
}

fn autostart_status() -> Result<()> {
    let st = autostart::status()?;
    if !st.is_enabled() && st.unit_file.is_none() {
        println!("Démarrage automatique : désactivé");
        println!("  méthode conseillée ici : {}", autostart::recommended_method());
        return Ok(());
    }
    println!(
        "Démarrage automatique : {}",
        if st.is_enabled() { "activé" } else { "désactivé" }
    );
    if let Some(f) = &st.unit_file {
        let state = st.unit_state.as_deref().unwrap_or("inconnu");
        println!("  systemd : {} ({state})", pretty(f));
    }
    if let Some(f) = &st.desktop_file {
        println!("  xdg     : {}", pretty(f));
    }
    if let Some((exe, exists)) = &st.exe {
        println!("  programme : {}", pretty(exe));
        if !exists {
            eprintln!("⚠ Ce programme n'existe plus : relance `conky-studio autostart enable`.");
        }
    }
    let n = Settings::load()?.enabled().count();
    println!("  widgets relancés : {n}");
    Ok(())
}

fn import_theme(path: &Path, fonts: bool) -> Result<()> {
    let report = import::import(path)?;
    println!("✓ Thème « {} » importé dans {}", report.name, pretty(&report.dir));
    for c in &report.configs {
        println!("  config : {}", c.name);
    }
    if report.skipped > 0 {
        println!("  {} lien(s) ou fichier(s) spécial(aux) ignoré(s)", report.skipped);
    }
    if !report.fonts.is_empty() {
        if fonts {
            let n = import::install_fonts(&report)?;
            println!("  {n} police(s) installée(s)");
        } else {
            println!(
                "  {} police(s) fournie(s) : relance avec --fonts pour les installer",
                report.fonts.len()
            );
        }
    }
    if !report.findings.is_empty() {
        println!();
        println!("⚠ Ce thème exécutera des commandes une fois lancé. Vérifie-les avant de l'activer :");
        for f in report.findings.iter().take(15) {
            if f.line == 0 {
                println!("  {} : {}", f.file.display(), f.what);
            } else {
                println!("  {}:{} : {} — {}", f.file.display(), f.line, f.what, f.excerpt);
            }
        }
        if report.findings.len() > 15 {
            println!("  … et {} autre(s)", report.findings.len() - 15);
        }
    }
    Ok(())
}

fn remove_theme(query: &str) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    let dir = manager::remove_imported(&t)?;
    println!("✓ Thème supprimé : {}", pretty(&dir));
    Ok(())
}

fn convert_theme(query: &str, output: Option<&Path>) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    if let Some(output) = output {
        if output.exists() {
            bail!("{} existe déjà : choisis un autre fichier", pretty(output));
        }
        let src = std::fs::read_to_string(&t.path)?;
        let conversion = convert::convert_legacy(&src, &t.path.display().to_string())?;
        std::fs::write(output, &conversion.lua)?;
        println!(
            "✓ « {} » converti ({} réglages) dans {}",
            t.name,
            conversion.settings,
            pretty(output)
        );
        return Ok(());
    }
    let converted = manager::convert(&t)?;
    println!("✓ « {} » converti en syntaxe Lua ({} réglages)", t.name, converted.settings);
    println!("  original sauvegardé : {}", pretty(&converted.backup));
    if let Some(launched) = &converted.restarted {
        print_warnings(launched);
        println!("  widget relancé avec la nouvelle config (PID {})", launched.pid);
    }
    Ok(())
}
