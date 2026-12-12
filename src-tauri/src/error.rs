use serde::{Serialize, Serializer};

pub type Result<T> = std::result::Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Logbook can't use its database: {0}")]
    DatabaseUnavailable(String),
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("This data was saved by a newer version of Logbook (schema {found}, this version knows {known}). Update Logbook to open it.")]
    SchemaTooNew { found: usize, known: usize },
    #[error("{message}")]
    InvalidSetting {
        field: &'static str,
        message: String,
    },
    #[error("Couldn't store the setting: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Git: {}", .0.message())]
    Git(#[from] git2::Error),
    #[error("That stopped unexpectedly.")]
    ScanStopped,
    #[error("{0}")]
    Watch(#[from] notify::Error),
    #[error("{0}")]
    Pattern(#[from] regex::Error),
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("Couldn't open the folder: {0}")]
    OpenFolder(#[from] tauri_plugin_opener::Error),
    #[error("Couldn't use the system's keychain: {0}")]
    Keychain(#[from] keyring::Error),
    #[error("Couldn't change what starts with the computer: {0}")]
    Autostart(#[from] tauri_plugin_autostart::Error),
    #[error("Zip file: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("{0}")]
    Tauri(#[from] tauri::Error),
}

/// The UI receives the message as a plain string.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
