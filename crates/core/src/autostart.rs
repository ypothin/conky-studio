//! Démarrage automatique : relance `conky-studio restore` à l'ouverture de session.
//!
//! Deux méthodes, pour couvrir un maximum d'environnements :
//!
//! - **systemd** (GNOME, KDE et toute session qui active `graphical-session.target`) :
//!   un service utilisateur `Type=oneshot` + `RemainAfterExit=yes`. Les conky lancés
//!   restent dans le groupe du service, qui reste actif, et sont arrêtés proprement
//!   à la fermeture de session.
//! - **xdg** (Xfce, MATE, Cinnamon, LXQt… ou i3/Openbox avec `dex`) : un fichier
//!   `.desktop` dans `~/.config/autostart/`.

use crate::tr;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, Result};

pub const UNIT_NAME: &str = "conky-studio.service";
const DESKTOP_NAME: &str = "conky-studio.desktop";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Systemd,
    Xdg,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Method::Systemd => f.write_str(&tr!("systemd (user service)")),
            Method::Xdg => f.write_str("XDG autostart (.desktop)"),
        }
    }
}

/// État du démarrage automatique.
#[derive(Debug, Clone)]
pub struct Status {
    /// Fichier du service systemd, s'il existe.
    pub unit_file: Option<PathBuf>,
    /// Réponse de `systemctl --user is-enabled` (ex. « enabled », « disabled »).
    pub unit_state: Option<String>,
    /// Fichier `.desktop`, s'il existe.
    pub desktop_file: Option<PathBuf>,
    /// Programme lancé par la méthode installée, et s'il existe toujours.
    pub exe: Option<(PathBuf, bool)>,
}

impl Status {
    pub fn is_enabled(&self) -> bool {
        self.unit_state.as_deref() == Some("enabled") || self.desktop_file.is_some()
    }
}

fn config_dir() -> Result<PathBuf> {
    dirs::config_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "config directory not found").into())
}

pub fn unit_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("systemd").join("user").join(UNIT_NAME))
}

pub fn desktop_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("autostart").join(DESKTOP_NAME))
}

/// Nom du programme en ligne de commande, lancé par le démarrage automatique.
pub const CLI_NAME: &str = "conky-studio";

/// Cherche le programme `conky-studio` : d'abord à côté de l'exécutable
/// courant (cas de l'interface graphique installée avec la CLI), puis dans le PATH.
pub fn find_cli() -> Option<PathBuf> {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.canonicalize().ok())
        .and_then(|exe| exe.parent().map(|d| d.join(CLI_NAME)));
    let in_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|d| d.join(CLI_NAME));
    sibling
        .into_iter()
        .chain(in_path)
        .find(|p| p.is_file())
        .map(|p| p.canonicalize().unwrap_or(p))
}

/// Méthode conseillée : systemd si la session graphique est gérée par systemd.
pub fn recommended_method() -> Method {
    let active = Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", "graphical-session.target"])
        .status()
        .is_ok_and(|s| s.success());
    if active { Method::Systemd } else { Method::Xdg }
}

/// Chemin de programme écrit dans un fichier de service ou `.desktop`.
///
/// On refuse les caractères qui demanderaient un échappement différent selon
/// le format (systemd, spécification Desktop Entry) plutôt que de risquer
/// une commande mal interprétée. Les espaces sont gérés par des guillemets.
fn quoted_exe(exe: &Path) -> Result<String> {
    let s = exe.to_str().ok_or_else(|| Error::UnsupportedPath(exe.to_owned()))?;
    let forbidden = |c: char| c.is_control() || matches!(c, '"' | '\'' | '\\' | '$' | '`' | '%' | ';');
    if !exe.is_absolute() || s.chars().any(forbidden) {
        return Err(Error::UnsupportedPath(exe.to_owned()));
    }
    Ok(if s.contains(' ') {
        format!("\"{s}\"")
    } else {
        s.to_owned()
    })
}

pub fn unit_content(exe: &Path) -> Result<String> {
    let exe = quoted_exe(exe)?;
    Ok(format!(
        "# Généré par conky-studio (`conky-studio autostart`).
[Unit]
Description=Widgets conky (conky-studio)
PartOf=graphical-session.target
After=graphical-session.target
Requisite=graphical-session.target

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart={exe} restore

[Install]
WantedBy=graphical-session.target
"
    ))
}

pub fn desktop_content(exe: &Path) -> Result<String> {
    let exe = quoted_exe(exe)?;
    Ok(format!(
        "# Généré par conky-studio (`conky-studio autostart`).
[Desktop Entry]
Type=Application
Name=conky-studio
Comment=Relance les widgets conky
Exec={exe} restore
NoDisplay=true
X-GNOME-Autostart-enabled=true
X-GNOME-Autostart-Delay=3
"
    ))
}

/// Retrouve le programme dans une ligne `ExecStart=` ou `Exec=`.
fn exe_from_file(content: &str) -> Option<PathBuf> {
    let line = content
        .lines()
        .find_map(|l| l.strip_prefix("ExecStart=").or_else(|| l.strip_prefix("Exec=")))?;
    let cmd = line.strip_suffix(" restore")?;
    Some(PathBuf::from(cmd.trim_matches('"')))
}

fn systemctl(args: &[&str]) -> Result<String> {
    let out = Command::new("systemctl").arg("--user").args(args).output()?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err(Error::Systemctl(format!(
            "systemctl --user {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

fn write_file(path: &Path, content: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, content)?;
    Ok(())
}

/// Active le démarrage automatique avec `exe` (chemin absolu de conky-studio).
/// Retire d'abord l'autre méthode pour ne jamais lancer `restore` deux fois.
/// Renvoie le fichier créé.
pub fn enable(method: Method, exe: &Path) -> Result<PathBuf> {
    disable()?;
    match method {
        Method::Systemd => {
            let path = unit_path()?;
            write_file(&path, &unit_content(exe)?)?;
            systemctl(&["daemon-reload"])?;
            systemctl(&["enable", UNIT_NAME])?;
            Ok(path)
        }
        Method::Xdg => {
            let path = desktop_path()?;
            write_file(&path, &desktop_content(exe)?)?;
            Ok(path)
        }
    }
}

/// Désactive les deux méthodes. Renvoie les fichiers supprimés.
pub fn disable() -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    let unit = unit_path()?;
    if unit.exists() {
        // Ne pas arrêter le service : ça tuerait les conky en cours.
        let _ = systemctl(&["disable", UNIT_NAME]);
        fs::remove_file(&unit)?;
        let _ = systemctl(&["daemon-reload"]);
        removed.push(unit);
    }
    let desktop = desktop_path()?;
    if desktop.exists() {
        fs::remove_file(&desktop)?;
        removed.push(desktop);
    }
    Ok(removed)
}

pub fn status() -> Result<Status> {
    let unit = unit_path()?;
    let desktop = desktop_path()?;
    let unit_file = unit.exists().then_some(unit);
    let desktop_file = desktop.exists().then_some(desktop);

    let unit_state = unit_file.as_ref().map(|_| {
        // `is-enabled` renvoie un code d'erreur pour « disabled » : on lit la sortie.
        Command::new("systemctl")
            .args(["--user", "is-enabled", UNIT_NAME])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_else(|_| "inconnu".into())
    });

    let exe = unit_file
        .iter()
        .chain(desktop_file.iter())
        .find_map(|p| fs::read_to_string(p).ok())
        .and_then(|c| exe_from_file(&c))
        .map(|p| {
            let exists = p.is_file();
            (p, exists)
        });

    Ok(Status {
        unit_file,
        unit_state,
        desktop_file,
        exe,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_runs_restore_as_oneshot() {
        let c = unit_content(Path::new("/home/u/.local/bin/conky-studio")).unwrap();
        assert!(c.contains("ExecStart=/home/u/.local/bin/conky-studio restore\n"));
        assert!(c.contains("Type=oneshot\nRemainAfterExit=yes"));
        assert!(c.contains("WantedBy=graphical-session.target"));
    }

    #[test]
    fn paths_with_spaces_are_quoted() {
        let c = desktop_content(Path::new("/home/u/mes outils/conky-studio")).unwrap();
        assert!(c.contains("Exec=\"/home/u/mes outils/conky-studio\" restore\n"));
        assert_eq!(
            exe_from_file(&c),
            Some(PathBuf::from("/home/u/mes outils/conky-studio"))
        );
    }

    #[test]
    fn dangerous_paths_are_refused() {
        for p in [
            "/a/$HOME/x",
            "/a/b;rm",
            "/a/\"b",
            "/a/%f",
            "relatif/conky-studio",
            "/a/b\nc",
        ] {
            assert!(
                matches!(quoted_exe(Path::new(p)), Err(Error::UnsupportedPath(_))),
                "{p:?} devrait être refusé"
            );
        }
    }

    #[test]
    fn exe_is_read_back_from_unit() {
        let c = unit_content(Path::new("/usr/bin/conky-studio")).unwrap();
        assert_eq!(exe_from_file(&c), Some(PathBuf::from("/usr/bin/conky-studio")));
    }
}
