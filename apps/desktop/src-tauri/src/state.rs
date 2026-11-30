//! Uygulama durumu: okuyucu bağlantı (komutlar), indeksleyici kanalı, AI yöneticisi, ayarlar, izleyici.

use crate::ai_manager::AiManager;
use crate::indexer::{IndexProgress, Indexer};
use crate::settings::Settings;
use dizin_index::Index;
use dizin_scan::WatchHandle;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, RwLock};

pub struct AppState {
    pub db_path: std::path::PathBuf,
    /// Komutların okuyucu bağlantısı (WAL: yazıcıyla eşzamanlı). Kilit await üzerinden tutulmaz.
    pub reader: Mutex<Index>,
    pub indexer: Indexer,
    pub ai: Arc<AiManager>,
    pub settings: Arc<RwLock<Settings>>,
    pub progress: Arc<RwLock<Option<IndexProgress>>>,
    pub watcher: Mutex<Option<WatchHandle>>,
    /// Kaldırılması istenen, indeksleyicinin henüz silmediği kökler (indexer ile paylaşılır).
    pub removing: Arc<Mutex<HashSet<i64>>>,
    /// Yerel ağ servisi (telefon): çalışıyorsa kapatma kolu
    pub remote: Mutex<Option<crate::remote::RemoteHandle>>,
    /// Süren telefon eşleşmesi (6 haneli kod, 2 dk)
    pub pairing: Mutex<Option<crate::remote::Pairing>>,
    /// Uygulama olaylarının (index-progress vb.) SSE yayını
    pub event_bus: tokio::sync::broadcast::Sender<(String, String)>,
    pub models_downloading: Mutex<bool>,
}
