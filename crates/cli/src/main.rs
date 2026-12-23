use std::path::Path;

use anyhow::{Result, bail};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use conky_studio_core::autostart::{self, Method};
use conky_studio_core::backend::{self, Alignment, Backend, Layer};
use conky_studio_core::convert;
use conky_studio_core::history;
use conky_studio_core::i18n;
use conky_studio_core::instances;
use conky_studio_core::manager::{self, Applied, Launched};
use conky_studio_core::preview;
use conky_studio_core::process;
use conky_studio_core::runtime;
use conky_studio_core::settings::{MAX_START_DELAY, Settings, WidgetSettings};
use conky_studio_core::{n_, tr, trn};
use conky_studio_core::{theme, theme_config};

// Help texts are English source strings marked with `n_!`; `localized_command`
// translates them when the program starts.
const THEME_HELP: &str = n_!("Name, part of a name or path of the file");
const HELP_PREVIEW: &str =
    n_!("Show a theme's preview image, or generate it (the widget is started for a few seconds if needed)");
const HELP_PREVIEW_REGENERATE: &str = n_!("Generate a new preview even if one exists");
const HELP_NEW: &str = n_!("Create a new theme from a template (empty, sidebar, cards, gauges)");
const HELP_NEW_NAME: &str = n_!("Name of the new theme");
const HELP_NEW_TEMPLATE: &str = n_!("Template: empty, sidebar, cards or gauges");
const HELP_SAVE_IN_THEME: &str = n_!("Write the position and opacity in the theme itself, to share it with them");
const HELP_HISTORY: &str = n_!("List the saved versions of a theme, or go back to one");
const HELP_HISTORY_RESTORE: &str = n_!("Version to go back to (the current state is kept in the history)");
const HELP_EXPORT: &str = n_!("Export a theme folder to a zip archive, ready to share");
const HELP_EXPORT_FILE: &str = n_!("Archive to create (.zip)");
const HELP_CONKY_THEME_MANAGER: &str = n_!("Conky theme manager");
const HELP_SHOW_THE_DETECTED_GRAPHICAL: &str = n_!("Show the detected graphical environment and the chosen backend");
const HELP_LIST_INSTALLED_THEMES: &str = n_!("List installed themes");
const HELP_START_A_THEME_WITH: &str = n_!("Start a theme with its saved settings (and add it to `restore`)");
const HELP_SHOW_OR_CHANGE_A: &str = n_!("Show or change a theme's settings (applied if it is running)");
const HELP_STOP_A_THEME_AND: &str = n_!("Stop a theme (and remove it from `restore`), or all with --all");
const HELP_STOP_EVERY_RUNNING_CONKY: &str = n_!("Stop every running conky");
const HELP_START_ALL_ENABLED_WIDGETS: &str = n_!("Start all enabled widgets with their settings");
const HELP_IMPORT_A_THEME_ARCHIVE: &str =
    n_!("Import a theme: archive (zip, tar.gz, tar.xz, tar.bz2, 7z), folder or config");
const HELP_FILE_OR_FOLDER_TO: &str = n_!("File or folder to import");
const HELP_ALSO_INSTALL_THE_FONTS: &str = n_!("Also install the fonts shipped with the theme");
const HELP_CONVERT_A_CONFIG_FROM: &str = n_!("Convert a config from the old syntax (1.9) to the Lua syntax (1.10+)");
const HELP_WRITE_THE_RESULT_TO: &str = n_!("Write the result to this file instead of converting in place");
const HELP_DELETE_AN_IMPORTED_THEME: &str = n_!("Delete an imported theme (stops its widgets, deletes its files)");
const HELP_LIST_RUNNING_CONKY_INSTANCES: &str = n_!("List running conky instances");
const HELP_MANAGE_STARTING_THE_WIDGETS: &str = n_!("Manage starting the widgets automatically at login");
const HELP_ENABLE_AUTOSTART_RUNS_RESTORE: &str = n_!("Enable autostart (runs `restore` at every login)");
const HELP_METHOD_SYSTEMD_USER_SERVICE: &str = n_!(
    "Method: systemd (user service: GNOME, KDE…) or xdg (.desktop file: Xfce, MATE, Cinnamon…); detected by default"
);
const HELP_DISABLE_AUTOSTART_RUNNING_WIDGETS: &str = n_!("Disable autostart (running widgets keep running)");
const HELP_LOGIN: &str = n_!("Wait for the delay of `autostart delay` first (used at login)");
const HELP_AUTOSTART_DELAY: &str = n_!("Show or change the delay before the widgets start at login");
const HELP_DELAY_SECONDS: &str = n_!("Delay in seconds, from 0 to 120");
const HELP_SHOW_THE_AUTOSTART_STATUS: &str = n_!("Show the autostart status");
const HELP_DISPLAY_LAYER_DESKTOP_BELOW: &str =
    n_!("Display layer: desktop (below windows) or above (always visible, clicks pass through)");
const HELP_SCREEN_TO_SHOW_THE: &str =
    n_!("Screen to show the widget on, numbered from 0 (same order as `xrandr --listmonitors`)");
const HELP_LET_CONKY_CHOOSE_THE: &str = n_!("Let conky choose the screen (forget --screen)");
const HELP_START_THE_CONFIG_AS: &str =
    n_!("Start the config as is, without adapting it (ignores --layer and --screen)");
const HELP_CANCEL_RAW: &str = n_!("Cancel --raw");
const HELP_POSITION_OF_THE_WIDGET: &str = n_!("Position of the widget on the screen");
const HELP_HORIZONTAL_OFFSET_FROM_THE: &str = n_!("Horizontal offset from the edge, in pixels");
const HELP_VERTICAL_OFFSET_FROM_THE: &str = n_!("Vertical offset from the edge, in pixels");
const HELP_BACKGROUND_OPACITY_FROM_TRANSPARENT: &str =
    n_!("Background opacity, from 0 (transparent) to 100 (opaque); text stays opaque");
const HELP_GO_BACK_TO_THE: &str = n_!("Go back to the theme's position and transparency");

#[derive(Parser)]
#[command(name = "conky-studio", version, about = HELP_CONKY_THEME_MANAGER)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(about = HELP_SHOW_THE_DETECTED_GRAPHICAL)]
    Detect,
    #[command(about = HELP_LIST_INSTALLED_THEMES)]
    List,
    #[command(about = HELP_START_A_THEME_WITH)]
    Start {
        #[arg(help = THEME_HELP)]
        theme: String,
        #[command(flatten)]
        opts: WidgetArgs,
    },
    #[command(about = HELP_SHOW_OR_CHANGE_A)]
    Set {
        #[arg(help = THEME_HELP)]
        theme: String,
        #[command(flatten)]
        opts: WidgetArgs,
        #[arg(long, conflicts_with = "reset_placement", help = HELP_SAVE_IN_THEME)]
        save_in_theme: bool,
    },
    #[command(about = HELP_STOP_A_THEME_AND)]
    Stop {
        #[arg(required_unless_present = "all", help = THEME_HELP)]
        theme: Option<String>,
        #[arg(long, conflicts_with = "theme", help = HELP_STOP_EVERY_RUNNING_CONKY)]
        all: bool,
    },
    #[command(about = HELP_START_ALL_ENABLED_WIDGETS)]
    Restore {
        #[arg(long, help = HELP_LOGIN)]
        login: bool,
    },
    #[command(about = HELP_IMPORT_A_THEME_ARCHIVE)]
    Import {
        #[arg(help = HELP_FILE_OR_FOLDER_TO)]
        path: std::path::PathBuf,
        #[arg(long, help = HELP_ALSO_INSTALL_THE_FONTS)]
        fonts: bool,
    },
    #[command(about = HELP_CONVERT_A_CONFIG_FROM)]
    Convert {
        #[arg(help = THEME_HELP)]
        theme: String,
        #[arg(long, short, help = HELP_WRITE_THE_RESULT_TO)]
        output: Option<std::path::PathBuf>,
    },
    #[command(about = HELP_DELETE_AN_IMPORTED_THEME)]
    Remove {
        #[arg(help = THEME_HELP)]
        theme: String,
    },
    #[command(about = HELP_PREVIEW)]
    Preview {
        #[arg(help = THEME_HELP)]
        theme: String,
        #[arg(long, help = HELP_PREVIEW_REGENERATE)]
        regenerate: bool,
    },
    #[command(about = HELP_NEW)]
    New {
        #[arg(help = HELP_NEW_NAME)]
        name: String,
        #[arg(long, short, default_value = "empty", value_parser = ["empty", "sidebar", "cards", "gauges"], help = HELP_NEW_TEMPLATE)]
        template: String,
    },
    #[command(about = HELP_HISTORY)]
    History {
        #[arg(help = THEME_HELP)]
        theme: String,
        #[arg(long, help = HELP_HISTORY_RESTORE)]
        restore: Option<String>,
    },
    #[command(about = HELP_EXPORT)]
    Export {
        #[arg(help = THEME_HELP)]
        theme: String,
        #[arg(help = HELP_EXPORT_FILE)]
        file: std::path::PathBuf,
    },
    #[command(about = HELP_LIST_RUNNING_CONKY_INSTANCES)]
    Status,
    /// Keeps the frosted glass of the running widgets up to date (started by
    /// conky-studio itself).
    #[command(name = conky_studio_core::glass::WATCH_COMMAND, hide = true)]
    GlassWatch,
    #[command(about = HELP_MANAGE_STARTING_THE_WIDGETS)]
    Autostart {
        #[command(subcommand)]
        action: AutostartCmd,
    },
}

#[derive(Subcommand)]
enum AutostartCmd {
    #[command(about = HELP_ENABLE_AUTOSTART_RUNS_RESTORE)]
    Enable {
        #[arg(
            long,
            value_enum,
            help = HELP_METHOD_SYSTEMD_USER_SERVICE
        )]
        method: Option<MethodArg>,
    },
    #[command(about = HELP_DISABLE_AUTOSTART_RUNNING_WIDGETS)]
    Disable,
    #[command(about = HELP_AUTOSTART_DELAY)]
    Delay {
        #[arg(help = HELP_DELAY_SECONDS, value_parser = clap::value_parser!(u32).range(0..=i64::from(MAX_START_DELAY)))]
        seconds: Option<u32>,
    },
    #[command(about = HELP_SHOW_THE_AUTOSTART_STATUS)]
    Status,
}

#[derive(Clone, Copy, ValueEnum)]
enum MethodArg {
    Systemd,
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

/// Widget settings given on the command line. Whatever is not
/// specified keeps its saved value.
#[derive(Args)]
struct WidgetArgs {
    #[arg(
        long,
        value_enum,
        help = HELP_DISPLAY_LAYER_DESKTOP_BELOW
    )]
    layer: Option<LayerArg>,
    #[arg(
        long,
        value_name = "N",
        conflicts_with = "any_screen",
        help = HELP_SCREEN_TO_SHOW_THE
    )]
    screen: Option<u32>,
    #[arg(long, help = HELP_LET_CONKY_CHOOSE_THE)]
    any_screen: bool,
    #[arg(
        long,
        conflicts_with = "no_raw",
        help = HELP_START_THE_CONFIG_AS
    )]
    raw: bool,
    #[arg(long, help = HELP_CANCEL_RAW)]
    no_raw: bool,
    #[arg(long, value_enum, help = HELP_POSITION_OF_THE_WIDGET)]
    align: Option<AlignArg>,
    #[arg(
        long,
        value_name = "PX",
        allow_negative_numbers = true,
        help = HELP_HORIZONTAL_OFFSET_FROM_THE
    )]
    gap_x: Option<i32>,
    #[arg(
        long,
        value_name = "PX",
        allow_negative_numbers = true,
        help = HELP_VERTICAL_OFFSET_FROM_THE
    )]
    gap_y: Option<i32>,
    #[arg(
        long,
        value_name = "%",
        value_parser = clap::value_parser!(u8).range(0..=100),
        help = HELP_BACKGROUND_OPACITY_FROM_TRANSPARENT
    )]
    opacity: Option<u8>,
    #[arg(
        long,
        conflicts_with_all = ["align", "gap_x", "gap_y", "opacity"],
        help = HELP_GO_BACK_TO_THE
    )]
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
    Desktop,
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

/// Texts generated by clap itself, so that they are translated too.
const CLAP_TEXTS: [&str; 3] = [
    n_!("Print help"),
    n_!("Print version"),
    n_!("Print this message or the help of the given subcommand(s)"),
];

/// Names of the values in the help (`<THEME>`, `--gap-x <PX>`…).
const VALUE_NAMES: [&str; 12] = [
    n_!("THEME"),
    n_!("PATH"),
    n_!("OUTPUT"),
    n_!("NAME"),
    n_!("TEMPLATE"),
    n_!("RESTORE"),
    n_!("FILE"),
    n_!("METHOD"),
    n_!("SECONDS"),
    n_!("ALIGN"),
    n_!("LAYER"),
    n_!("COMMAND"),
];

/// A translated text that clap keeps for the whole process.
fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Translates a value name, for those of [`VALUE_NAMES`].
fn value_name(name: &str) -> String {
    match VALUE_NAMES.iter().find(|n| **n == name) {
        Some(n) => i18n::gettext(n),
        None => name.to_owned(),
    }
}

/// Translates the texts of an argument: help, value names, default and
/// possible values (clap would write these two in English).
fn localize_arg(arg: clap::Arg) -> clap::Arg {
    let mut help = arg
        .get_help()
        .map(|h| i18n::gettext(&h.to_string()))
        .unwrap_or_default();
    let mut arg = arg;
    if arg.get_action().takes_values() {
        let names: Vec<String> = match arg.get_value_names() {
            Some(names) => names.iter().map(|n| value_name(n)).collect(),
            None => vec![value_name(&arg.get_id().as_str().to_uppercase())],
        };
        arg = arg.value_names(names.into_iter().map(leak));
        let possible: Vec<String> = arg
            .get_possible_values()
            .iter()
            .filter(|v| !v.is_hide_set())
            .map(|v| v.get_name().to_owned())
            .collect();
        // Unless the help already names them all.
        if !possible.is_empty() && !possible.iter().all(|v| help.contains(v.as_str())) {
            help = tr!("{} [values: {}]", help, possible.join(", "));
        }
        arg = arg.hide_possible_values(true);
        let defaults: Vec<String> = arg
            .get_default_values()
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect();
        if !defaults.is_empty() {
            help = tr!("{} [default: {}]", help, defaults.join(", "));
            arg = arg.hide_default_value(true);
        }
    }
    if help.is_empty() { arg } else { arg.help(help) }
}

/// Translates the about and help texts of a command and its subcommands.
fn localize(mut cmd: clap::Command) -> clap::Command {
    cmd.build();
    let _ = CLAP_TEXTS;
    if let Some(about) = cmd.get_about().map(|a| a.to_string()) {
        cmd = cmd.about(i18n::gettext(&about));
    }
    // clap wants &'static str here: translated once, for the whole process.
    static TEXTS: std::sync::OnceLock<(&'static str, &'static str, &'static str)> = std::sync::OnceLock::new();
    let (heading, template, command) = *TEXTS.get_or_init(|| {
        (
            leak(tr!("Commands")),
            leak(format!(
                "{{before-help}}{{about-with-newline}}\n{} {{usage}}\n\n{{all-args}}{{after-help}}",
                tr!("Usage:")
            )),
            leak(value_name("COMMAND")),
        )
    });
    cmd = cmd
        .subcommand_help_heading(heading)
        .subcommand_value_name(command)
        .help_template(template)
        .mut_args(localize_arg);
    // The usage line, with the translated names, and "[OPTIONS]" translated.
    let usage = cmd.clone().render_usage().to_string();
    let usage = usage.split_once(": ").map_or(usage.as_str(), |(_, u)| u);
    cmd = cmd.override_usage(usage.replace("[OPTIONS]", &tr!("[OPTIONS]")));
    let names: Vec<String> = cmd.get_subcommands().map(|c| c.get_name().to_owned()).collect();
    for name in names {
        cmd = cmd.mut_subcommand(name, localize);
    }
    cmd
}

/// A mistake on the command line, explained in the language of the user (clap
/// only speaks English). Help and version go through clap.
fn usage_error(e: &clap::Error) -> Option<String> {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    let get = |kind| match e.get(kind) {
        Some(ContextValue::String(s)) => Some(s.clone()),
        Some(ContextValue::Strings(v)) if !v.is_empty() => Some(v.join(", ")),
        _ => None,
    };
    let arg = get(ContextKind::InvalidArg).unwrap_or_default();
    let mut text = match e.kind() {
        ErrorKind::InvalidSubcommand => {
            tr!(
                "unknown command “{}”",
                get(ContextKind::InvalidSubcommand).unwrap_or_default()
            )
        }
        ErrorKind::UnknownArgument => tr!("unknown option “{}”", arg),
        ErrorKind::MissingRequiredArgument => tr!("missing: {}", arg),
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => tr!(
            "invalid value “{}” for {}",
            get(ContextKind::InvalidValue).unwrap_or_default(),
            arg
        ),
        ErrorKind::ArgumentConflict => match get(ContextKind::PriorArg) {
            Some(prior) => tr!("{} cannot be used with {}", arg, prior),
            None => tr!("{} cannot be used twice", arg),
        },
        ErrorKind::TooManyValues => tr!("unexpected value for {}", arg),
        ErrorKind::NoEquals => tr!("{} needs a value", arg),
        _ => return None,
    };
    if let Some(valid) = get(ContextKind::ValidValue) {
        text.push_str(&format!("\n  {}", tr!("possible values: {}", valid)));
    }
    if let Some(s) = get(ContextKind::SuggestedSubcommand).or_else(|| get(ContextKind::SuggestedArg)) {
        text.push_str(&format!("\n  {}", tr!("did you mean: {}?", s)));
    }
    Some(tr!("Error: {}", text))
}

fn main() -> std::process::ExitCode {
    i18n::init();
    process::default_sigpipe();
    let mut cmd = localize(Cli::command());
    let matches = match cmd.try_get_matches_from_mut(std::env::args_os()) {
        Ok(m) => m,
        Err(e) => match usage_error(&e) {
            Some(text) => {
                // The command concerned, for its help.
                let words: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
                let mut path = vec!["conky-studio".to_owned()];
                let mut c = &cmd;
                for w in &words {
                    match c.find_subcommand(w) {
                        Some(sub) => {
                            path.push(w.clone());
                            c = sub;
                        }
                        None => break,
                    }
                }
                eprintln!("{text}\n\n{}", tr!("More information: {} --help", path.join(" ")));
                return std::process::ExitCode::from(2);
            }
            None => e.exit(),
        },
    };
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    match run(cli.cmd) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", tr!("Error: {}", format!("{e:#}")));
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Detect => detect(),
        Cmd::List => list(),
        Cmd::Start { theme, opts } => start(&theme, &opts),
        Cmd::Set {
            theme,
            opts,
            save_in_theme,
        } => set(&theme, &opts, save_in_theme),
        Cmd::Stop { theme, all } => stop(theme.as_deref(), all),
        Cmd::Restore { login } => restore(login),
        Cmd::Import { path, fonts } => import_theme(&path, fonts),
        Cmd::Remove { theme } => remove_theme(&theme),
        Cmd::History { theme, restore } => theme_history(&theme, restore.as_deref()),
        Cmd::Export { theme, file } => export_theme(&theme, &file),
        Cmd::Preview { theme, regenerate } => preview_theme(&theme, regenerate),
        Cmd::Convert { theme, output } => convert_theme(&theme, output.as_deref()),
        Cmd::New { name, template } => {
            let theme = manager::create_theme(&name, &template)?;
            println!("✓ {}", tr!("Theme “{}” created: {}", theme.name, pretty(&theme.path)));
            Ok(())
        }
        Cmd::GlassWatch => Ok(conky_studio_core::glass::watch::run()?),
        Cmd::Status => status(),
        Cmd::Autostart { action } => match action {
            AutostartCmd::Enable { method } => autostart_enable(method.map(Into::into)),
            AutostartCmd::Disable => autostart_disable(),
            AutostartCmd::Delay { seconds } => autostart_delay(seconds),
            AutostartCmd::Status => autostart_status(),
        },
    }
}

/// Shortens the home folder to `~`.
fn pretty(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

fn yes_no(b: bool) -> String {
    if b { tr!("yes") } else { tr!("no") }
}

/// Readable summary of a widget's settings.
fn describe(w: &WidgetSettings) -> String {
    if w.raw {
        return tr!("raw config");
    }
    let layer = match w.layer {
        Layer::Desktop => tr!("desktop"),
        Layer::Above => tr!("above windows"),
    };
    let mut parts = vec![layer];
    if let Some(n) = w.screen {
        parts.push(tr!("screen {}", n));
    }
    if let Some(a) = w.alignment {
        parts.push(a.label().to_lowercase());
    }
    match (w.gap_x, w.gap_y) {
        (None, None) => {}
        (x, y) => parts.push(tr!(
            "offset {}×{}",
            x.map_or_else(|| tr!("theme"), |v| v.to_string()),
            y.map_or_else(|| tr!("theme"), |v| v.to_string())
        )),
    }
    if let Some(o) = w.opacity {
        parts.push(tr!("background {} %", o));
    }
    parts.join(", ")
}

/// Prints the warnings of a start.
fn print_warnings(launched: &Launched) {
    for w in &launched.warnings {
        eprintln!("⚠ {w}");
    }
}

fn detect() -> Result<()> {
    let d = backend::detect();
    let or_dash = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
    println!("{}", tr!("Session: {}", or_dash(&d.session_type)));
    println!("{}", tr!("Desktop: {}", or_dash(&d.desktop)));
    println!("WAYLAND_DISPLAY: {}", yes_no(d.wayland_display));
    println!("DISPLAY (X): {}", yes_no(d.x_display));
    if let Some(ls) = d.layer_shell {
        println!("layer-shell: {}", yes_no(ls));
    }
    println!("{}", tr!("Chosen backend: {}", d.backend));

    if let Backend::XWayland { gnome } = d.backend {
        println!();
        if !d.x_display {
            println!(
                "⚠ {}",
                tr!("XWayland does not seem to be available (DISPLAY is empty): conky will not be able to show up.")
            );
        }
        if gnome {
            println!(
                "ℹ {}",
                tr!(
                    "GNOME: with the “desktop” layer, widgets are hidden as soon as a window covers them. Use `--layer above` to keep them visible."
                )
            );
        }
    }
    Ok(())
}

fn list() -> Result<()> {
    let themes = theme::discover();
    if themes.is_empty() {
        println!("{}", tr!("No theme found. Folders searched:"));
        for p in theme::search_paths() {
            println!("  {}", pretty(&p));
        }
        return Ok(());
    }
    let settings = Settings::load()?;
    let running = instances::running();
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
    println!("\n{}", tr!("● running   ↻ started by `restore`"));
    Ok(())
}

fn start(query: &str, opts: &WidgetArgs) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    if instances::is_running(&t) && !opts.is_empty() {
        bail!(tr!(
            "“{}” is already running: use `conky-studio set {} ...` to change its settings",
            t.name,
            query
        ));
    }
    let (launched, w) = manager::start(&t, |w| opts.apply(w))?;
    print_warnings(&launched);
    println!(
        "✓ {}",
        tr!(
            "“{}” started (PID {}, {}, {} backend)",
            t.name,
            launched.pid,
            describe(&w),
            launched.backend
        )
    );
    println!("  {}", tr!("log: {}", pretty(&runtime::log_path(&t))));
    Ok(())
}

fn set(query: &str, opts: &WidgetArgs, save_in_theme: bool) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;

    if opts.is_empty() && !save_in_theme {
        let w = Settings::load()?.get_or_default(&t.path);
        let cfg = theme_config::read(&t);
        println!("{}", tr!("“{}”", t.name));
        println!("  {}", tr!("settings: {}", describe(&w)));
        println!(
            "  {}",
            tr!(
                "theme: {}, offset {}×{}, background {} %",
                cfg.alignment
                    .map_or_else(|| tr!("default position"), |a| a.label())
                    .to_lowercase(),
                cfg.gap_x.unwrap_or(0),
                cfg.gap_y.unwrap_or(0),
                cfg.opacity()
            )
        );
        println!("  {}", tr!("restore: {}", yes_no(w.enabled)));
        println!("  {}", tr!("running: {}", yes_no(instances::is_running(&t))));
        return Ok(());
    }

    if !opts.is_empty() {
        let (w, applied) = manager::update(&t, |w| opts.apply(w))?;
        println!("✓ {}", tr!("Settings of “{}”: {}", t.name, describe(&w)));
        print_applied(&applied);
    }
    if save_in_theme {
        match manager::save_placement(&t)? {
            Some(applied) => {
                println!("✓ {}", tr!("Position and opacity saved in “{}”", t.name));
                print_applied(&applied);
            }
            None => println!(
                "{}",
                tr!("Nothing to save: the theme already has this position and opacity")
            ),
        }
    }
    Ok(())
}

fn print_applied(applied: &Applied) {
    match applied {
        Applied::Saved => {}
        Applied::Reloaded => println!("  {}", tr!("applied live (conky reloads its config)")),
        Applied::Restarted(launched) => {
            print_warnings(launched);
            println!("  {}", tr!("restarted (PID {})", launched.pid));
        }
    }
}

fn stop(query: Option<&str>, all: bool) -> Result<()> {
    if all {
        let n = manager::stop_all()?;
        println!("✓ {}", trn!("{} conky stopped", "{} conky stopped", n, n));
        return Ok(());
    }
    let Some(query) = query else {
        bail!(tr!("give a theme or --all"));
    };
    let t = theme::find(&theme::discover(), query)?;
    let stopped = manager::stop(&t)?;
    match stopped.instances {
        0 => println!("{}", tr!("“{}” was not running", t.name)),
        n => println!(
            "✓ {}",
            trn!(
                "“{}” stopped ({} instance)",
                "“{}” stopped ({} instances)",
                n,
                t.name,
                n
            )
        ),
    }
    if stopped.was_enabled {
        println!("  {}", tr!("it will no longer be started by `restore`"));
    }
    Ok(())
}

fn restore(login: bool) -> Result<()> {
    if login || autostart::started_by_service() {
        manager::wait_start_delay()?;
    }
    let report = manager::restore()?;
    if report.is_empty() {
        println!("{}", tr!("No widget to start (start one with `conky-studio start`)."));
        return Ok(());
    }
    for (t, w, launched) in &report.started {
        print_warnings(launched);
        println!(
            "✓ {}",
            tr!("“{}” started (PID {}, {})", t.name, launched.pid, describe(w))
        );
    }
    for (path, err) in &report.failed {
        eprintln!("✗ {}: {err}", pretty(path));
    }
    let failed = report.failed.len();
    println!(
        "{}",
        tr!(
            "{} started, {} already running, {} failed",
            report.started.len(),
            report.already_running,
            failed
        )
    );
    if failed > 0 {
        bail!(trn!(
            "{} widget could not be started",
            "{} widgets could not be started",
            failed,
            failed
        ));
    }
    Ok(())
}

fn status() -> Result<()> {
    let running = instances::running();
    if running.is_empty() {
        println!("{}", tr!("No conky running."));
        return Ok(());
    }
    let settings = Settings::load()?;
    for r in &running {
        let config = r
            .config
            .as_deref()
            .map(pretty)
            .unwrap_or_else(|| tr!("(default config)"));
        let tag = if r.managed {
            "conky-studio".to_owned()
        } else {
            tr!("external")
        };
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

/// Is the binary a cargo build output (which can disappear
/// with `cargo clean`)?
fn is_build_output(exe: &Path) -> bool {
    exe.components().any(|c| c.as_os_str() == "target")
}

fn autostart_enable(method: Option<Method>) -> Result<()> {
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let method = method.unwrap_or_else(autostart::recommended_method);
    let file = autostart::enable(method, &exe)?;
    println!("✓ {}", tr!("Autostart enabled: {}", method));
    println!("  {}", tr!("file: {}", pretty(&file)));
    println!("  {}", tr!("program: {}", pretty(&exe)));
    if is_build_output(&exe) {
        eprintln!(
            "⚠ {}",
            tr!(
                "This program is a build output (target/ folder): it can disappear with `cargo clean`. Install conky-studio (./install.sh), then run `conky-studio autostart enable` again."
            )
        );
    }
    let settings = Settings::load()?;
    if settings.enabled().next().is_none() {
        println!(
            "ℹ {}",
            tr!("No enabled widget yet: start one with `conky-studio start`.")
        );
    }
    Ok(())
}

fn autostart_disable() -> Result<()> {
    let removed = autostart::disable()?;
    if removed.is_empty() {
        println!("{}", tr!("Autostart was not enabled."));
    } else {
        println!("✓ {}", tr!("Autostart disabled"));
        for f in &removed {
            println!("  {}", tr!("removed: {}", pretty(f)));
        }
    }
    Ok(())
}

fn autostart_delay(seconds: Option<u32>) -> Result<()> {
    if let Some(s) = seconds {
        manager::set_start_delay(s)?;
    }
    println!("{}", tr!("Delay at login: {} s", Settings::load()?.start_delay));
    Ok(())
}

fn autostart_status() -> Result<()> {
    let st = autostart::status()?;
    if !st.is_enabled() && st.unit_file.is_none() {
        println!("{}", tr!("Autostart: disabled"));
        println!(
            "  {}",
            tr!("recommended method here: {}", autostart::recommended_method())
        );
        return Ok(());
    }
    if st.is_enabled() {
        println!("{}", tr!("Autostart: enabled"));
    } else {
        println!("{}", tr!("Autostart: disabled"));
    }
    if let Some(f) = &st.unit_file {
        let state = st.unit_state.clone().unwrap_or_else(|| tr!("unknown"));
        println!("  systemd: {} ({state})", pretty(f));
    }
    if let Some(f) = &st.desktop_file {
        println!("  xdg: {}", pretty(f));
    }
    if let Some((exe, exists)) = &st.exe {
        println!("  {}", tr!("program: {}", pretty(exe)));
        if !exists {
            eprintln!(
                "⚠ {}",
                tr!("This program no longer exists: run `conky-studio autostart enable` again.")
            );
        }
    }
    let settings = Settings::load()?;
    println!("  {}", tr!("Delay at login: {} s", settings.start_delay));
    let n = settings.enabled().count();
    println!("  {}", tr!("widgets started: {}", n));
    Ok(())
}

fn import_theme(path: &Path, fonts: bool) -> Result<()> {
    let report = manager::import_theme(path)?;
    println!(
        "✓ {}",
        tr!("Theme “{}” imported into {}", report.name, pretty(&report.dir))
    );
    for c in &report.configs {
        println!("  {}", tr!("config: {}", c.name));
    }
    if report.skipped > 0 {
        println!(
            "  {}",
            trn!(
                "{} link or special file ignored",
                "{} links or special files ignored",
                report.skipped,
                report.skipped
            )
        );
    }
    if report.paths_fixed > 0 {
        println!(
            "  {}",
            trn!(
                "{} path pointing to the author's installation redirected to the theme folder.",
                "{} paths pointing to the author's installation redirected to the theme folder.",
                report.paths_fixed,
                report.paths_fixed
            )
        );
    }
    if !report.fonts.is_empty() {
        if fonts {
            let n = manager::install_imported_fonts(&report)?;
            println!("  {}", trn!("{} font installed", "{} fonts installed", n, n));
        } else {
            let n = report.fonts.len();
            println!(
                "  {}",
                trn!(
                    "{} font provided: run again with --fonts to install it",
                    "{} fonts provided: run again with --fonts to install them",
                    n,
                    n
                )
            );
        }
    }
    if !report.findings.is_empty() {
        println!();
        println!(
            "⚠ {}",
            tr!("This theme will run commands once started. Check them before enabling it:")
        );
        for f in report.findings.iter().take(15) {
            let what = i18n::gettext(f.what);
            if f.line == 0 {
                println!("  {}: {what}", f.file.display());
            } else {
                println!("  {}:{}: {what} — {}", f.file.display(), f.line, f.excerpt);
            }
        }
        if report.findings.len() > 15 {
            let more = report.findings.len() - 15;
            println!("  {}", trn!("… and {} more", "… and {} more", more, more));
        }
    }
    Ok(())
}

fn theme_history(query: &str, restore: Option<&str>) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    if let Some(id) = restore {
        let restarted = manager::restore_version(&t, id)?;
        println!("✓ {}", tr!("{} is back to the version of {}", t.name, version_time(id)));
        if restarted.is_some() {
            println!("  {}", tr!("Widget restarted"));
        }
        return Ok(());
    }
    let versions = history::list(&t.path)?;
    if versions.is_empty() {
        println!(
            "{}",
            tr!("No saved version yet: versions are kept each time the theme is saved in the editor.")
        );
        return Ok(());
    }
    for v in versions {
        let layout = if v.has_layout {
            format!("  ({})", tr!("with layout"))
        } else {
            String::new()
        };
        println!("{}  {}{layout}", v.id, history::local_time(v.time));
    }
    Ok(())
}

fn version_time(id: &str) -> String {
    id.parse::<u64>()
        .map_or_else(|_| id.to_owned(), |ms| history::local_time(ms / 1000))
}

fn export_theme(query: &str, file: &Path) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    if file.exists() {
        bail!(tr!("{} already exists: choose another file", pretty(file)));
    }
    let done = manager::export_theme(&t, file)?;
    let n = done.files;
    println!(
        "✓ {}",
        trn!("{} file exported to {}", "{} files exported to {}", n, n, pretty(file))
    );
    if done.config_only {
        println!(
            "  {}",
            tr!("Only the configuration was exported: its folder is shared with other files")
        );
    }
    Ok(())
}

fn remove_theme(query: &str) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    let dir = manager::remove_imported(&t)?;
    println!("✓ {}", tr!("Theme deleted: {}", pretty(&dir)));
    Ok(())
}

fn convert_theme(query: &str, output: Option<&Path>) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    if let Some(output) = output {
        if output.exists() {
            bail!(tr!("{} already exists: choose another file", pretty(output)));
        }
        let src = std::fs::read_to_string(&t.path)?;
        let conversion = convert::convert_legacy(&src, &t.path.display().to_string())?;
        std::fs::write(output, &conversion.lua)?;
        println!(
            "✓ {}",
            trn!(
                "“{}” converted ({} setting) into {}",
                "“{}” converted ({} settings) into {}",
                conversion.settings,
                t.name,
                conversion.settings,
                pretty(output)
            )
        );
        return Ok(());
    }
    let converted = manager::convert(&t)?;
    println!(
        "✓ {}",
        trn!(
            "“{}” converted to the Lua syntax ({} setting)",
            "“{}” converted to the Lua syntax ({} settings)",
            converted.settings,
            t.name,
            converted.settings
        )
    );
    println!("  {}", tr!("original saved as: {}", pretty(&converted.backup)));
    if let Some(launched) = &converted.restarted {
        print_warnings(launched);
        println!(
            "  {}",
            tr!("widget restarted with the new config (PID {})", launched.pid)
        );
    }
    Ok(())
}

fn preview_theme(query: &str, regenerate: bool) -> Result<()> {
    let t = theme::find(&theme::discover(), query)?;
    if !regenerate {
        if let Some(path) = preview::bundled(&t) {
            println!("{}", tr!("Preview shipped with the theme: {}", pretty(&path)));
            return Ok(());
        }
        if let Some(path) = preview::cached(&t) {
            println!("{}", tr!("Generated preview: {}", pretty(&path)));
            return Ok(());
        }
    }
    let path = manager::generate_preview(&t)?;
    println!("✓ {}", tr!("Preview generated: {}", pretty(&path)));
    Ok(())
}
