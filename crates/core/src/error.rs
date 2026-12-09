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

    #[error("conky s'est arrêté juste après son lancement (voir le journal : {})", .log.display())]
    ConkyExited { log: PathBuf },
}

pub type Result<T> = std::result::Result<T, Error>;
