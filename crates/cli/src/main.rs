use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use conky_studio_core::autostart::{self, Method};
use conky_studio_core::backend::{self, Backend, Layer};
use conky_studio_core::process;
use conky_studio_core::settings::{Settings, WidgetSettings};
use conky_studio_core::theme::{self, ConfigFormat, Theme};

/// Délai laissé à conky pour s'arrêter avant de le relancer.
const RESTART_TIMEOUT: Duration = Duration::from_secs(3);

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
}

impl WidgetArgs {
    fn is_empty(&self) -> bool {
        self.layer.is_none()
            && self.screen.is_none()
            && !self.any_screen
            && !self.raw
            && !self.no_raw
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
    match w.screen {
        Some(n) => format!("{layer}, écran {n}"),
        None => layer.into(),
    }
}

/// Lance un thème avec ses réglages, en signalant les options sans effet.
fn launch(t: &Theme, w: &WidgetSettings, backend: Backend) -> Result<u32> {
    let custom = w.layer != Layer::Desktop || w.screen.is_some();
    if t.format == ConfigFormat::Legacy && !w.raw {
        eprintln!(
            "⚠ « {} » utilise l'ancienne syntaxe 1.9 : lancé tel quel, sans adaptation au backend {backend}.",
            t.name
        );
        if custom {
            eprintln!("  La couche et l'écran sont ignorés.");
        }
    } else if w.layer == Layer::Above && !w.raw && !backend.supports_layer() {
        eprintln!("⚠ La couche « premier plan » n'est pas encore prise en charge avec le backend {backend}.");
    }
    Ok(process::start(t, backend, &w.options(), w.raw)?)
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
    if process::is_running(&t) {
        if !opts.is_empty() {
            bail!(
                "« {} » est déjà lancé : utilise `conky-studio set {query} ...` pour changer ses réglages",
                t.name
            );
        }
        bail!("« {} » est déjà lancé", t.name);
    }

    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&t.path);
    opts.apply(&mut w);
    w.enabled = true;

    let backend = backend::detect().backend;
    let pid = launch(&t, &w, backend)?;
    println!("✓ « {} » lancé (PID {pid}, {}, backend {backend})", t.name, describe(&w));
    println!("  journal : {}", pretty(&process::log_path(&t)));

    settings.upsert(w);
    settings.save()?;
    Ok(())
}

fn set(query: &str, opts: &WidgetArgs) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    let mut settings = Settings::load()?;
    let mut w = settings.get_or_default(&t.path);

    if opts.is_empty() {
        println!("« {} »", t.name);
        println!("  réglages : {}", describe(&w));
        println!("  restore  : {}", if w.enabled { "oui" } else { "non" });
        println!("  lancé    : {}", if process::is_running(&t) { "oui" } else { "non" });
        return Ok(());
    }

    opts.apply(&mut w);
    settings.upsert(w.clone());
    settings.save()?;
    println!("✓ Réglages de « {} » : {}", t.name, describe(&w));

    if process::is_running(&t) {
        process::stop_and_wait(&t, RESTART_TIMEOUT)?;
        let pid = launch(&t, &w, backend::detect().backend)?;
        println!("  relancé (PID {pid})");
    }
    Ok(())
}

fn stop(query: Option<&str>, all: bool) -> Result<()> {
    let mut settings = Settings::load()?;

    if all {
        let running = process::running();
        for r in &running {
            process::stop_pid(r.pid)?;
        }
        for w in &mut settings.widgets {
            w.enabled = false;
        }
        settings.save()?;
        println!("✓ {} conky arrêté(s)", running.len());
        return Ok(());
    }

    let Some(query) = query else {
        bail!("indique un thème ou --all");
    };
    let t = theme::find(&theme::discover(), query)?;
    match process::stop(&t)? {
        0 => println!("« {} » n'était pas lancé", t.name),
        n => println!("✓ « {} » arrêté ({n} instance(s))", t.name),
    }
    if let Some(mut w) = settings.get(&t.path).cloned() {
        if w.enabled {
            w.enabled = false;
            settings.upsert(w);
            settings.save()?;
            println!("  il ne sera plus relancé par `restore`");
        }
    }
    Ok(())
}

fn restore() -> Result<()> {
    let settings = Settings::load()?;
    let backend = backend::detect().backend;
    let (mut started, mut already, mut failed) = (0, 0, 0);

    for w in settings.enabled() {
        let t = match theme::find(&[], &w.path.to_string_lossy()) {
            Ok(t) => t,
            Err(_) => {
                eprintln!("✗ {} : fichier introuvable ou illisible", pretty(&w.path));
                failed += 1;
                continue;
            }
        };
        if process::is_running(&t) {
            already += 1;
            continue;
        }
        match launch(&t, w, backend) {
            Ok(pid) => {
                println!("✓ « {} » lancé (PID {pid}, {})", t.name, describe(w));
                started += 1;
            }
            Err(e) => {
                eprintln!("✗ « {} » : {e}", t.name);
                failed += 1;
            }
        }
    }

    if started + already + failed == 0 {
        println!("Aucun widget à relancer (lance-en un avec `conky-studio start`).");
        return Ok(());
    }
    println!("{started} lancé(s), {already} déjà en cours, {failed} en échec");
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
