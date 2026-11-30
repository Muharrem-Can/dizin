//! Dizin masaüstü — ince Tauri katmanı. İş mantığı `crates/dizin-*` içinde (spec §15).

mod ai_manager;
mod commands;
mod commands_chat;
mod remote;
mod commands_org;
mod indexer;
mod settings;
mod state;

use ai_manager::AiManager;
use dizin_index::Index;
use dizin_models::{Manifest, ModelManager};
use indexer::{IndexerCmd, IndexerCtx};
use state::AppState;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use tauri::{AppHandle, Manager};

fn db_path() -> PathBuf {
    std::env::var_os("DIZIN_DB").map(PathBuf::from).unwrap_or_else(|| dizin_core::paths::app_data_dir().join("index.db"))
}

/// İzleyiciyi kökler/ayarlar değişince yeniden kurar (ayar kapalıysa durdurur).
static LOG_GUARD: std::sync::OnceLock<tracing_appender::non_blocking::WorkerGuard> = std::sync::OnceLock::new();

/// Günlük: `RUST_LOG` varsa stderr (geliştirme); her durumda `<app_data>/logs/dizin.log.<gün>` (info, destek için).
fn init_logging() {
    use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let logs = dizin_core::paths::logs_dir();
    let _ = std::fs::create_dir_all(&logs);
    let (file_writer, guard) = tracing_appender::non_blocking(tracing_appender::rolling::daily(&logs, "dizin.log"));
    let _ = LOG_GUARD.set(guard);
    let file_layer = fmt::layer().with_target(false).with_ansi(false).with_writer(file_writer);
    let registry = tracing_subscriber::registry().with(filter).with(file_layer);
    if std::env::var_os("RUST_LOG").is_some() {
        let _ = registry.with(fmt::layer().with_target(false)).try_init();
    } else {
        let _ = registry.try_init();
    }
}

/// Ayara göre telefon servisini başlatır/durdurur (açılışta ve ayar değişince).
pub async fn apply_remote_setting(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (enabled, port) = {
        let s = state.settings.read().unwrap();
        (s.remote_enabled, s.remote_port)
    };
    if let Some(h) = state.remote.lock().unwrap().take() {
        h.stop();
    }
    if enabled {
        match remote::start(app.clone(), port).await {
            Ok(h) => {
                *state.remote.lock().unwrap() = Some(h);
            }
            Err(e) => tracing::warn!("telefon servisi başlatılamadı: {e:#}"),
        }
    }
}

pub fn restart_watcher(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut slot = match state.watcher.lock() {
        Ok(s) => s,
        Err(_) => return,
    };
    *slot = None; // eskisini durdur
    if !state.settings.read().map(|s| s.watch_enabled).unwrap_or(true) {
        return;
    }
    let roots: Vec<PathBuf> = state.reader.lock().ok().and_then(|i| i.roots().ok()).unwrap_or_default().into_iter().map(|r| PathBuf::from(r.path)).collect();
    if roots.is_empty() {
        return;
    }
    let indexer = state.indexer.clone();
    match dizin_scan::watch(&roots, dizin_scan::DEFAULT_DEBOUNCE_MS, move |paths| indexer.send(IndexerCmd::Changed(paths))) {
        Ok(h) => *slot = Some(h),
        Err(e) => tracing::warn!("izleyici başlatılamadı: {e:#}"),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_logging();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let db = db_path();
            let reader = Index::open(&db)?;
            let settings = Arc::new(RwLock::new(settings::load(&reader)));
            let mm = ModelManager::new(Manifest::embedded());
            if let Some(dir) = Some(mm.pdfium_library_path()).filter(|p| p.is_file()).and_then(|p| p.parent().map(std::path::Path::to_path_buf)) {
                dizin_extract::pdfium::configure(&dir);
            }
            let ai = Arc::new(AiManager::new(app.handle().clone(), mm, settings.clone()));
            ai.spawn_idle_loop();
            let progress = Arc::new(RwLock::new(None));
            let removing = Arc::new(Mutex::new(std::collections::HashSet::new()));
            // Olay yayını: telefon istemcisi SSE ile dinler
            let (event_bus, _) = tokio::sync::broadcast::channel::<(String, String)>(256);
            {
                use tauri::Listener;
                for name in ["index-progress", "ai-status", "models-progress", "roots-changed", "stats-changed", "organize-progress", "cleanup-done", "chat-token", "chat-progress", "remote-pair", "remote-devices-changed"] {
                    let tx = event_bus.clone();
                    app.listen(name, move |ev| {
                        let _ = tx.send((name.to_string(), ev.payload().to_string()));
                    });
                }
            }
            let indexer = indexer::spawn(IndexerCtx { app: app.handle().clone(), db_path: db.clone(), settings: settings.clone(), ai: ai.clone(), progress: progress.clone(), removing: removing.clone() });
            // Görsel önizleme için kökler asset protokolüne açılır
            for r in reader.roots().unwrap_or_default() {
                let _ = app.asset_protocol_scope().allow_directory(&r.path, true);
            }
            app.manage(AppState { db_path: db.clone(), reader: Mutex::new(reader), indexer: indexer.clone(), ai, settings, progress, watcher: Mutex::new(None), removing, remote: Mutex::new(None), pairing: Mutex::new(None), event_bus, models_downloading: Mutex::new(false) });
            {
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move { apply_remote_setting(&h).await });
            }
            restart_watcher(app.handle());
            // OCR yardımcısı varsa var olan görseller bir kez yeniden çıkarılır (tohum)
            {
                let st = app.state::<AppState>();
                let mut s = st.settings.write().unwrap();
                dizin_extract::ocr::set_enabled(s.ocr_enabled);
                if s.ocr_seed < settings::OCR_SEED && s.ocr_enabled && dizin_extract::ocr::available() {
                    s.ocr_seed = settings::OCR_SEED;
                    if let Ok(idx) = st.reader.lock() {
                        let _ = settings::save(&idx, &s);
                    }
                    indexer.send(IndexerCmd::RequeueImages);
                }
            }
            // Geçici hatalarla 'error' kalmış dosyaları geri al (AI istek hataları; PDFium artık varsa PDF'ler)
            if let Ok(idx) = app.state::<AppState>().reader.lock()
                && let Ok((ai_n, pdf_n)) = idx.requeue_transient_errors(dizin_extract::pdfium::available())
                && ai_n + pdf_n > 0
            {
                tracing::info!("geçici hatalar geri alındı: {ai_n} AI, {pdf_n} PDF");
            }
            // Açılışta kuyrukta kalan iş varsa devam et
            indexer.send(IndexerCmd::Rescan(None));
            // Ertelenmiş AI işleri (pil modu, modeller sonradan indi) için 2 dk'da bir kuyruk kontrolü
            {
                let indexer = indexer.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
                        indexer.send(IndexerCmd::Ai);
                    }
                });
            }
            // Etkileşimsiz uçtan uca doğrulama: DIZIN_AUTOTEST=<klasör> → kök ekle, indeksleme bitsin, ara, JSON bas, çık.
            if let Some(dir) = std::env::var_os("DIZIN_AUTOTEST") {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let code = match autotest(handle.clone(), dir.into()).await {
                        Ok(()) => 0,
                        Err(e) => {
                            println!("DIZIN_AUTOTEST_ERROR {e:#}");
                            1
                        }
                    };
                    handle.exit(code);
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::add_root,
            commands::remove_root,
            commands::rescan,
            commands::pause_indexing,
            commands::resume_indexing,
            commands::db_cleanup,
            commands_chat::chat_ask,
            commands_chat::chat_cancel,
            commands_chat::chat_threads,
            commands_chat::chat_thread_messages,
            commands_chat::chat_thread_delete,
            commands::remote_status,
            commands::remote_revoke_device,
            commands::search,
            commands::get_preview,
            commands::open_file,
            commands::reveal_file,
            commands::list_folder,
            commands::label_counts,
            commands::get_settings,
            commands::set_settings,
            commands::models_status,
            commands::models_download,
            commands::ai_restart,
            commands::set_user_label,
            commands_org::organize_propose,
            commands_org::organize_plan,
            commands_org::organize_apply,
            commands_org::clusters_list,
            commands_org::cluster_update,
            commands_org::cluster_set_state,
            commands_org::cluster_remove_member,
            commands_org::cluster_members,
            commands_org::dupes_find,
            commands_org::dupes_trash,
            commands_org::undo_list,
            commands_org::undo_apply,
        ])
        .build(tauri::generate_context!())
        .expect("Tauri uygulaması kurulamadı")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // Sidecar'ı kapat (5 sn üst sınır)
                if let Some(state) = app.try_state::<AppState>() {
                    let ai = state.ai.clone();
                    tauri::async_runtime::block_on(async move {
                        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), ai.stop()).await;
                    });
                }
            }
        });
}

/// `DIZIN_AUTOTEST` akışı (CI/duman testi). Komut fonksiyonlarını doğrudan çağırır; UI gerekmez.
async fn autotest(app: AppHandle, dir: PathBuf) -> anyhow::Result<()> {
    use std::time::{Duration, Instant};
    let t0 = Instant::now();
    let state = app.state::<AppState>();
    let root = commands::add_root(app.clone(), state.clone(), dir.to_string_lossy().to_string()).map_err(|e| anyhow::anyhow!(e))?;
    println!("DIZIN_AUTOTEST root {}", serde_json::to_string(&root)?);
    // İndeksleme bitene kadar (idle + boş kuyruk) bekle
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let idle = state.progress.read().map(|p| p.is_none()).unwrap_or(false);
        let q = commands::get_app_state(app.clone(), state.clone()).map_err(|e| anyhow::anyhow!(e))?.queue;
        if idle && q.extract == 0 && q.embed == 0 && q.label == 0 && Instant::now() > t0 + Duration::from_secs(2) {
            break;
        }
        if Instant::now() > deadline {
            anyhow::bail!("indeksleme zaman aşımı (kuyruk: {} {} {})", q.extract, q.embed, q.label);
        }
    }
    let st = commands::get_app_state(app.clone(), state.clone()).map_err(|e| anyhow::anyhow!(e))?;
    println!("DIZIN_AUTOTEST state {}", serde_json::to_string(&serde_json::json!({"files": st.stats.files_total, "embeddings": st.stats.embeddings, "labels": st.stats.labels, "ai": st.ai, "profile": st.profile, "models_ready": st.models_ready, "elapsed_ms": t0.elapsed().as_millis()}))?);
    for (q, mode) in [("sozlesme", "fts"), ("kira", "auto"), ("kahve alışverişi ödeme belgesi", "auto"), ("", "auto")] {
        let r = commands::search(state.clone(), q.to_string(), commands::SearchOpts { limit: Some(5), mode: Some(mode.into()), typing: Some(false), exclude_chips: None, category: None }).await.map_err(|e| anyhow::anyhow!(e))?;
        println!("DIZIN_AUTOTEST search {}", serde_json::to_string(&serde_json::json!({"q": q, "mode": r.mode, "ms": r.ms, "hits": r.hits.iter().map(|h| (h.file.name.clone(), h.rank_fts, h.rank_vec, h.label.as_ref().map(|l| l.category.clone()))).collect::<Vec<_>>()}))?);
    }
    if let Some(first) = commands::search(state.clone(), "kira".into(), commands::SearchOpts { limit: Some(1), mode: Some("fts".into()), typing: None, exclude_chips: None, category: None }).await.ok().and_then(|r| r.hits.into_iter().next()) {
        let p = commands::get_preview(state.clone(), first.file.id).map_err(|e| anyhow::anyhow!(e))?;
        println!("DIZIN_AUTOTEST preview {}", serde_json::to_string(&serde_json::json!({"name": p.file.name, "title": p.title, "labels": p.labels.len(), "has_embedding": p.has_embedding, "excerpt_len": p.text_excerpt.map(|t| t.len())}))?);
        let listing = commands::list_folder(state.clone(), root.id, String::new()).map_err(|e| anyhow::anyhow!(e))?;
        println!("DIZIN_AUTOTEST folder {}", serde_json::to_string(&serde_json::json!({"dirs": listing.dirs.len(), "files": listing.files.len()}))?);
    }
    // Watcher: yeni dosya → indeks
    let newf = dir.join("Yeni Fatura.txt");
    std::fs::write(&newf, "FATURA Satıcı: Keskinoğlu Kahve. Toplam 1.250 TL")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let r = commands::search(state.clone(), "fatura".into(), commands::SearchOpts { limit: Some(5), mode: Some("fts".into()), typing: None, exclude_chips: None, category: None }).await.map_err(|e| anyhow::anyhow!(e))?;
        if r.hits.iter().any(|h| h.file.name == "Yeni Fatura.txt") {
            println!("DIZIN_AUTOTEST watch {{\"found_after_ms\": {}}}", t0.elapsed().as_millis());
            break;
        }
        if Instant::now() > deadline {
            println!("DIZIN_AUTOTEST watch {{\"found\": false}}");
            break;
        }
    }
    let _ = std::fs::remove_file(&newf);
    // Faz 4: kümele → plan → uygula → geri al; yinelenenler
    match commands_org::organize_propose(app.clone(), state.clone(), root.id, String::new(), Some(4)).await {
        Ok(props) => {
            println!("DIZIN_AUTOTEST organize {}", serde_json::to_string(&props.iter().map(|p| (p.name.clone(), p.size, p.suggested_folder.clone(), p.noise, p.named_by.clone())).collect::<Vec<_>>())?);
            let sel: Vec<commands_org::Selection> = props.iter().filter(|p| !p.noise).take(2).map(|p| commands_org::Selection { cluster_id: p.cluster_id, target_folder: None }).collect();
            if !sel.is_empty() {
                let plan = commands_org::organize_plan(state.clone(), sel.iter().map(|s| commands_org::Selection { cluster_id: s.cluster_id, target_folder: None }).collect()).map_err(|e| anyhow::anyhow!(e))?;
                println!("DIZIN_AUTOTEST plan {}", serde_json::to_string(&serde_json::json!({"moves": plan.moves, "mkdirs": plan.mkdirs, "skipped": plan.skipped.len()}))?);
                let applied = commands_org::organize_apply(app.clone(), state.clone(), sel).map_err(|e| anyhow::anyhow!(e))?;
                println!("DIZIN_AUTOTEST apply {}", serde_json::to_string(&serde_json::json!({"applied": applied.applied, "skipped": applied.skipped.len()}))?);
                let after = commands::search(state.clone(), "".into(), commands::SearchOpts { limit: Some(50), mode: Some("fts".into()), typing: None, exclude_chips: None, category: None }).await.map_err(|e| anyhow::anyhow!(e))?;
                println!("DIZIN_AUTOTEST moved {}", serde_json::to_string(&after.hits.iter().filter(|h| h.file.rel_path.contains('/')).map(|h| h.file.rel_path.clone()).collect::<Vec<_>>())?);
                let batches = commands_org::undo_list(state.clone(), Some(5)).map_err(|e| anyhow::anyhow!(e))?;
                let undone = commands_org::undo_apply(app.clone(), state.clone(), applied.batch_id.clone()).map_err(|e| anyhow::anyhow!(e))?;
                println!("DIZIN_AUTOTEST undo {}", serde_json::to_string(&serde_json::json!({"batches": batches.len(), "undone": undone.applied, "skipped": undone.skipped.len()}))?);
            }
        }
        Err(e) => println!("DIZIN_AUTOTEST organize_error {e}"),
    }
    // Sohbet: kaynaklı yanıt + tek dosya özeti (yerel model)
    if state.ai.available() {
        let r = commands_chat::chat_ask(app.clone(), state.clone(), 1, "kira sözleşmesinde kira bedeli ne kadar?".into(), vec![], None, None).await.map_err(|e| anyhow::anyhow!(e))?;
        println!("DIZIN_AUTOTEST chat {}", serde_json::json!({ "mode": r.mode, "sources": r.sources.len(), "answer_chars": r.answer.chars().count(), "cites": r.answer.contains('['), "ms": r.ms, "answer": dizin_core::text::truncate_chars(&r.answer, 200) }));
        // Takip sorusu: geçmişte uzun yanıt + 5 kaynak → bütçe içinde kalmalı (0.2.0'da bağlam aşımı veriyordu)
        let hist = vec![
            commands_chat::ChatTurn { role: "user".into(), text: "kira sözleşmesinde kira bedeli ne kadar?".into() },
            commands_chat::ChatTurn { role: "assistant".into(), text: format!("{}{}", r.answer, " Ek açıklama. ".repeat(60)) },
        ];
        let f = commands_chat::chat_ask(app.clone(), state.clone(), 4, "peki depozito ne kadar ve sözleşme ne zaman başlıyor?".into(), hist, None, Some(r.thread_id)).await.map_err(|e| anyhow::anyhow!(e))?;
        println!("DIZIN_AUTOTEST followup {}", serde_json::json!({ "sources": f.sources.len(), "answer_chars": f.answer.chars().count(), "ms": f.ms, "answer": dizin_core::text::truncate_chars(&f.answer, 200) }));
        // İşlem modu: haziran faturalarının toplamı (deneme klasöründe yalnızca doğalgaz 296,20 TL haziran tarihli)
        let op = commands_chat::chat_ask(app.clone(), state.clone(), 5, "haziran faturalarının toplamı ne?".into(), vec![], None, Some(r.thread_id)).await.map_err(|e| anyhow::anyhow!(e))?;
        println!("DIZIN_AUTOTEST operation {}", serde_json::json!({ "sources": op.sources.len(), "ms": op.ms, "answer": op.answer }));
        let op2 = commands_chat::chat_ask(app.clone(), state.clone(), 6, "kaç fatura var, en yüksek tutar hangisi?".into(), vec![], None, Some(r.thread_id)).await.map_err(|e| anyhow::anyhow!(e))?;
        println!("DIZIN_AUTOTEST operation2 {}", serde_json::json!({ "sources": op2.sources.len(), "ms": op2.ms, "answer": dizin_core::text::truncate_chars(&op2.answer, 300) }));
        if let Some(first) = r.sources.first() {
            let s = commands_chat::chat_ask(app.clone(), state.clone(), 2, String::new(), vec![], Some(first.file.id), Some(r.thread_id)).await.map_err(|e| anyhow::anyhow!(e))?;
            println!("DIZIN_AUTOTEST summary {}", serde_json::json!({ "file": first.file.name, "answer_chars": s.answer.chars().count(), "ms": s.ms, "answer": dizin_core::text::truncate_chars(&s.answer, 160), "chunks": s.chunks, "thread": s.thread_id }));
        }
        // Uzun belge (PDF, >6 sayfa): bölüm bölüm özet
        if let Some(pdf) = commands::search(state.clone(), "kanun".into(), commands::SearchOpts { limit: Some(5), mode: Some("fts".into()), typing: None, exclude_chips: None, category: None }).await.ok().and_then(|r| r.hits.into_iter().find(|h| h.file.ext.as_deref() == Some("pdf"))) {
            let s = commands_chat::chat_ask(app.clone(), state.clone(), 3, String::new(), vec![], Some(pdf.file.id), Some(r.thread_id)).await.map_err(|e| anyhow::anyhow!(e))?;
            println!("DIZIN_AUTOTEST long {}", serde_json::json!({ "file": pdf.file.name, "chunks": s.chunks, "answer_chars": s.answer.chars().count(), "ms": s.ms, "answer": dizin_core::text::truncate_chars(&s.answer, 200) }));
            let th = commands_chat::chat_threads(state.clone()).map_err(|e| anyhow::anyhow!(e))?;
            let msgs = commands_chat::chat_thread_messages(state.clone(), r.thread_id).map_err(|e| anyhow::anyhow!(e))?;
            println!("DIZIN_AUTOTEST threads {}", serde_json::json!({ "threads": th.len(), "messages_in_first": msgs.len() }));
        }
    }
    let dupes = commands_org::dupes_find(app.clone(), state.clone(), None, true).await.map_err(|e| anyhow::anyhow!(e))?;
    println!("DIZIN_AUTOTEST dupes {}", serde_json::to_string(&dupes.iter().map(|g| (g.kind.clone(), g.files.len(), g.wasted_bytes)).collect::<Vec<_>>())?);
    state.ai.stop().await;
    println!("DIZIN_AUTOTEST done");
    Ok(())
}
