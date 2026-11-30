//! PDFium'a bağlanma (spec §5, §8 [2], §12). Kütüphane uygulamayla birlikte paketlenir
//! (`scripts/fetch-pdfium.sh`, manifest `pdfium` bölümü); `pdfium-render` çalışma anında dlopen eder.
//!
//! Konum sırası: [`configure`] ile verilen dizin → `DIZIN_PDFIUM_DIR` → `<app data>/bin` →
//! (yalnızca debug derlemede) repo içindeki `apps/desktop/src-tauri/binaries`.
//!
//! İki tuzak:
//! - `pdfium-render` bindings'i süreç-global tutar; `Pdfium` süreç başına yalnızca bir kez
//!   oluşturulabilir (ikincisi assert ile panikler). Bu yüzden tek bir `OnceLock` var.
//! - PDFium iş parçacığı güvenli DEĞİLDİR ve 0.9'daki `thread_safe` özelliği yalnızca `Send`/`Sync`
//!   işaretler, çağrıları kilitlemez. Tüm PDFium işi [`with`] üzerinden tek bir mutex'le sıralanır.

use anyhow::{Result, anyhow};
use pdfium_render::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};

/// Kütüphane bulunamadığında dönen hata. `extract` bunu yakalayıp meta'ya `needs_pdfium: true` yazar;
/// AI olmadan çalışma ilkesi gereği PDF'ler atlanır, pipeline durmaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfiumMissing;

impl std::fmt::Display for PdfiumMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("pdfium kütüphanesi yok (DIZIN_PDFIUM_DIR)")
    }
}

impl std::error::Error for PdfiumMissing {}

static CONFIGURED_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);
static INSTANCE: OnceLock<Pdfium> = OnceLock::new();
/// Hem bağlanmayı hem de tüm PDFium çağrılarını sıralar.
static LOCK: Mutex<()> = Mutex::new(());

/// Kütüphane dizinini ayarlar. İlk PDF çıkarımından önce çağrılmalı; kütüphane bir kez bağlandıktan
/// sonra etkisizdir.
pub fn configure(dir: &Path) {
    let mut g = CONFIGURED_DIR.write().unwrap_or_else(|e| e.into_inner());
    *g = Some(dir.to_path_buf());
}

/// Aday dizinler, öncelik sırasıyla.
fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::with_capacity(4);
    if let Some(d) = CONFIGURED_DIR.read().unwrap_or_else(|e| e.into_inner()).clone() {
        dirs.push(d);
    }
    if let Some(d) = std::env::var_os("DIZIN_PDFIUM_DIR") {
        dirs.push(PathBuf::from(d));
    }
    dirs.push(dizin_core::paths::app_data_dir().join("bin"));
    // Paketlenmiş uygulama: macOS Dizin.app/Contents/Frameworks (Tauri `frameworks`), diğerlerinde yürütülebilirin dizini.
    // 3 Eyl 2026 (0.1.1): pakette PDF'ler "pdfium kütüphanesi yok" ile düşüyordu; yalnızca durum ekranı Frameworks'e bakıyordu.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        if cfg!(target_os = "macos")
            && let Some(contents) = dir.parent()
        {
            dirs.push(contents.join("Frameworks"));
        }
        dirs.push(dir.to_path_buf());
    }
    if cfg!(debug_assertions) {
        dirs.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/src-tauri/binaries")));
    }
    dirs
}

/// Verilen dizinlerde platforma özgü kütüphane dosyasını (`libpdfium.dylib` / `pdfium.dll` /
/// `libpdfium.so`) arar; bulunan ilkinin tam yolunu döndürür.
pub fn library_path_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().map(Pdfium::pdfium_platform_library_name_at_path).find(|p| p.is_file())
}

/// Kütüphanenin bulunacağı yol (aday dizinlerden ilki), yoksa `None`.
pub fn library_path() -> Option<PathBuf> {
    library_path_in(&candidate_dirs())
}

/// Kütüphane bağlı mı ya da bağlanabilecek bir konumda mı? Bağlanmayı tetiklemez.
pub fn available() -> bool {
    INSTANCE.get().is_some() || library_path().is_some()
}

/// `LOCK` tutulurken çağrılır: bağlıysa döndürür, değilse bağlar. Yükleme hatası kalıcı değildir;
/// bir sonraki çağrı yeniden dener.
fn bind() -> Result<&'static Pdfium> {
    if let Some(p) = INSTANCE.get() {
        return Ok(p);
    }
    let path = library_path().ok_or(PdfiumMissing)?;
    let bindings = Pdfium::bind_to_library(&path).map_err(|e| anyhow!("pdfium yüklenemedi ({}): {e}", path.display()))?;
    Ok(INSTANCE.get_or_init(|| Pdfium::new(bindings)))
}

/// PDFium ile yapılacak tüm iş bu kapanış içinde, süreç genelinde sıralı olarak çalışır.
/// Kütüphane yoksa [`PdfiumMissing`] (anyhow içinde) döner.
pub fn with<R>(f: impl FnOnce(&Pdfium) -> R) -> Result<R> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pdfium = bind()?;
    Ok(f(pdfium))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_library_message_is_stable() {
        assert_eq!(PdfiumMissing.to_string(), "pdfium kütüphanesi yok (DIZIN_PDFIUM_DIR)");
        let e: anyhow::Error = PdfiumMissing.into();
        assert!(e.downcast_ref::<PdfiumMissing>().is_some());
    }

    #[test]
    fn library_path_in_empty_or_bogus_dirs_is_none() {
        assert!(library_path_in(&[]).is_none());
        assert!(library_path_in(&[PathBuf::from("/nonexistent/dizin-pdfium")]).is_none());
    }
}
