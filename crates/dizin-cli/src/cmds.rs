//! `dizin index | search | watch | stats` — Faz 1 komutları (AI yok).

use crate::common::expand_tilde;
use dizin_pipeline::index as pipeline;
use dizin_pipeline::Cancel;
use anyhow::{Context, Result, bail};
use dizin_index::Index;
use dizin_scan::ScanOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub fn db_path(explicit: Option<&Path>) -> PathBuf {
    explicit
        .map(expand_tilde)
        .or_else(|| std::env::var_os("DIZIN_DB").map(PathBuf::from))
        .unwrap_or_else(|| dizin_core::paths::app_data_dir().join("index.db"))
}

fn extract_concurrency(requested: usize) -> usize {
    if requested > 0 {
        return requested;
    }
    std::thread::available_parallelism().map(|n| n.get().saturating_sub(1).max(1)).unwrap_or(2)
}

fn human_bytes(b: u64) -> String {
    const K: f64 = 1024.0;
    let b = b as f64;
    if b >= K * K * K { format!("{:.1} GB", b / (K * K * K)) } else if b >= K * K { format!("{:.1} MB", b / (K * K)) } else if b >= K { format!("{:.0} KB", b / K) } else { format!("{b} B") }
}

fn fmt_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

// ---------- index ----------

#[derive(clap::Args, Debug, Clone)]
pub struct IndexArgs {
    /// İndekslenecek kök klasör
    pub folder: PathBuf,
    /// Yalnızca metadata; içerik çıkarma yapma
    #[arg(long)]
    pub no_extract: bool,
    /// Çıkarma paralelliği (0 = çekirdek sayısı - 1)
    #[arg(long, default_value_t = 0)]
    pub jobs: usize,
    /// Bu boyutu aşan dosyaları tarama (bayt)
    #[arg(long)]
    pub max_file_size: Option<u64>,
    /// Alt klasör derinliği (varsayılan sınırsız; 1 = yalnızca klasörün kendisi)
    #[arg(long)]
    pub max_depth: Option<usize>,
    /// AI aşaması: kural etiketleri, embedding ve LLM etiket kuyrukları (modeller gerekir)
    #[arg(long)]
    pub ai: bool,
    /// Profil (klasik|ultralite|lite|plus); varsayılan RAM'e göre otomatik
    #[arg(long)]
    pub profile: Option<String>,
    #[arg(long)]
    pub skip_embed: bool,
    #[arg(long)]
    pub skip_label: bool,
    /// Bu koşuda en fazla N LLM etiketi (geliştirme)
    #[arg(long)]
    pub max_labels: Option<usize>,
    /// Sidecar log dosyası
    #[arg(long)]
    pub log: Option<PathBuf>,
}

pub async fn index(db: &Path, a: &IndexArgs) -> Result<()> {
    let root = expand_tilde(&a.folder);
    if !root.is_dir() {
        bail!("klasör yok: {}", root.display());
    }
    let idx = Index::open(db)?;
    let opts = ScanOptions { max_file_size: a.max_file_size, max_depth: a.max_depth, ..Default::default() };
    eprintln!("• tarama: {}", root.display());
    let rep = pipeline::scan_into_index(&idx, &root, &opts, &Cancel::default())?;
    eprintln!(
        "  {} dosya · {} yeni · {} değişmiş · {} aynı · {} silinmiş · {} ms ({:.0} dosya/sn)",
        rep.scanned, rep.inserted, rep.changed, rep.unchanged, rep.deleted, rep.scan_ms,
        rep.scanned as f64 / (rep.scan_ms.max(1) as f64 / 1000.0)
    );
    if a.no_extract {
        return Ok(());
    }
    let pending = idx.pending_jobs("extract")?;
    if pending == 0 {
        eprintln!("• çıkarma: kuyruk boş");
        if a.ai {
            crate::cmds_ai::ai_index_stage(&idx, &crate::cmds_ai::AiIndexOpts { profile: a.profile.clone(), skip_embed: a.skip_embed, skip_label: a.skip_label, max_labels: a.max_labels, log: a.log.clone() }).await?;
        }
        return Ok(());
    }
    let conc = extract_concurrency(a.jobs);
    if !dizin_extract::pdfium::available() {
        eprintln!("  uyarı: PDFium kütüphanesi bulunamadı; PDF metni çıkarılmayacak. `scripts/fetch-pdfium.sh` ve DIZIN_PDFIUM_DIR=<dizin> (veya <app_data>/bin).");
    }
    eprintln!("• çıkarma: {pending} dosya, {conc} paralel (PDFium: {})", if dizin_extract::pdfium::available() { "var" } else { "yok" });
    let mut last = Instant::now();
    let (done, errors, ms) = pipeline::drain_extract_queue(&idx, conc, &Cancel::default(), |done, errors, total| {
        if last.elapsed() > Duration::from_millis(500) {
            eprint!("\r  {done}/{total} · {errors} hata   ");
            let _ = std::io::stderr().flush();
            last = Instant::now();
        }
    })
    .await?;
    eprintln!("\r  {done} çıkarıldı · {errors} hata · {ms} ms ({:.1} dosya/sn)      ", done as f64 / (ms.max(1) as f64 / 1000.0));
    idx.optimize()?;
    if a.ai {
        crate::cmds_ai::ai_index_stage(&idx, &crate::cmds_ai::AiIndexOpts { profile: a.profile.clone(), skip_embed: a.skip_embed, skip_label: a.skip_label, max_labels: a.max_labels, log: a.log.clone() }).await?;
    }
    print_stats_line(&idx)?;
    Ok(())
}

// ---------- search ----------

#[derive(clap::Args, Debug, Clone)]
pub struct SearchArgs {
    /// Doğal dil sorgu ("geçen ay fatura pdf")
    pub query: Vec<String>,
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    #[arg(long)]
    pub json: bool,
    /// Son token önek eşleşsin (yazma anı davranışı); varsayılan kapalı
    #[arg(long)]
    pub prefix: bool,
    /// Tüm kelimeler uymazsa en uzun 3 kelimeyle OR araması (Klasik profil; büyük korpusta yavaş olabilir)
    #[arg(long)]
    pub or: bool,
    /// Yalnızca FTS (embedding olsa da vektör araması yapma)
    #[arg(long)]
    pub fts: bool,
    /// RRF vektör ağırlığı (varsayılan 0.65; kısa sorguda 0.45)
    #[arg(long)]
    pub w_vec: Option<f64>,
    #[arg(long)]
    pub profile: Option<String>,
    #[arg(long)]
    pub log: Option<PathBuf>,
}

pub async fn search(db: &Path, a: &SearchArgs) -> Result<()> {
    let idx = Index::open(db)?;
    let query = a.query.join(" ");
    let today = chrono::Local::now().date_naive();
    let mut parsed = dizin_search::parse_query(&query, today);
    // Kök ipucu: kök klasör adıyla eşleşiyorsa root_id filtresi, yol öneki kaldırılır
    if let Some(hint) = parsed.root_hints.first()
        && let Some(root) = idx.root_by_folder_name(&dizin_core::text::tr_fold(hint))? {
            parsed.filters.root_id = Some(root.id);
            parsed.filters.path_prefix_fold = None;
        }
    // Kategori ipucu: yalnızca etiket varsa sert filtre (Faz 2'ye kadar hep yumuşak)
    let cats: Vec<String> = parsed.category_hints.iter().filter(|c| idx.labels_count(c).unwrap_or(0) > 0).cloned().collect();
    parsed.filters.categories = cats;
    let opts = dizin_index::SearchOptions { prefix_last: a.prefix, or_fallback: a.or };
    // Vektör: embedding varsa ve modeller hazırsa sorgu embed'lenir (sidecar başlatma dahil ~1 sn; uygulama sıcak tutar)
    let qv = if a.fts { None } else { crate::cmds_ai::query_vector(&idx, &parsed.text, a.profile.as_deref(), a.log.clone()).await? };
    let t = Instant::now();
    let mode;
    let hits: Vec<dizin_search::HybridHit> = match &qv {
        Some((v, _)) => {
            mode = "hibrit";
            let mut w = dizin_search::HybridWeights::default();
            if let Some(wv) = a.w_vec { w.w_vec = wv; w.w_bm25 = 1.0 - wv; }
            dizin_search::search_hybrid(&idx, &parsed.text, Some(v), &parsed.filters, a.limit, &w, &opts)?
        }
        None => {
            mode = "fts";
            idx.search_fts_opts(&parsed.text, &parsed.filters, a.limit, &opts)?
                .into_iter()
                .enumerate()
                .map(|(i, h)| dizin_search::HybridHit { file: h.file, title: h.title, snippet: h.snippet, score: 0.0, rank_fts: Some(i + 1), rank_vec: None, bm25: Some(h.bm25), distance: None })
                .collect()
        }
    };
    let ms = t.elapsed().as_millis();
    let embed_ms = qv.as_ref().map(|(_, m)| *m).unwrap_or(0);
    if a.json {
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "query": query, "text": parsed.text, "chips": parsed.chips, "mode": mode, "hits": hits, "ms": ms, "embed_ms": embed_ms }))?);
        return Ok(());
    }
    if !parsed.chips.is_empty() {
        let chips: Vec<String> = parsed.chips.iter().map(|c| format!("[{}]", c.label)).collect();
        eprintln!("filtreler: {}  · metin: \"{}\"", chips.join(" "), parsed.text);
    }
    if hits.is_empty() {
        println!("sonuç yok ({mode}, {ms} ms)");
        return Ok(());
    }
    for (i, h) in hits.iter().enumerate() {
        print_hybrid_hit(i + 1, h);
    }
    eprintln!("{} sonuç · {mode} · arama {ms} ms{}", hits.len(), if embed_ms > 0 { format!(" · sorgu embedding + sidecar {embed_ms} ms") } else { String::new() });
    Ok(())
}

fn print_hybrid_hit(rank: usize, h: &dizin_search::HybridHit) {
    let f = &h.file;
    let title = h.title.as_deref().filter(|t| !t.is_empty() && *t != f.name).map(|t| format!(" — {t}")).unwrap_or_default();
    let src = match (h.rank_fts, h.rank_vec) {
        (Some(a), Some(b)) => format!("fts#{a} vec#{b}"),
        (Some(a), None) => format!("fts#{a}"),
        (None, Some(b)) => format!("vec#{b}"),
        _ => String::new(),
    };
    println!("{rank:>2}. {}{}  [{src}]", f.name, title);
    println!("    {} · {} · {} · {}", f.abs_path().display(), human_bytes(f.size), fmt_date(f.mtime_ms), f.kind);
    if let Some(s) = &h.snippet {
        println!("    {s}");
    }
}

// ---------- watch ----------

#[derive(clap::Args, Debug, Clone)]
pub struct WatchArgs {
    pub folder: PathBuf,
    #[arg(long, default_value_t = 500)]
    pub debounce_ms: u64,
    #[arg(long, default_value_t = 0)]
    pub jobs: usize,
    /// Her değişiklikten sonra AI aşaması (kural etiketleri, embedding, LLM etiket); sidecar oturum boyunca açık kalır
    #[arg(long)]
    pub ai: bool,
    #[arg(long)]
    pub profile: Option<String>,
    #[arg(long)]
    pub log: Option<PathBuf>,
}

pub async fn watch(db: &Path, a: &WatchArgs) -> Result<()> {
    let root = expand_tilde(&a.folder);
    let root = std::fs::canonicalize(&root).unwrap_or(root);
    let idx = Index::open(db)?;
    let conc = extract_concurrency(a.jobs);
    let rep = pipeline::scan_into_index(&idx, &root, &ScanOptions::default(), &Cancel::default())?;
    eprintln!("• başlangıç taraması: {} dosya ({} yeni, {} değişmiş) · {} ms", rep.scanned, rep.inserted, rep.changed, rep.scan_ms);
    let (done, errors, _) = pipeline::drain_extract_queue(&idx, conc, &Cancel::default(), |_, _, _| {}).await?;
    eprintln!("• çıkarma: {done} tamam, {errors} hata");
    let root_id = rep.root_id;
    let ai = if a.ai { Some(crate::cmds_ai::WatchAi::start(&idx, a.profile.as_deref(), a.log.clone()).await?) } else { None };

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<PathBuf>>();
    let _handle = dizin_scan::watch(std::slice::from_ref(&root), a.debounce_ms, move |paths| {
        let _ = tx.send(paths);
    })
    .context("izleyici başlatılamadı")?;
    eprintln!("• izleniyor: {} (Ctrl+C ile çık)", root.display());

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => { eprintln!("\n• durduruldu"); break; }
            Some(paths) = rx.recv() => {
                let t = Instant::now();
                let mut touched = 0usize;
                let mut rescan = false;
                for p in &paths {
                    if p == &root || p.is_dir() {
                        rescan = true;
                        continue;
                    }
                    if let Some(name) = p.file_name().map(|n| n.to_string_lossy())
                        && (name.starts_with('.') || dizin_scan::NEVER_INDEX_FILES.iter().any(|g| glob_match(g, &name)) || dizin_scan::DEFAULT_IGNORE_FILES.iter().any(|g| glob_match(g, &name))) {
                            continue;
                        }
                    if p.components().any(|c| dizin_scan::DEFAULT_IGNORE_DIRS.contains(&c.as_os_str().to_string_lossy().as_ref())) {
                        continue;
                    }
                    match pipeline::upsert_path(&idx, root_id, &root, p) {
                        Ok(Some(_)) => touched += 1,
                        Ok(None) => touched += 1,
                        Err(e) => tracing::warn!("{}: {e:#}", p.display()),
                    }
                }
                if rescan {
                    let r = pipeline::scan_into_index(&idx, &root, &ScanOptions::default(), &Cancel::default())?;
                    touched += r.inserted + r.changed + r.deleted;
                }
                let (done, errors, _) = pipeline::drain_extract_queue(&idx, conc, &Cancel::default(), |_, _, _| {}).await?;
                let ai_line = match &ai { Some(w) => w.run(&idx).await?, None => String::new() };
                eprintln!("  ↻ {} olay · {} dosya · {} çıkarıldı{}{} · {} ms", paths.len(), touched, done, if errors > 0 { format!(" · {errors} hata") } else { String::new() }, ai_line, t.elapsed().as_millis());
            }
        }
    }
    if let Some(w) = ai {
        w.close().await;
    }
    Ok(())
}

/// Basit glob: yalnızca "*.ext" ve tam ad; DEFAULT_IGNORE_FILES/NEVER_INDEX_FILES için yeterli.
fn glob_match(pattern: &str, name: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix('*') {
        name.ends_with(suffix)
    } else if let Some(prefix) = pattern.strip_suffix('*') {
        name.starts_with(prefix)
    } else {
        name == pattern
    }
}

// ---------- stats ----------

pub fn stats(db: &Path) -> Result<()> {
    let idx = Index::open(db)?;
    let s = idx.stats()?;
    println!("veritabanı : {} ({})", db.display(), human_bytes(s.db_bytes));
    println!("şema       : v{} · sqlite-vec {}", idx.schema_version()?, if idx.vec_available() { "✓" } else { "✗" });
    for r in idx.roots()? {
        println!("kök        : {} {}", r.path, if r.enabled { "" } else { "(kapalı)" });
    }
    println!("dosya      : {} · {}", s.files_total, human_bytes(s.total_bytes as u64));
    println!("durum      : {}", s.files_by_status.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" · "));
    println!("tür        : {}", s.files_by_kind.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" · "));
    if !s.jobs_pending.is_empty() {
        println!("kuyruk     : {}", s.jobs_pending.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" · "));
    }
    Ok(())
}

fn print_stats_line(idx: &Index) -> Result<()> {
    let s = idx.stats()?;
    eprintln!("• indeks: {} dosya · {} · durum: {}", s.files_total, human_bytes(s.total_bytes as u64), s.files_by_status.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "));
    Ok(())
}
