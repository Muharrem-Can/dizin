//! Kullanıcı ayarları: indeks DB'sindeki `meta` tablosunda JSON (`settings` anahtarı). IPC sözleşmesi `Settings` ile birebir.

use dizin_core::Profile;
use dizin_index::Index;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub profile_override: Option<Profile>,
    pub ai_enabled: bool,
    pub watch_enabled: bool,
    pub extra_ignore_globs: Vec<String>,
    pub language: String,
    pub battery_pause: bool,
    /// `DEFAULT_USER_IGNORE_GLOBS` hangi sürüme kadar listeye eklendi (0 = hiç). Kullanıcının sildiği satırlar geri gelmez;
    /// sürüm artınca yalnızca yeni kalıplar eklenir.
    #[serde(default)]
    pub ignore_seed: u32,
    /// AI aşamalarının makineye yükü: "low" (1 eşzamanlı istek, %50 görev döngüsü), "balanced" (2), "high" (4).
    #[serde(default = "default_intensity")]
    pub ai_intensity: String,
    /// Embedding/etiketleme yalnızca kullanıcı 2 dk boyunca girdi vermediyse çalışır; dönünce parti sonunda durur.
    #[serde(default)]
    pub ai_only_when_idle: bool,
    /// Görsellerde yazı tanıma (macOS Apple Vision `dizin-ocr`); metin arama ve etiketlemeye girer.
    #[serde(default = "default_true")]
    pub ocr_enabled: bool,
    /// Var olan görseller OCR için bir kez kuyruğa alındı mı (0 = hayır).
    #[serde(default)]
    pub ocr_seed: u32,
    /// Telefondan bağlanma (yerel ağ HTTP servisi). Varsayılan kapalı. Eşleşmiş cihazlar `meta.remote_devices`'ta
    /// (ayarlarla birlikte arayüze gitmez; anahtarlar yalnızca Rust'ta).
    #[serde(default)]
    pub remote_enabled: bool,
    #[serde(default = "default_remote_port")]
    pub remote_port: u16,
}

fn default_remote_port() -> u16 {
    7474
}

fn default_true() -> bool {
    true
}

pub const OCR_SEED: u32 = 1;

fn default_intensity() -> String {
    "balanced".into()
}

/// Tohum sürümü: listeye kalıp ekleyince artır.
pub const IGNORE_SEED: u32 = 1;

impl Default for Settings {
    fn default() -> Self {
        Self {
            profile_override: None,
            ai_enabled: true,
            watch_enabled: true,
            extra_ignore_globs: dizin_scan::DEFAULT_USER_IGNORE_GLOBS.iter().map(|g| g.to_string()).collect(),
            language: "tr".into(),
            battery_pause: true,
            ignore_seed: IGNORE_SEED,
            ai_intensity: default_intensity(),
            ai_only_when_idle: false,
            ocr_enabled: true,
            ocr_seed: 0,
            remote_enabled: false,
            remote_port: default_remote_port(),
        }
    }
}

const KEY: &str = "settings";

pub fn load(idx: &Index) -> Settings {
    let mut s: Settings = idx.get_meta(KEY).ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let changed = seed_ignore_globs(&mut s);
    // Geliştirme/test: DIZIN_REMOTE=1 telefon servisini açar (kaydedilmez); DIZIN_REMOTE_TOKEN sabit cihaz anahtarı (remote.rs)
    if std::env::var("DIZIN_REMOTE").map(|v| v == "1").unwrap_or(false) {
        s.remote_enabled = true;
    }
    if changed
        && let Err(e) = save(idx, &s)
    {
        tracing::warn!("ayar tohumu kaydedilemedi: {e:#}");
    }
    s
}

/// Eski ayarlara eksik varsayılan kalıpları ekler; değişiklik olduysa `true`.
pub fn seed_ignore_globs(s: &mut Settings) -> bool {
    if s.ignore_seed >= IGNORE_SEED {
        return false;
    }
    for g in dizin_scan::DEFAULT_USER_IGNORE_GLOBS {
        if !s.extra_ignore_globs.iter().any(|x| x == g) {
            s.extra_ignore_globs.push((*g).to_string());
        }
    }
    s.ignore_seed = IGNORE_SEED;
    true
}


pub fn save(idx: &Index, s: &Settings) -> anyhow::Result<()> {
    idx.set_meta(KEY, &serde_json::to_string(s)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_old_settings_once_and_keeps_user_edits() {
        let mut s = Settings { extra_ignore_globs: vec!["**/foo/**".into()], ignore_seed: 0, ..Settings::default() };
        assert!(seed_ignore_globs(&mut s));
        assert!(s.extra_ignore_globs.contains(&"*.py".to_string()));
        assert_eq!(s.extra_ignore_globs[0], "**/foo/**");
        // Kullanıcı bir satırı sildi; tohum sürümü aynı → geri gelmez
        s.extra_ignore_globs.retain(|g| g != "*.py");
        assert!(!seed_ignore_globs(&mut s));
        assert!(!s.extra_ignore_globs.contains(&"*.py".to_string()));
    }
}
