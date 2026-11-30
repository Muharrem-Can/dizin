//! IPC komutları — `src/lib/ipc-contract.ts` ile birebir.

use crate::ai_manager::AiState;
use crate::indexer::{IndexProgress, IndexerCmd};
use crate::settings::{self, Settings};
use crate::state::AppState;
use dizin_core::Profile;
use dizin_index::{FileRow, Label, Root, SearchOptions, Stats};
use dizin_models::{ModelStatus, Progress};
use dizin_search::{Chip, HybridWeights};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

pub type CmdResult<T> = Result<T, String>;

pub fn err<E: std::fmt::Display>(e: E) -> String {
    format!("{e}")
}

// ---------- tipler ----------

#[derive(Clone, Serialize)]
pub struct Hit {
    pub file: FileRow,
    pub title: Option<String>,
    pub snippet: Option<String>,
    pub score: f64,
    pub rank_fts: Option<usize>,
    pub rank_vec: Option<usize>,
    pub label: Option<Label>,
}

#[derive(Serialize)]
pub struct SearchResponse {
    pub query: String,
    pub text: String,
    pub chips: Vec<Chip>,
    pub mode: String,
    pub hits: Vec<Hit>,
    pub ms: u128,
}

#[derive(Deserialize, Default)]
pub struct SearchOpts {
    pub limit: Option<usize>,
    pub mode: Option<String>,
    pub typing: Option<bool>,
    pub exclude_chips: Option<Vec<usize>>,
    /// Kenar çubuğundan seçilen etiket: sorgudan bağımsız kesin filtre. Metindeki kategori ipuçları çip olmaktan
    /// çıkar ve sözcük olarak sorguya geri döner ("fatura" yazıp Fotoğraflar'ı seçmek: fotoğraf etiketli, 'fatura' geçen).
    pub category: Option<String>,
}

#[derive(Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub role: String,
    pub file: String,
    pub size_mb: u64,
    pub status: String,
}

#[derive(Serialize)]
pub struct QueueCounts {
    pub extract: i64,
    pub embed: i64,
    pub label: i64,
}

#[derive(Serialize)]
pub struct AppStateDto {
    pub version: String,
    pub first_run: bool,
    pub roots: Vec<Root>,
    pub profile: Profile,
    pub profile_source: String,
    pub models: Vec<ModelInfo>,
    pub models_ready: bool,
    pub sidecar_found: bool,
    pub pdfium_found: bool,
    /// macOS OCR yardımcısı (`dizin-ocr`) bulundu
    pub ocr_found: bool,
    pub ai: AiState,
    pub stats: Stats,
    pub queue: QueueCounts,
    pub indexing: Option<IndexProgress>,
    /// Kaldırılması istenmiş, henüz silinmemiş kökler (UI "Kaldırılıyor…")
    pub removing_root_ids: Vec<i64>,
    pub settings: Settings,
    /// Ayarlar › "Varsayılanlara dön" için tohum listesi
    pub default_ignore_globs: Vec<String>,
}

#[derive(Serialize)]
pub struct Preview {
    pub file: FileRow,
    pub title: Option<String>,
    pub text_excerpt: Option<String>,
    pub lang: Option<String>,
    pub page_count: Option<i64>,
    pub exif: Option<serde_json::Value>,
    pub labels: Vec<Label>,
    pub has_embedding: bool,
    pub image_src: Option<String>,
}

#[derive(Serialize)]
pub struct FolderEntry {
    pub name: String,
    pub rel_path: String,
    pub file_count: i64,
}

#[derive(Serialize)]
pub struct FolderListing {
    pub root: Root,
    pub prefix: String,
    pub dirs: Vec<FolderEntry>,
    pub files: Vec<Hit>,
}

#[derive(Serialize, Clone)]
pub struct ModelsProgress {
    pub id: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub done: bool,
    pub error: Option<String>,
}

// ---------- yardımcılar ----------

/// Model listesi hedef profile göre: AI kapalıysa/Klasik ise bile indirilecek profil (override veya otomatik; Klasik → Lite).
fn model_infos(state: &AppState) -> (Vec<ModelInfo>, bool) {
    let target = state.settings.read().ok().and_then(|s| s.profile_override).unwrap_or_else(|| state.ai.mm.detect_profile());
    let profile = if target == Profile::Klasik { Profile::Lite } else { target };
    let mut ready = true;
    let infos = state
        .ai
        .mm
        .status(profile)
        .unwrap_or_default()
        .into_iter()
        .map(|(spec, st)| {
            if !matches!(st, ModelStatus::Ok) {
                ready = false;
            }
            ModelInfo {
                id: spec.id,
                role: format!("{:?}", spec.role).to_lowercase(),
                file: spec.file,
                size_mb: spec.size / 1_048_576,
                status: match st {
                    ModelStatus::Ok => "Ok".into(),
                    ModelStatus::Missing => "Missing".into(),
                    ModelStatus::SizeMismatch { .. } => "SizeMismatch".into(),
                    ModelStatus::HashMismatch { .. } => "HashMismatch".into(),
                },
            }
        })
        .collect();
    (infos, ready)
}

/// Tauri `convertFileSrc` eşdeğeri (encodeURIComponent).
fn asset_url(path: &Path) -> String {
    let s = path.to_string_lossy();
    let mut enc = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')');
        if keep { enc.push(b as char) } else { enc.push_str(&format!("%{b:02X}")) }
    }
    if cfg!(windows) { format!("http://asset.localhost/{enc}") } else { format!("asset://localhost/{enc}") }
}

pub fn hit_from(idx: &dizin_index::Index, h: dizin_search::HybridHit) -> Hit {
    let label = idx.effective_label(h.file.id).ok().flatten();
    Hit { file: h.file, title: h.title, snippet: h.snippet, score: h.score, rank_fts: h.rank_fts, rank_vec: h.rank_vec, label }
}

fn hit_from_row(idx: &dizin_index::Index, f: FileRow) -> Hit {
    let label = idx.effective_label(f.id).ok().flatten();
    let title = idx.get_content(f.id).ok().flatten().and_then(|(t, _)| t);
    Hit { file: f, title, snippet: None, score: 0.0, rank_fts: None, rank_vec: None, label }
}

/// Kullanıcının kaldırdığı çipler: ifade sorguya geri döner, ilgili filtre sıfırlanır.
fn apply_excluded_chips(parsed: &mut dizin_search::ParsedQuery, excluded: &[usize]) {
    use dizin_search::ChipKind;
    let mut back = Vec::new();
    let mut keep = Vec::new();
    for (i, chip) in parsed.chips.drain(..).enumerate() {
        if excluded.contains(&i) {
            match chip.kind {
                ChipKind::Ext => parsed.filters.ext.clear(),
                ChipKind::Kind => parsed.filters.kinds.clear(),
                ChipKind::Date => { parsed.filters.modified_after_ms = None; parsed.filters.modified_before_ms = None; }
                ChipKind::Size => { parsed.filters.size_min = None; parsed.filters.size_max = None; }
                ChipKind::Path => { parsed.filters.path_prefix_fold = None; parsed.filters.root_id = None; parsed.root_hints.clear(); }
                ChipKind::Category => parsed.category_hints.retain(|c| c != &chip.label),
            }
            back.push(chip.source.clone());
        } else {
            keep.push(chip);
        }
    }
    parsed.chips = keep;
    if !back.is_empty() {
        parsed.text = format!("{} {}", parsed.text, back.join(" ")).trim().to_string();
    }
}

// ---------- komutlar ----------

#[tauri::command(rename_all = "snake_case")]
pub fn get_app_state(app: AppHandle, state: State<'_, AppState>) -> CmdResult<AppStateDto> {
    let idx = state.reader.lock().map_err(err)?;
    let roots = idx.roots().map_err(err)?;
    let stats = idx.stats().map_err(err)?;
    let queue = QueueCounts { extract: idx.pending_jobs("extract").unwrap_or(0), embed: idx.pending_jobs("embed").unwrap_or(0), label: idx.pending_jobs("label").unwrap_or(0) };
    drop(idx);
    let settings = state.settings.read().map_err(err)?.clone();
    let (models, models_ready) = model_infos(&state);
    Ok(AppStateDto {
        version: app.package_info().version.to_string(),
        first_run: roots.is_empty(),
        roots,
        profile: state.ai.profile(),
        profile_source: if settings.profile_override.is_some() { "user".into() } else { "auto".into() },
        models,
        models_ready,
        sidecar_found: state.ai.mm.sidecar_path().is_some(),
        pdfium_found: state.ai.mm.pdfium_available(),
        ocr_found: dizin_extract::ocr::available(),
        ai: state.ai.state(),
        stats,
        queue,
        indexing: state.progress.read().map_err(err)?.clone(),
        removing_root_ids: state.removing.lock().map_err(err)?.iter().copied().collect(),
        settings,
        default_ignore_globs: dizin_scan::DEFAULT_USER_IGNORE_GLOBS.iter().map(|g| g.to_string()).collect(),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub fn add_root(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<Root> {
    let p = PathBuf::from(&path);
    if !p.is_dir() {
        return Err(format!("klasör yok: {path}"));
    }
    let root = state.reader.lock().map_err(err)?.add_root(&p).map_err(err)?;
    let _ = app.asset_protocol_scope().allow_directory(&p, true);
    state.indexer.send(IndexerCmd::AddRoot(p));
    crate::restart_watcher(&app);
    Ok(root)
}

#[tauri::command(rename_all = "snake_case")]
pub fn remove_root(app: AppHandle, state: State<'_, AppState>, root_id: i64) -> CmdResult<()> {
    state.removing.lock().map_err(err)?.insert(root_id);
    // Sıra önemli: önce komut kuyruğa, sonra iptal — indeksleyici kesildiğinde RemoveRoot hazır olsun (öne alınır)
    state.indexer.send(IndexerCmd::RemoveRoot(root_id));
    state.indexer.cancel_current();
    let _ = app.emit("roots-changed", ());
    Ok(())
}

/// Süren indeksleme geçişini keser; otomatik işler (izleyici, AI kuyruğu) kullanıcı bir şey yapana kadar bekler.
#[tauri::command(rename_all = "snake_case")]
pub fn pause_indexing(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    state.indexer.pause();
    let p = IndexProgress::paused();
    *state.progress.write().map_err(err)? = Some(p.clone());
    let _ = app.emit("index-progress", &p);
    Ok(())
}

#[derive(Serialize)]
pub struct RemoteDeviceInfo {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen: i64,
}

#[derive(Serialize)]
pub struct RemotePairCode {
    pub code: String,
    pub name: String,
    pub expires_in: u64,
}

#[derive(Serialize)]
pub struct RemoteStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub ips: Vec<String>,
    /// QR'a girecek adres (ilk IP); anahtar içermez, eşleşme 6 haneli kodla yapılır
    pub url: Option<String>,
    pub devices: Vec<RemoteDeviceInfo>,
    /// Süren eşleşmenin kodu (bilgisayar ekranında gösterilir)
    pub pair_code: Option<RemotePairCode>,
}

#[tauri::command(rename_all = "snake_case")]
pub fn remote_status(state: State<'_, AppState>) -> CmdResult<RemoteStatus> {
    let (enabled, cfg_port) = {
        let s = state.settings.read().map_err(err)?;
        (s.remote_enabled, s.remote_port)
    };
    let (running, qr_secret) = {
        let g = state.remote.lock().map_err(err)?;
        (g.as_ref().map(|h| h.port), g.as_ref().map(|h| h.qr_secret.clone()).unwrap_or_default())
    };
    let ips = crate::remote::lan_ips();
    let port = running.unwrap_or(cfg_port);
    // QR: adres + gizli parça (yalnızca eşleşme başlatmaya yarar; cihaz anahtarı 6 haneli koddan sonra verilir)
    let url = ips.first().map(|ip| format!("http://{ip}:{port}/#pair={qr_secret}"));
    let devices = {
        let idx = state.reader.lock().map_err(err)?;
        crate::remote::load_devices(&idx).into_iter().map(|d| RemoteDeviceInfo { id: d.id, name: d.name, created_at: d.created_at, last_seen: d.last_seen }).collect()
    };
    let pair_code = state.pairing.lock().map_err(err)?.as_ref().filter(|p| !p.expired()).map(|p| RemotePairCode { code: p.code.clone(), name: p.name.clone(), expires_in: p.remaining_secs() });
    Ok(RemoteStatus { enabled, running: running.is_some(), port, ips, url, devices, pair_code })
}

/// Eşleşmiş cihazı çıkarır (`None` = tümü). Çıkarılan telefon bir sonraki istekte 401 alır ve yeniden eşleşmesi gerekir.
#[tauri::command(rename_all = "snake_case")]
pub fn remote_revoke_device(app: AppHandle, state: State<'_, AppState>, device_id: Option<String>) -> CmdResult<RemoteStatus> {
    {
        let idx = state.reader.lock().map_err(err)?;
        let mut devices = crate::remote::load_devices(&idx);
        match &device_id {
            Some(id) => devices.retain(|d| &d.id != id),
            None => devices.clear(),
        }
        crate::remote::save_devices(&idx, &devices).map_err(err)?;
    }
    let _ = app.emit("remote-devices-changed", ());
    remote_status(state)
}

/// Depolama temizliği (indeksleyici iş parçacığında; bitince `cleanup-done` olayı).
#[tauri::command(rename_all = "snake_case")]
pub fn db_cleanup(state: State<'_, AppState>) -> CmdResult<()> {
    // Süren AI/tarama partisi kesilir (kaldırmadaki gibi); kesilen iş temizlikten sonra Rescan(None) ile sürer
    state.indexer.send(IndexerCmd::Cleanup);
    state.indexer.cancel_current();
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn resume_indexing(state: State<'_, AppState>) -> CmdResult<()> {
    state.indexer.resume();
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn rescan(state: State<'_, AppState>, root_id: Option<i64>) -> CmdResult<()> {
    state.indexer.send(IndexerCmd::Rescan(root_id));
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn search(state: State<'_, AppState>, query: String, opts: SearchOpts) -> CmdResult<SearchResponse> {
    let t = Instant::now();
    let limit = opts.limit.unwrap_or(50).clamp(1, 500);
    let today = chrono::Local::now().date_naive();
    let mut parsed = dizin_search::parse_query(&query, today);
    if let Some(ex) = &opts.exclude_chips {
        apply_excluded_chips(&mut parsed, ex);
    }
    let mode = opts.mode.as_deref().unwrap_or("auto");
    let want_vec = mode != "fts" && !parsed.text.trim().is_empty();
    // Sorgu vektörü (await; okuyucu kilidi tutulmadan)
    let qv = if want_vec && state.ai.available() {
        match state.ai.client().await {
            Ok(client) => client.embed_query(&parsed.text).await.ok(),
            Err(_) => None,
        }
    } else {
        None
    };
    let fts_opts = SearchOptions { prefix_last: opts.typing.unwrap_or(false), or_fallback: false };
    let idx = state.reader.lock().map_err(err)?;
    // Kök ipucu → root_id; kategori ipucu → etiket varsa filtre
    if let Some(hint) = parsed.root_hints.first().cloned()
        && let Ok(Some(root)) = idx.root_by_folder_name(&dizin_core::text::tr_fold(&hint)) {
            parsed.filters.root_id = Some(root.id);
            parsed.filters.path_prefix_fold = None;
        }
    let category = opts.category.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
    if let Some(cat) = &category {
        let cat_chips: Vec<usize> = parsed.chips.iter().enumerate().filter(|(_, c)| c.kind == dizin_search::ChipKind::Category).map(|(i, _)| i).collect();
        if !cat_chips.is_empty() {
            apply_excluded_chips(&mut parsed, &cat_chips);
        }
        parsed.category_hints.clear();
        parsed.filters.categories = vec![cat.clone()];
    } else {
        parsed.filters.categories = parsed.category_hints.iter().filter(|c| idx.labels_count(c).unwrap_or(0) > 0).cloned().collect();
    }
    let (hits, used_mode): (Vec<Hit>, &str) = if parsed.text.trim().is_empty() && parsed.chips.is_empty() && category.is_none() {
        (idx.recent_files(limit).map_err(err)?.into_iter().map(|f| hit_from_row(&idx, f)).collect(), "list")
    } else if let Some(v) = &qv {
        let w = HybridWeights::default();
        (dizin_search::search_hybrid(&idx, &parsed.text, Some(v), &parsed.filters, limit, &w, &fts_opts).map_err(err)?.into_iter().map(|h| hit_from(&idx, h)).collect(), "hybrid")
    } else {
        (dizin_search::search_hybrid(&idx, &parsed.text, None, &parsed.filters, limit, &HybridWeights::default(), &fts_opts).map_err(err)?.into_iter().map(|h| hit_from(&idx, h)).collect(), "fts")
    };
    Ok(SearchResponse { query, text: parsed.text, chips: parsed.chips, mode: used_mode.into(), hits, ms: t.elapsed().as_millis() })
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_preview(state: State<'_, AppState>, file_id: i64) -> CmdResult<Preview> {
    let idx = state.reader.lock().map_err(err)?;
    let file = idx.get_file(file_id).map_err(err)?.ok_or("dosya yok")?;
    let (title, text_excerpt) = idx.get_content(file_id).map_err(err)?.unwrap_or((None, None));
    let (lang, page_count, exif): (Option<String>, Option<i64>, Option<String>) = idx
        .conn()
        .query_row("SELECT lang, page_count, exif_json FROM content WHERE file_id = ?1", [file_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap_or((None, None, None));
    let labels = idx.labels_for(file_id).map_err(err)?;
    let has_embedding = idx.has_embedding(file_id).unwrap_or(false);
    let image_src = (file.kind == "image" && file.ext.as_deref().map(|e| matches!(e, "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg")).unwrap_or(false)).then(|| asset_url(&file.abs_path()));
    Ok(Preview { file, title, text_excerpt, lang, page_count, exif: exif.and_then(|e| serde_json::from_str(&e).ok()), labels, has_embedding, image_src })
}

#[tauri::command(rename_all = "snake_case")]
pub fn open_file(app: AppHandle, path: String) -> CmdResult<()> {
    app.opener().open_path(path, None::<&str>).map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn reveal_file(app: AppHandle, path: String) -> CmdResult<()> {
    app.opener().reveal_item_in_dir(path).map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn list_folder(state: State<'_, AppState>, root_id: i64, prefix: String) -> CmdResult<FolderListing> {
    let idx = state.reader.lock().map_err(err)?;
    let root = idx.roots().map_err(err)?.into_iter().find(|r| r.id == root_id).ok_or("kök yok")?;
    let (dirs, files) = idx.list_folder(root_id, &prefix).map_err(err)?;
    let prefix = prefix.trim_matches('/').to_string();
    let dirs = dirs.into_iter().map(|(name, n)| FolderEntry { rel_path: if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") }, name, file_count: n }).collect();
    let files = files.into_iter().map(|f| hit_from_row(&idx, f)).collect();
    Ok(FolderListing { root, prefix, dirs, files })
}

#[tauri::command(rename_all = "snake_case")]
pub fn label_counts(state: State<'_, AppState>) -> CmdResult<Vec<(String, i64)>> {
    state.reader.lock().map_err(err)?.label_counts().map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn get_settings(state: State<'_, AppState>) -> CmdResult<Settings> {
    Ok(state.settings.read().map_err(err)?.clone())
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_settings(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> CmdResult<()> {
    let prev = state.settings.read().map_err(err)?.clone();
    {
        let idx = state.reader.lock().map_err(err)?;
        settings::save(&idx, &settings).map_err(err)?;
    }
    *state.settings.write().map_err(err)? = settings.clone();
    if prev.watch_enabled != settings.watch_enabled || prev.extra_ignore_globs != settings.extra_ignore_globs {
        crate::restart_watcher(&app);
    }
    dizin_extract::ocr::set_enabled(settings.ocr_enabled);
    if !prev.ocr_enabled && settings.ocr_enabled {
        state.indexer.send(IndexerCmd::RequeueImages);
    }
    if prev.remote_enabled != settings.remote_enabled || prev.remote_port != settings.remote_port {
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move { crate::apply_remote_setting(&app2).await });
    }
    if prev.profile_override != settings.profile_override || prev.ai_enabled != settings.ai_enabled {
        let ai = state.ai.clone();
        let indexer = state.indexer.clone();
        tauri::async_runtime::spawn(async move {
            ai.stop().await;
            indexer.send(IndexerCmd::Ai);
        });
    }
    let _ = app.emit("ai-status", state.ai.state());
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub fn models_status(state: State<'_, AppState>) -> CmdResult<Vec<ModelInfo>> {
    Ok(model_infos(&state).0)
}

#[tauri::command(rename_all = "snake_case")]
pub fn models_download(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    {
        let mut busy = state.models_downloading.lock().map_err(err)?;
        if *busy {
            return Err("indirme zaten sürüyor".into());
        }
        *busy = true;
    }
    let mm = state.ai.mm.clone();
    let profile = state.ai.profile();
    let indexer = state.indexer.clone();
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let emit = |id: &str, p: Progress, done: bool, error: Option<String>| {
            let _ = app2.emit("models-progress", ModelsProgress { id: id.into(), downloaded: p.downloaded, total: p.total, done, error });
        };
        let mut last = Instant::now();
        let r = mm
            .ensure_models(profile, |id, p| {
                if last.elapsed().as_millis() > 200 {
                    emit(id, p, false, None);
                    last = Instant::now();
                }
            })
            .await;
        match r {
            Ok(()) => {
                if !mm.pdfium_available()
                    && let Ok(lib) = mm.ensure_pdfium(|p| emit("pdfium", p, false, None)).await
                    && let Some(dir) = lib.parent()
                {
                    dizin_extract::pdfium::configure(dir);
                }
                emit("all", Progress { downloaded: 0, total: None }, true, None);
                indexer.send(IndexerCmd::Ai);
            }
            Err(e) => emit("all", Progress { downloaded: 0, total: None }, true, Some(format!("{e:#}"))),
        }
        if let Some(st) = app2.try_state::<AppState>()
            && let Ok(mut b) = st.models_downloading.lock() {
                *b = false;
            }
    });
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn ai_restart(state: State<'_, AppState>) -> CmdResult<()> {
    state.ai.restart().await.map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn set_user_label(state: State<'_, AppState>, file_id: i64, category: Option<String>) -> CmdResult<()> {
    let idx = state.reader.lock().map_err(err)?;
    match category {
        Some(c) => {
            dizin_core::Category::parse(&c).ok_or("bilinmeyen kategori")?;
            idx.set_label(file_id, &c, 1.0, "user", None).map_err(err)
        }
        None => idx.delete_label(file_id, "user").map_err(err),
    }
}
