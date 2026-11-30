//! Tek sidecar yaşam döngüsü (spec §6.3): ilk ihtiyaçta başlar, 5 dk boşta durur, uygulama kapanınca durur.
//! Sidecar (tokio::process) yalnızca Tauri runtime'ında yaşar; başka iş parçacıkları `client()` ile istemci klonu alır.

use crate::settings::Settings;
use anyhow::{Result, anyhow};
use dizin_ai::AiClient;
use dizin_core::Profile;
use dizin_models::ModelManager;
use dizin_pipeline::AiSession;
use serde::Serialize;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub const IDLE_STOP: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Serialize)]
pub struct AiState {
    pub state: String, // off | starting | ready | stopped | error
    pub profile: Profile,
    pub message: Option<String>,
}

pub struct AiManager {
    pub mm: ModelManager,
    app: AppHandle,
    settings: Arc<RwLock<Settings>>,
    session: Arc<tokio::sync::Mutex<Option<AiSession>>>,
    last_used: Mutex<Instant>,
    state: RwLock<AiState>,
    log_path: std::path::PathBuf,
}

impl AiManager {
    pub fn new(app: AppHandle, mm: ModelManager, settings: Arc<RwLock<Settings>>) -> Self {
        let profile = Self::profile_for(&mm, &settings.read().unwrap());
        let log_path = dizin_core::paths::logs_dir().join("llama-server.log");
        // Önceki uygulama örneğinden (çökme, SIGKILL, dev yeniden derleme) kalan yetim sidecar'lar: bellek yer, takas doldurur.
        // sidecar.json'daki canlı oturum (CLI paylaşımı) korunur.
        if let Some(bin) = mm.sidecar_path() {
            let keep = std::fs::read_to_string(dizin_pipeline::ai::sidecar_info_path())
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v.get("pid").and_then(|p| p.as_u64()).map(|p| p as u32))
                .filter(|p| *p > 0);
            let n = dizin_models::kill_orphans(&bin, keep);
            if n > 0 {
                tracing::warn!("{n} yetim llama-server süreci kapatıldı");
            }
        }
        Self {
            mm,
            app,
            settings,
            session: Arc::new(tokio::sync::Mutex::new(None)),
            last_used: Mutex::new(Instant::now()),
            state: RwLock::new(AiState { state: "off".into(), profile, message: None }),
            log_path,
        }
    }

    pub fn profile_for(mm: &ModelManager, s: &Settings) -> Profile {
        if !s.ai_enabled {
            return Profile::Klasik;
        }
        s.profile_override.unwrap_or_else(|| mm.detect_profile())
    }

    pub fn profile(&self) -> Profile {
        Self::profile_for(&self.mm, &self.settings.read().unwrap())
    }

    pub fn state(&self) -> AiState {
        self.state.read().unwrap().clone()
    }

    fn set_state(&self, state: &str, message: Option<String>) {
        let st = AiState { state: state.into(), profile: self.profile(), message };
        *self.state.write().unwrap() = st.clone();
        let _ = self.app.emit("ai-status", &st);
    }

    /// AI kullanılabilir mi (profil Klasik değil, modeller ve sidecar var).
    pub fn available(&self) -> bool {
        let p = self.profile();
        p != Profile::Klasik && self.mm.all_present(p) && self.mm.sidecar_path().is_some()
    }

    /// Oturum yoksa başlatır; istemci klonu döner. Her runtime'dan çağrılabilir (sidecar işi Tauri runtime'ına atlanır).
    pub async fn client(self: &Arc<Self>) -> Result<AiClient> {
        if !self.available() {
            return Err(anyhow!("AI kullanılamıyor (profil/model/sidecar)"));
        }
        *self.last_used.lock().unwrap() = Instant::now();
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.ensure_session_inner().await }).await.map_err(|e| anyhow!("join: {e}"))?
    }

    async fn ensure_session_inner(self: Arc<Self>) -> Result<AiClient> {
        let mut guard = self.session.lock().await;
        if let Some(s) = guard.as_ref() {
            if s.profile == self.profile() {
                return Ok(s.client.clone());
            }
            // Profil değişti → yeniden başlat
            if let Some(old) = guard.take() {
                old.close().await;
            }
        }
        self.set_state("starting", None);
        match AiSession::start(&self.mm, self.profile(), Some(self.log_path.clone())).await {
            Ok(s) => {
                let client = s.client.clone();
                if let Err(e) = dizin_pipeline::write_sidecar_info(&s.info()) {
                    tracing::warn!("sidecar.json yazılamadı: {e:#}");
                }
                *guard = Some(s);
                self.set_state("ready", None);
                Ok(client)
            }
            Err(e) => {
                self.set_state("error", Some(format!("{e:#}")));
                Err(e)
            }
        }
    }

    pub async fn stop(self: &Arc<Self>) {
        let me = self.clone();
        let _ = tauri::async_runtime::spawn(async move {
            let mut guard = me.session.lock().await;
            if let Some(s) = guard.take() {
                s.close().await;
                dizin_pipeline::remove_sidecar_info();
                me.set_state("stopped", None);
            }
        })
        .await;
    }

    pub async fn restart(self: &Arc<Self>) -> Result<()> {
        self.stop().await;
        self.client().await.map(|_| ())
    }

    /// Boşta durdurma döngüsü (Tauri runtime'ında çalışır).
    pub fn spawn_idle_loop(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let idle = me.last_used.lock().unwrap().elapsed();
                if idle >= IDLE_STOP {
                    let mut guard = me.session.lock().await;
                    if let Some(s) = guard.take() {
                        s.close().await;
                        dizin_pipeline::remove_sidecar_info();
                        me.set_state("stopped", Some("5 dk boşta".into()));
                    }
                }
            }
        });
    }
}
