use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),

    #[error("conky est introuvable dans le PATH (installe-le avec `sudo dnf install conky`)")]
    ConkyNotFound,

    #[error("aucun thème ne correspond à « {0} »")]
    ThemeNotFound(String),

    #[error("plusieurs thèmes correspondent à « {query} » : {}", .candidates.join(", "))]
    AmbiguousTheme {
        query: String,
        candidates: Vec<String>,
    },

    #[error("le thème « {0} » est déjà lancé")]
    AlreadyRunning(String),

    #[error("fichier de réglages invalide ({}) : {message}", .path.display())]
    InvalidSettings { path: PathBuf, message: String },

    #[error("chemin non pris en charge pour le démarrage automatique : {}", .0.display())]
    UnsupportedPath(PathBuf),

    #[error("échec de systemctl : {0}")]
    Systemctl(String),

    #[error("conky ne s'est pas arrêté à temps (PID {0})")]
    StopTimeout(u32),

    #[error("conky s'est arrêté juste après son lancement (voir le journal : {})", .log.display())]
    ConkyExited { log: PathBuf },
}

pub type Result<T> = std::result::Result<T, Error>;
