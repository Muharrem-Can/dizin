//! Model Manager: manifest, dosya doğrulama, indirme, PDFium yerleşimi, llama-server sidecar yaşam döngüsü.

pub mod download;
pub mod manager;
pub mod manifest;
pub mod sidecar;
pub mod verify;

pub use download::{Progress, download_file};
pub use manager::ModelManager;
pub use manifest::{LlamaServerSpec, Manifest, ModelSpec, PdfiumSpec, Role};
pub use sidecar::{Sidecar, SidecarConfig, kill_orphans};
pub use verify::{ModelStatus, sha256_file, verify};

/// Derleme hedefinin Tauri sidecar adlandırmasında kullanılan target triple'ı.
pub fn host_triple() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "x86_64-apple-darwin"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "x86_64-unknown-linux-gnu"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "aarch64-unknown-linux-gnu"
    } else {
        "unknown"
    }
}

/// Sidecar binary'nin platforma göre dosya adı (`llama-server-<triple>[.exe]`).
pub fn sidecar_file_name() -> String {
    let ext = if cfg!(target_os = "windows") { ".exe" } else { "" };
    format!("llama-server-{}{}", host_triple(), ext)
}
