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

    #[error("chemin refusé (caractère de contrôle) : {}", .0.display())]
    ControlCharInPath(PathBuf),

    #[error("dossier temporaire non sûr (pas à toi, partagé ou lien symbolique) : {}", .0.display())]
    UnsafeRuntimeDir(PathBuf),

    #[error("échec de systemctl : {0}")]
    Systemctl(String),

    #[error("format non pris en charge : {} (attendu : zip, tar, tar.gz, tar.bz2, tar.xz, 7z, dossier ou config conky)", .0.display())]
    UnsupportedArchive(PathBuf),

    #[error("archive refusée : chemin dangereux « {0} »")]
    UnsafeArchive(String),

    #[error("archive trop volumineuse (limite : 256 Mio décompressés, 64 Mio par fichier, 20 000 fichiers)")]
    ArchiveTooLarge,

    #[error("archive illisible : {0}")]
    Archive(String),

    #[error("aucune configuration conky trouvée dans ce thème")]
    NoConfigFound,

    #[error("conversion impossible : {0}")]
    Convert(String),

    #[error("ce thème n'a pas été importé par conky-studio : {0}")]
    NotImported(String),

    #[error("conky ne s'est pas arrêté à temps (PID {0})")]
    StopTimeout(u32),

    #[error("conky s'est arrêté juste après son lancement (voir le journal : {})", .log.display())]
    ConkyExited { log: PathBuf },
}

pub type Result<T> = std::result::Result<T, Error>;
