use std::path::Path;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use conky_studio_core::backend::{self, Backend, LaunchOptions, Layer};
use conky_studio_core::process;
use conky_studio_core::theme::{self, ConfigFormat};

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
    /// Lance un thème (nom, morceau de nom ou chemin du fichier)
    Start {
        theme: String,
        /// Couche d'affichage du widget
        #[arg(long, value_enum, default_value_t = LayerArg::Desktop)]
        layer: LayerArg,
        /// Écran où afficher le widget, numéroté à partir de 0
        /// (même ordre que `xrandr --listmonitors`)
        #[arg(long, value_name = "N")]
        screen: Option<u32>,
        /// Lance la config telle quelle, sans l'adapter (ignore --layer et --screen)
        #[arg(long)]
        raw: bool,
    },
    /// Arrête un thème, ou tous les conky avec --all
    Stop {
        #[arg(required_unless_present = "all")]
        theme: Option<String>,
        #[arg(long, conflicts_with = "theme")]
        all: bool,
    },
    /// Liste les conky en cours d'exécution
    Status,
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
        Cmd::Start {
            theme,
            layer,
            screen,
            raw,
        } => start(
            &theme,
            LaunchOptions {
                layer: layer.into(),
                screen,
            },
            raw,
        ),
        Cmd::Stop { theme, all } => stop(theme.as_deref(), all),
        Cmd::Status => status(),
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
            println!("ℹ GNOME : les widgets passent par XWayland. Ils peuvent apparaître dans la vue");
            println!("  d'ensemble ou rester au-dessus de certaines fenêtres, tant que l'extension");
            println!("  GNOME Shell de conky-studio n'est pas disponible.");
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
    let running = process::running();
    let width = themes.iter().map(|t| t.name.chars().count()).max().unwrap_or(0);
    for t in &themes {
        let on = running.iter().any(|r| r.config.as_deref() == Some(t.path.as_path()));
        println!(
            "{} {:<4} {:<width$}  {}",
            if on { "●" } else { "○" },
            t.format.label(),
            t.name,
            pretty(&t.path),
        );
    }
    Ok(())
}

fn start(query: &str, opts: LaunchOptions, raw: bool) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    let backend = backend::detect().backend;
    let custom = opts.layer != Layer::Desktop || opts.screen.is_some();
    if t.format == ConfigFormat::Legacy && !raw {
        eprintln!(
            "⚠ « {} » utilise l'ancienne syntaxe 1.9 : lancé tel quel, sans adaptation au backend {backend}.",
            t.name
        );
        if custom {
            eprintln!("  --layer et --screen sont ignorés.");
        }
    } else if raw && custom {
        eprintln!("⚠ --raw : --layer et --screen sont ignorés.");
    } else if opts.layer == Layer::Above && !backend.supports_layer() {
        eprintln!("⚠ --layer above n'est pas encore pris en charge avec le backend {backend}.");
    }
    let pid = process::start(&t, backend, &opts, raw)?;
    let layer = match opts.layer {
        Layer::Desktop => "bureau",
        Layer::Above => "premier plan",
    };
    let screen = opts
        .screen
        .map(|n| format!(", écran {n}"))
        .unwrap_or_default();
    println!(
        "✓ « {} » lancé (PID {pid}, backend {backend}, {layer}{screen})",
        t.name
    );
    println!("  journal : {}", pretty(&process::log_path(&t)));
    Ok(())
}

fn stop(query: Option<&str>, all: bool) -> Result<()> {
    if all {
        let running = process::running();
        for r in &running {
            process::stop_pid(r.pid)?;
        }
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
    Ok(())
}

fn status() -> Result<()> {
    let running = process::running();
    if running.is_empty() {
        println!("Aucun conky en cours.");
        return Ok(());
    }
    for r in &running {
        let config = r
            .config
            .as_deref()
            .map(pretty)
            .unwrap_or_else(|| "(config par défaut)".into());
        let tag = if r.managed { "conky-studio" } else { "externe" };
        println!("{:>7}  {:<12}  {config}", r.pid, tag);
    }
    Ok(())
}
