//! Uygulama veri dizinleri. `DIZIN_DATA_DIR` / `DIZIN_MODELS_DIR` ile geçersiz kılınabilir.

use std::path::PathBuf;

pub const APP_DIR_NAME: &str = "Dizin";

/// macOS: ~/Library/Application Support/Dizin · Windows: %LOCALAPPDATA%\Dizin · Linux: $XDG_DATA_HOME/Dizin
pub fn app_data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("DIZIN_DATA_DIR") {
        return PathBuf::from(p);
    }
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_DIR_NAME)
}

pub fn models_dir() -> PathBuf {
    std::env::var("DIZIN_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| app_data_dir().join("models"))
}

pub fn logs_dir() -> PathBuf {
    app_data_dir().join("logs")
}
