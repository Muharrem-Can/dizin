//! Arka plan indeksleyici: kendi iş parçacığı + current_thread runtime, tek yazıcı bağlantı.
//! Komutlar kanaldan gelir; her adım `index-progress` olayı yayınlar; sonunda `stats-changed`.
//!
//! İptal ve öncelik: `RemoveRoot` kuyrukta öne alınır ve süren tarama/çıkarma/AI adımı [`Cancel`] bayrağıyla
//! kesilir (ağır bir kök eklenirken "Kaldır" beklemesin). Kesilen iş, duraklatma yoksa `Rescan(None)` ile
//! sona eklenir. `pause()` süren işi keser ve otomatik komutları (`Ai`, `Changed`) kullanıcı bir şey
//! yapana kadar bekletir; `resume()` tam geçişle sürdürür.

use crate::ai_manager::AiManager;
use crate::settings::Settings;
use anyhow::Result;
use dizin_index::Index;
use dizin_pipeline::{Cancel, ai, index as pipe, was_cancelled};
use dizin_scan::ScanOptions;
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize)]
pub struct IndexProgress {
    pub phase: String, // scan | extract | embed | label | remove | paused | idle | error
    pub root_id: Option<i64>,
    pub done: u64,
    pub total: u64,
    pub message: Option<String>,
}

impl IndexProgress {
    pub fn paused() -> Self {
        Self { phase: "paused".into(), root_id: None, done: 0, total: 0, message: None }
    }
    fn idle() -> Self {
        Self { phase: "idle".into(), root_id: None, done: 0, total: 0, message: None }
    }
}

#[derive(Debug)]
pub enum IndexerCmd {
    AddRoot(PathBuf),
    Rescan(Option<i64>),
    RemoveRoot(i64),
    Changed(Vec<PathBuf>),
    /// Yalnızca AI aşaması (modeller yeni indi / ayar değişti)
    Ai,
    /// Depolama temizliği (silinmiş satırlar, FTS optimize, WAL, VACUUM)
    Cleanup,
    /// OCR açıldı / yardımcı geldi: metinsiz görselleri yeniden çıkar
    RequeueImages,
}

impl IndexerCmd {
    /// Kullanıcı komutu: duraklatmayı kaldırır. `Ai`/`Changed` otomatik; duraklatmada atlanır.
    fn is_user(&self) -> bool {
        matches!(self, IndexerCmd::AddRoot(_) | IndexerCmd::Rescan(_) | IndexerCmd::RemoveRoot(_) | IndexerCmd::Cleanup)
    }
}

#[derive(Clone)]
pub struct Indexer {
    tx: mpsc::UnboundedSender<IndexerCmd>,
    cancel: Cancel,
    paused: Arc<AtomicBool>,
}

impl Indexer {
    pub fn send(&self, cmd: IndexerCmd) {
        let _ = self.tx.send(cmd);
    }
    /// Süren adımı keser; kuyruktaki sonraki komut (ör. öne alınmış `RemoveRoot`) hemen işlenir.
    /// Kesilen iş duraklatma yoksa `Rescan(None)` ile geri eklenir. Önce `send`, sonra `cancel_current` çağır.
    pub fn cancel_current(&self) {
        self.cancel.cancel();
    }
    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        self.cancel.cancel();
    }
    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        self.send(IndexerCmd::Rescan(None));
    }
}

pub struct IndexerCtx {
    pub app: AppHandle,
    pub db_path: PathBuf,
    pub settings: Arc<RwLock<Settings>>,
    pub ai: Arc<AiManager>,
    pub progress: Arc<RwLock<Option<IndexProgress>>>,
    /// Kaldırılması istenen, henüz silinmemiş kökler (UI "Kaldırılıyor…" gösterir). AppState ile paylaşılır.
    pub removing: Arc<Mutex<HashSet<i64>>>,
}

struct Rt {
    ctx: IndexerCtx,
    cancel: Cancel,
    paused: Arc<AtomicBool>,
}

pub fn spawn(ctx: IndexerCtx) -> Indexer {
    let (tx, rx) = mpsc::unbounded_channel();
    let cancel = Cancel::new();
    let paused = Arc::new(AtomicBool::new(false));
    let rt = Rt { ctx, cancel: cancel.clone(), paused: paused.clone() };
    std::thread::Builder::new()
        .name("dizin-indexer".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("indexer runtime");
            runtime.block_on(run(rt, rx));
        })
        .expect("indexer thread");
    Indexer { tx, cancel, paused }
}

fn emit(ctx: &IndexerCtx, p: IndexProgress) {
    *ctx.progress.write().unwrap() = if p.phase == "idle" { None } else { Some(p.clone()) };
    let _ = ctx.app.emit("index-progress", &p);
}

fn emit_stats(ctx: &IndexerCtx, idx: &Index) {
    if let Ok(s) = idx.stats() {
        let _ = ctx.app.emit("stats-changed", &s);
    }
}

async fn run(rt: Rt, mut rx: mpsc::UnboundedReceiver<IndexerCmd>) {
    let ctx = &rt.ctx;
    let idx = match Index::open(&ctx.db_path) {
        Ok(i) => i,
        Err(e) => {
            emit(ctx, IndexProgress { phase: "error".into(), root_id: None, done: 0, total: 0, message: Some(format!("{e:#}")) });
            return;
        }
    };
    let mut queue: VecDeque<IndexerCmd> = VecDeque::new();
    loop {
        if queue.is_empty() {
            match rx.recv().await {
                Some(c) => queue.push_back(c),
                None => break,
            }
        }
        // Birikmiş komutları al (watcher patlamaları); kaldırma komutları öne
        while let Ok(c) = rx.try_recv() {
            queue.push_back(c);
        }
        let pos = queue.iter().position(|c| matches!(c, IndexerCmd::RemoveRoot(_))).unwrap_or(0);
        let Some(cmd) = queue.remove(pos) else { continue };
        if cmd.is_user() {
            rt.paused.store(false, Ordering::SeqCst);
        } else if rt.paused.load(Ordering::SeqCst) {
            tracing::debug!("indexer: duraklatıldı, {cmd:?} atlandı");
            continue;
        }
        rt.cancel.reset();
        match handle(&rt, &idx, cmd).await {
            Ok(()) => {}
            Err(e) if was_cancelled(&e) => {
                let paused = rt.paused.load(Ordering::SeqCst);
                tracing::info!("indexer: iş kesildi ({})", if paused { "duraklatma" } else { "kaldırma / yeniden sıralama" });
                if !paused && !queue.iter().any(|c| matches!(c, IndexerCmd::Rescan(None))) {
                    queue.push_back(IndexerCmd::Rescan(None));
                }
            }
            Err(e) => {
                tracing::warn!("indexer: {e:#}");
                emit(ctx, IndexProgress { phase: "error".into(), root_id: None, done: 0, total: 0, message: Some(format!("{e:#}")) });
            }
        }
        if queue.is_empty() {
            emit_stats(ctx, &idx);
            emit(ctx, if rt.paused.load(Ordering::SeqCst) { IndexProgress::paused() } else { IndexProgress::idle() });
        }
    }
}

fn scan_opts(ctx: &IndexerCtx) -> ScanOptions {
    let s = ctx.settings.read().unwrap();
    ScanOptions { extra_ignore_globs: s.extra_ignore_globs.clone(), ..Default::default() }
}

async fn handle(rt: &Rt, idx: &Index, cmd: IndexerCmd) -> Result<()> {
    let ctx = &rt.ctx;
    match cmd {
        IndexerCmd::AddRoot(path) => {
            let root = idx.add_root(&path)?;
            let _ = ctx.app.emit("roots-changed", ());
            full_pass(rt, idx, Some(root.id), Path::new(&root.path)).await?;
        }
        IndexerCmd::Rescan(Some(id)) => {
            if let Some(root) = idx.roots()?.into_iter().find(|r| r.id == id) {
                full_pass(rt, idx, Some(id), Path::new(&root.path)).await?;
            }
        }
        IndexerCmd::Rescan(None) => {
            for root in idx.roots()? {
                rt.cancel.check()?;
                full_pass(rt, idx, Some(root.id), Path::new(&root.path)).await?;
            }
        }
        IndexerCmd::RemoveRoot(id) => {
            let path = idx.roots()?.into_iter().find(|r| r.id == id).map(|r| r.path);
            emit(ctx, IndexProgress { phase: "remove".into(), root_id: Some(id), done: 0, total: 0, message: path });
            let n = idx.remove_root(id)?;
            tracing::info!("kök {id} kaldırıldı: {n} kayıt");
            if let Ok(mut set) = ctx.removing.lock() {
                set.remove(&id);
            }
            let _ = ctx.app.emit("roots-changed", ());
            // İzleyici artık silinen kökü izlemesin (komut tarafında kök hâlâ DB'deyken yeniden başlatmak yanlış olurdu)
            crate::restart_watcher(&ctx.app);
        }
        IndexerCmd::Changed(paths) => {
            let roots = idx.roots()?;
            let mut rescan: Vec<(i64, PathBuf)> = Vec::new();
            for p in &paths {
                // En uzun eşleşen kök
                let Some(root) = roots.iter().filter(|r| p.starts_with(&r.path)).max_by_key(|r| r.path.len()) else { continue };
                let root_path = Path::new(&root.path);
                if p == root_path || p.is_dir() {
                    if !rescan.iter().any(|(id, _)| *id == root.id) {
                        rescan.push((root.id, root_path.to_path_buf()));
                    }
                    continue;
                }
                // Tarama filtresiyle aynı kurallar (gizli, varsayılan listeler, güvenlik, kullanıcı kalıpları)
                let extra = ctx.settings.read().map(|s| s.extra_ignore_globs.clone()).unwrap_or_default();
                match dizin_scan::should_index_path(root_path, p, &extra) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(e) => {
                        tracing::warn!("filtre kurulamadı: {e:#}");
                        continue;
                    }
                }
                if let Err(e) = pipe::upsert_path(idx, root.id, root_path, p) {
                    tracing::warn!("{}: {e:#}", p.display());
                }
            }
            for (id, path) in rescan {
                scan_only(rt, idx, id, &path)?;
            }
            extract_and_ai(rt, idx, None).await?;
        }
        IndexerCmd::Ai => {
            extract_and_ai(rt, idx, None).await?;
        }
        IndexerCmd::RequeueImages => {
            let n = idx.enqueue_extract_for_images(dizin_extract::ocr::OCR_EXTS)?;
            tracing::info!("OCR: {n} görsel çıkarma kuyruğuna alındı");
            if n > 0 {
                extract_and_ai(rt, idx, None).await?;
            }
        }
        IndexerCmd::Cleanup => {
            emit(ctx, IndexProgress { phase: "cleanup".into(), root_id: None, done: 0, total: 0, message: None });
            let rep = idx.cleanup()?;
            tracing::info!("temizlik: {} kayıt silindi, {} → {} bayt", rep.purged, rep.before_bytes, rep.after_bytes);
            let _ = ctx.app.emit("cleanup-done", &rep);
        }
    }
    Ok(())
}

fn scan_only(rt: &Rt, idx: &Index, root_id: i64, path: &Path) -> Result<pipe::IndexReport> {
    let ctx = &rt.ctx;
    emit(ctx, IndexProgress { phase: "scan".into(), root_id: Some(root_id), done: 0, total: 0, message: Some(path.display().to_string()) });
    let mut last = Instant::now();
    let rep = pipe::scan_into_index_with(idx, path, &scan_opts(ctx), &rt.cancel, |d, t| {
        if last.elapsed() > Duration::from_millis(400) || d == t {
            emit(ctx, IndexProgress { phase: "scan".into(), root_id: Some(root_id), done: d as u64, total: t as u64, message: Some(format!("{d} / {t} artık görülmeyen dosya işaretleniyor")) });
            last = Instant::now();
        }
    })?;
    emit(ctx, IndexProgress { phase: "scan".into(), root_id: Some(root_id), done: rep.scanned, total: rep.scanned, message: Some(format!("{} yeni · {} değişmiş · {} silinmiş", rep.inserted, rep.changed, rep.deleted)) });
    Ok(rep)
}

async fn full_pass(rt: &Rt, idx: &Index, root_id: Option<i64>, path: &Path) -> Result<()> {
    if let Some(id) = root_id {
        scan_only(rt, idx, id, path)?;
    }
    extract_and_ai(rt, idx, root_id).await
}

/// AI yükü ayarı (spec §13): eşzamanlılık ve görev döngüsü. `low` etiketlemede tek istek + her partiden sonra parti
/// süresi kadar bekleme (%50); `balanced` 2 istek; `high` 4 istek. Çıkarma paralelliği de buna göre.
struct Intensity {
    extract_conc: usize,
    label_conc: usize,
    duty_sleep: bool,
}

fn intensity(name: &str, cores: usize) -> Intensity {
    match name {
        "low" => Intensity { extract_conc: 2, label_conc: 1, duty_sleep: true },
        "high" => Intensity { extract_conc: cores, label_conc: 4, duty_sleep: false },
        _ => Intensity { extract_conc: (cores / 2).max(2), label_conc: 2, duty_sleep: false },
    }
}

/// "Yalnızca boştayken": son girdiden bu yana en az bu kadar saniye geçmiş olmalı.
const IDLE_THRESHOLD_SECS: u64 = 120;

async fn extract_and_ai(rt: &Rt, idx: &Index, root_id: Option<i64>) -> Result<()> {
    let ctx = &rt.ctx;
    let (battery_setting, intensity_name, idle_only, ocr_on) = {
        let s = ctx.settings.read().unwrap();
        (s.battery_pause, s.ai_intensity.clone(), s.ai_only_when_idle, s.ocr_enabled)
    };
    dizin_extract::ocr::set_enabled(ocr_on);
    // Pil modu (spec §13): çıkarma paralelliği 2'ye iner, AI aşamaları (embedding/etiket) prize takılana kadar bekler.
    let battery_pause = battery_setting && dizin_core::power::on_battery();
    let cores = std::thread::available_parallelism().map(|n| n.get().saturating_sub(1).max(1)).unwrap_or(2);
    let inten = intensity(&intensity_name, cores);
    let conc = if battery_pause { inten.extract_conc.min(2) } else { inten.extract_conc };
    let pending = idx.pending_jobs("extract")?;
    if pending > 0 {
        if ocr_on {
            dizin_extract::ocr::warm_up(); // ısınma ilk görselin 10 sn'lik zaman aşımına yansımasın
        }
        let mut last = Instant::now();
        let (done, errors, _) = pipe::drain_extract_queue(idx, conc, &rt.cancel, |d, e, t| {
            if last.elapsed() > Duration::from_millis(400) {
                emit(ctx, IndexProgress { phase: "extract".into(), root_id, done: d as u64, total: t as u64, message: (e > 0).then(|| format!("{e} hata")) });
                last = Instant::now();
            }
        })
        .await?;
        emit(ctx, IndexProgress { phase: "extract".into(), root_id, done: done as u64, total: (done + errors) as u64, message: None });
        emit_stats(ctx, idx);
    }
    // AI aşaması
    if !ctx.ai.available() {
        return Ok(());
    }
    if battery_pause {
        emit(ctx, IndexProgress { phase: "idle".into(), root_id, done: 0, total: 0, message: Some("pil modu: AI aşamaları prize takılınca sürer".into()) });
        tracing::info!("pil modu: embedding/etiket ertelendi");
        return Ok(());
    }
    let profile = ctx.ai.profile();
    let (e, r, l) = ai::backfill_ai_jobs(idx, profile.embed_dim())?;
    tracing::info!("AI kuyruğu: {e} embedding, {r} kural, {l} LLM");
    if idx.pending_jobs("embed")? == 0 && idx.pending_jobs("label")? == 0 {
        return Ok(());
    }
    // Yalnızca boştayken: kullanıcı etkinse şimdi değil; 2 dk'lık `Ai` tıkı yeniden dener
    let user_busy = || idle_only && !dizin_core::power::user_is_idle(IDLE_THRESHOLD_SECS);
    if user_busy() {
        emit(ctx, IndexProgress { phase: "idle".into(), root_id, done: 0, total: 0, message: Some("AI aşamaları bilgisayar boştayken sürer".into()) });
        tracing::debug!("kullanıcı etkin: AI aşaması ertelendi");
        return Ok(());
    }
    rt.cancel.check()?;
    let client = ctx.ai.client().await?;

    // Embedding: parti parti; düşük yükte her partiden sonra parti süresi kadar bekle; kullanıcı dönerse parti sonunda dur
    let (mut done_all, mut err_all) = (0usize, 0usize);
    let mut last = Instant::now();
    loop {
        rt.cancel.check()?;
        if user_busy() {
            tracing::debug!("kullanıcı döndü: embedding ertelendi");
            return Ok(());
        }
        let t0 = Instant::now();
        let (d, e, _) = ai::drain_embed_queue(idx, &client, Some(1), &rt.cancel, |d, e, t| {
            if last.elapsed() > Duration::from_millis(400) {
                emit(ctx, IndexProgress { phase: "embed".into(), root_id, done: (done_all + d) as u64, total: (done_all + err_all) as u64 + t as u64, message: (err_all + e > 0).then(|| format!("{} hata", err_all + e)) });
                last = Instant::now();
            }
        })
        .await?;
        if d + e == 0 {
            break;
        }
        done_all += d;
        err_all += e;
        if inten.duty_sleep {
            tokio::time::sleep(t0.elapsed()).await;
        }
    }
    emit(ctx, IndexProgress { phase: "embed".into(), root_id, done: done_all as u64, total: (done_all + err_all) as u64, message: None });
    emit_stats(ctx, idx);

    // Etiketleme (LLM): aynı düzen
    let (mut done_all, mut err_all) = (0usize, 0usize);
    let mut last = Instant::now();
    loop {
        rt.cancel.check()?;
        if user_busy() {
            tracing::debug!("kullanıcı döndü: etiketleme ertelendi");
            return Ok(());
        }
        let t0 = Instant::now();
        let (d, e, _) = ai::drain_label_queue(idx, &client, inten.label_conc, Some(1), &rt.cancel, |d, e, t| {
            if last.elapsed() > Duration::from_millis(400) {
                emit(ctx, IndexProgress { phase: "label".into(), root_id, done: (done_all + d) as u64, total: (done_all + err_all) as u64 + t as u64, message: (err_all + e > 0).then(|| format!("{} hata", err_all + e)) });
                last = Instant::now();
            }
        })
        .await?;
        if d + e == 0 {
            break;
        }
        done_all += d;
        err_all += e;
        if inten.duty_sleep {
            tokio::time::sleep(t0.elapsed()).await;
        }
    }
    emit(ctx, IndexProgress { phase: "label".into(), root_id, done: done_all as u64, total: (done_all + err_all) as u64, message: None });
    Ok(())
}
