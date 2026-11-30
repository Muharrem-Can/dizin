use anyhow::{Context, Result};
use dizin_ai::AiClient;
use dizin_models::{Manifest, Sidecar, SidecarConfig, sidecar};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(clap::Args, Clone, Debug)]
pub struct Common {
    /// Model dizini (varsayılan: <app_data>/models)
    #[arg(long, global = true, env = "DIZIN_MODELS_DIR")]
    pub models_dir: Option<PathBuf>,
    /// llama-server binary yolu (varsayılan: <app_data>/bin/llama-server-<triple>)
    #[arg(long, global = true, env = "DIZIN_LLAMA_SERVER")]
    pub llama_server: Option<PathBuf>,
    #[arg(long, global = true, default_value = "qwen3.5-2b")]
    pub chat_model: String,
    #[arg(long, global = true, default_value = "embeddinggemma-300m")]
    pub embed_model: String,
    /// MRL kesme boyutu (Lite 256, Plus 768)
    #[arg(long, global = true, default_value_t = 256)]
    pub embed_dim: usize,
    #[arg(long, global = true, default_value_t = 99)]
    pub gpu_layers: u32,
    /// Sidecar stdout/stderr log dosyası
    #[arg(long, global = true)]
    pub log: Option<PathBuf>,
}

pub fn expand_tilde(p: &Path) -> PathBuf {
    if let Ok(rest) = p.strip_prefix("~")
        && let Some(home) = dirs_home() {
            return home.join(rest);
        }
    p.to_path_buf()
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

impl Common {
    pub fn models_dir(&self) -> PathBuf {
        self.models_dir.clone().map(|p| expand_tilde(&p)).unwrap_or_else(dizin_core::paths::models_dir)
    }

    pub fn binary(&self) -> PathBuf {
        self.llama_server
            .clone()
            .map(|p| expand_tilde(&p))
            .unwrap_or_else(|| sidecar::default_binary_path(&dizin_core::paths::app_data_dir()))
    }

    pub fn sidecar_config(&self, manifest: &Manifest) -> Result<SidecarConfig> {
        let mut models = Vec::new();
        for id in [&self.embed_model, &self.chat_model] {
            models.push(manifest.model(id).with_context(|| format!("manifest'te model yok: {id}"))?.clone());
        }
        let models_dir = self.models_dir();
        let binary = self.binary();
        let lib_dir = binary.parent().map(|d| d.to_path_buf());
        Ok(SidecarConfig {
            binary,
            lib_dir,
            presets_path: models_dir.join("presets.ini"),
            models_dir,
            models,
            max_models: 2,
            gpu_layers: self.gpu_layers,
            log_path: Some(self.log.clone().unwrap_or_else(|| dizin_core::paths::logs_dir().join("llama-server.log"))),
        })
    }

    /// Sidecar'ı başlatır, /health bekler, istemciyi döndürür.
    pub async fn start(&self, manifest: &Manifest) -> Result<(Sidecar, AiClient, Duration)> {
        let cfg = self.sidecar_config(manifest)?;
        let mut sc = Sidecar::spawn(&cfg).await?;
        let ready = sc.wait_ready(Duration::from_secs(30)).await?;
        let client = AiClient::new(sc.base_url(), sc.api_key.clone(), &self.embed_model, &self.chat_model, self.embed_dim)?;
        Ok((sc, client, ready))
    }
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn mb(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}
