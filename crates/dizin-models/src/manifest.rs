//! `models/manifest.json` — model, sidecar ve PDFium sürümlerinin tek kaynağı.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Embedding,
    Chat,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSpec {
    pub id: String,
    pub role: Role,
    pub file: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub profiles: Vec<String>,
    pub ctx_size: u32,
    /// presets.ini'ye olduğu gibi yazılan ek llama-server bayrakları (`temp`, `top-p`...).
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlamaServerSpec {
    pub tag: String,
    pub base_url: String,
    /// target-triple → release asset adı
    pub assets: BTreeMap<String, String>,
}

/// PDFium paylaşımlı kütüphanesi (bblanchon/pdfium-binaries). Arşiv düzeni: `lib/libpdfium.dylib`,
/// `lib/libpdfium.so`, `bin/pdfium.dll`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfiumSpec {
    pub tag: String,
    pub base_url: String,
    /// target-triple → release asset adı (`.tgz`; Windows'ta `.zip` de olabilir)
    pub assets: BTreeMap<String, String>,
    /// target-triple → arşivden çıkarılacak kütüphane dosya adı
    pub library: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub llama_server: LlamaServerSpec,
    /// Eski manifestlerde yok; `None` ise PDFium indirilemez, PDF'ler `needs_pdfium` ile atlanır.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdfium: Option<PdfiumSpec>,
    pub models: Vec<ModelSpec>,
}

impl Manifest {
    /// Derleme anında gömülen manifest.
    pub fn embedded() -> Manifest {
        serde_json::from_str(include_str!("../../../models/manifest.json")).expect("gömülü manifest geçersiz")
    }

    pub fn load(path: &Path) -> anyhow::Result<Manifest> {
        let s = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&s)?)
    }

    pub fn model(&self, id: &str) -> Option<&ModelSpec> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn models_for_profile(&self, profile: &str) -> Vec<&ModelSpec> {
        self.models.iter().filter(|m| m.profiles.iter().any(|p| p == profile)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_manifest_parses() {
        let m = Manifest::embedded();
        assert!(m.model("embeddinggemma-300m").is_some());
        assert_eq!(m.model("qwen3.5-0.8b").unwrap().role, Role::Chat);
        assert!(m.llama_server.assets.contains_key("aarch64-apple-darwin"));
    }

    #[test]
    fn embedded_manifest_has_pdfium() {
        let m = Manifest::embedded();
        let p = m.pdfium.expect("pdfium bölümü");
        assert!(p.assets.contains_key("aarch64-apple-darwin"));
        assert_eq!(p.library["aarch64-apple-darwin"], "libpdfium.dylib");
        assert_eq!(p.library["x86_64-pc-windows-msvc"], "pdfium.dll");
    }

    #[test]
    fn manifest_without_pdfium_parses() {
        let json = r#"{"schema":1,"llama_server":{"tag":"b1","base_url":"http://x/","assets":{}},"models":[]}"#;
        let m: Manifest = serde_json::from_str(json).unwrap();
        assert!(m.pdfium.is_none());
    }
}
