//! `dizin models`, `dizin eval` ve `index`/`search` için AI yardımcıları.

use dizin_pipeline::ai::{self as ai_stage, AiSession, parse_profile, profile_name};
use dizin_pipeline::Cancel;
use crate::common::expand_tilde;
use anyhow::{Context, Result, bail};
use dizin_core::Profile;
use dizin_index::{Index, SearchOptions};
use dizin_models::{Manifest, ModelManager};
use dizin_search::HybridWeights;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub fn manager() -> ModelManager {
    ModelManager::new(Manifest::embedded())
}

pub fn resolve_profile(mm: &ModelManager, explicit: Option<&str>) -> Result<Profile> {
    match explicit {
        Some(s) => parse_profile(s).with_context(|| format!("bilinmeyen profil: {s} (klasik|ultralite|lite|plus)")),
        None => Ok(mm.detect_profile()),
    }
}

fn mb(b: u64) -> f64 {
    b as f64 / 1_048_576.0
}

// ---------- models ----------

#[derive(clap::Args, Debug, Clone)]
pub struct ModelsArgs {
    #[command(subcommand)]
    pub cmd: ModelsCmd,
}

#[derive(clap::Subcommand, Debug, Clone)]
pub enum ModelsCmd {
    /// Profil, model ve PDFium durumu
    Status {
        #[arg(long)]
        profile: Option<String>,
    },
    /// Profilin modellerini indir (tek akış, SHA-256 doğrulamalı)
    Download {
        #[arg(long)]
        profile: Option<String>,
    },
    /// PDFium kütüphanesini indir ve yerleştir
    Pdfium,
}

pub async fn models(a: &ModelsArgs) -> Result<()> {
    let mm = manager();
    match &a.cmd {
        ModelsCmd::Status { profile } => {
            let p = resolve_profile(&mm, profile.as_deref())?;
            println!("profil      : {} {}", profile_name(p), if profile.is_none() { "(otomatik)" } else { "" });
            println!("model dizini: {}", mm.models_dir.display());
            println!("bin dizini  : {}", mm.bin_dir.display());
            for (spec, st) in mm.status(p)? {
                println!("  {:<22} {:>7.0} MB  {:?}", spec.id, mb(spec.size), st);
            }
            println!("pdfium      : {} {}", mm.pdfium_library_path().display(), if mm.pdfium_available() { "✓" } else { "✗" });
            println!("llama-server: {}", mm.sidecar_path().map(|p| p.display().to_string()).unwrap_or_else(|| "✗ (scripts/fetch-llama-server.sh)".into()));
            Ok(())
        }
        ModelsCmd::Download { profile } => {
            let p = resolve_profile(&mm, profile.as_deref())?;
            let mut last = Instant::now();
            let mut current = String::new();
            mm.ensure_models(p, |id, pr| {
                if id != current {
                    if !current.is_empty() {
                        eprintln!();
                    }
                    current = id.to_string();
                }
                if last.elapsed().as_millis() > 300 || pr.total.map(|t| pr.downloaded >= t).unwrap_or(false) {
                    eprint!("\r  {id}: {:.0} / {} MB   ", mb(pr.downloaded), pr.total.map(|t| format!("{:.0}", mb(t))).unwrap_or_else(|| "?".into()));
                    let _ = std::io::stderr().flush();
                    last = Instant::now();
                }
            })
            .await?;
            eprintln!("\n• modeller hazır ({})", profile_name(p));
            Ok(())
        }
        ModelsCmd::Pdfium => {
            let path = mm.ensure_pdfium(|pr| {
                eprint!("\r  pdfium: {:.1} MB   ", mb(pr.downloaded));
                let _ = std::io::stderr().flush();
            })
            .await?;
            eprintln!("\n• pdfium: {}", path.display());
            Ok(())
        }
    }
}

// ---------- index --ai aşaması ----------

pub struct AiIndexOpts {
    pub profile: Option<String>,
    pub skip_embed: bool,
    pub skip_label: bool,
    pub max_labels: Option<usize>,
    pub log: Option<PathBuf>,
}

pub async fn ai_index_stage(idx: &Index, o: &AiIndexOpts) -> Result<()> {
    let mm = manager();
    let profile = resolve_profile(&mm, o.profile.as_deref())?;
    if profile == Profile::Klasik {
        eprintln!("• AI: Klasik profil (model yok) — atlandı");
        return Ok(());
    }
    if !mm.all_present(profile) {
        eprintln!("• AI: modeller eksik (`dizin models download --profile {}`) — atlandı", profile_name(profile));
        return Ok(());
    }
    let (embed_jobs, ruled, to_llm) = ai_stage::backfill_ai_jobs(idx, profile.embed_dim())?;
    eprintln!("• AI ({}): {embed_jobs} embedding işi · kural etiketi {ruled} · LLM'e giden {to_llm} · {}", profile_name(profile), ai_stage::queue_line(idx));
    if o.skip_embed && o.skip_label {
        return Ok(());
    }
    let session = AiSession::start_or_attach(&mm, profile, o.log.clone()).await?;
    eprintln!("• sidecar {} ({})", if session.is_attached() { "uygulamanınkine bağlanıldı".to_string() } else { format!("hazır {} ms", session.ready_ms) }, profile_name(session.profile));
    if !o.skip_embed {
        let mut last = Instant::now();
        let (done, errors, ms) = ai_stage::drain_embed_queue(idx, &session.client, None, &Cancel::default(), |d, e, t| {
            if last.elapsed().as_millis() > 500 {
                eprint!("\r  embedding {d}/{t} · {e} hata   ");
                let _ = std::io::stderr().flush();
                last = Instant::now();
            }
        })
        .await?;
        eprintln!("\r  embedding: {done} belge · {errors} hata · {ms} ms ({:.1} belge/sn)        ", done as f64 / (ms.max(1) as f64 / 1000.0));
    }
    if !o.skip_label {
        let mut last = Instant::now();
        let (done, errors, ms) = ai_stage::drain_label_queue(idx, &session.client, 2, o.max_labels, &Cancel::default(), |d, e, t| {
            if last.elapsed().as_millis() > 500 {
                eprint!("\r  etiket {d}/{t} · {e} hata   ");
                let _ = std::io::stderr().flush();
                last = Instant::now();
            }
        })
        .await?;
        eprintln!("\r  etiket (LLM): {done} dosya · {errors} hata · {ms} ms ({:.0} ms/dosya)        ", ms as f64 / done.max(1) as f64);
    }
    eprintln!("  RSS: {} MB · {}", dizin_models::sidecar::llama_rss_bytes() / 1_048_576, ai_stage::queue_line(idx));
    session.close().await;
    Ok(())
}

// ---------- search için sorgu embedding ----------

/// Embedding varsa ve modeller hazırsa sorgu vektörü; yoksa None (yalnızca FTS).
pub async fn query_vector(idx: &Index, text: &str, profile: Option<&str>, log: Option<PathBuf>) -> Result<Option<(Vec<f32>, u128)>> {
    if text.trim().is_empty() || idx.embedding_count()? == 0 {
        return Ok(None);
    }
    let mm = manager();
    let p = resolve_profile(&mm, profile)?;
    if p == Profile::Klasik || !mm.all_present(p) || mm.sidecar_path().is_none() {
        return Ok(None);
    }
    let session = AiSession::start_or_attach(&mm, p, log).await?;
    let t = Instant::now();
    let v = ai_stage::embed_query(&session.client, text).await?;
    let ms = t.elapsed().as_millis() + session.ready_ms;
    session.close().await;
    Ok(Some((v, ms)))
}

// ---------- eval ----------

#[derive(clap::Args, Debug, Clone)]
pub struct EvalArgs {
    /// Sorgu fixture'ı (JSON: [{query, expect:[...], note}])
    #[arg(long, default_value = "fixtures/faz0-queries.json")]
    pub queries: PathBuf,
    /// Denenecek w_vec değerleri (w_bm25 = 1 - w_vec)
    #[arg(long, value_delimiter = ',', default_values_t = vec![0.5, 0.65, 0.8])]
    pub w_vec: Vec<f64>,
    #[arg(long)]
    pub profile: Option<String>,
    #[arg(long, default_value_t = 5)]
    pub k: usize,
    #[arg(long)]
    pub log: Option<PathBuf>,
}

#[derive(serde::Deserialize)]
struct QueryCase {
    query: String,
    expect: Vec<String>,
    #[serde(default)]
    note: String,
}

fn rank_of(paths: &[String], expect: &[String]) -> Option<usize> {
    let exp: Vec<String> = expect.iter().map(|e| dizin_core::text::tr_fold(e)).collect();
    paths.iter().position(|p| {
        let f = dizin_core::text::tr_fold(p);
        exp.iter().any(|e| f.contains(e.as_str()))
    }).map(|i| i + 1)
}

pub async fn eval(db: &Path, a: &EvalArgs) -> Result<()> {
    let idx = Index::open(db)?;
    let cases: Vec<QueryCase> = serde_json::from_str(&std::fs::read_to_string(expand_tilde(&a.queries))?)?;
    if idx.embedding_count()? == 0 {
        bail!("indekste embedding yok; önce `dizin index <klasör> --ai`");
    }
    let mm = manager();
    let profile = resolve_profile(&mm, a.profile.as_deref())?;
    let session = AiSession::start_or_attach(&mm, profile, a.log.clone()).await?;
    eprintln!("• sidecar {} ms · {} dosya · {} embedding", session.ready_ms, idx.stats()?.files_total, idx.embedding_count()?);

    // Sorgu vektörleri ve kural filtreleri bir kez
    let today = chrono::Local::now().date_naive();
    let mut prepared = Vec::new();
    let t = Instant::now();
    for c in &cases {
        let parsed = dizin_search::parse_query(&c.query, today);
        let qv = ai_stage::embed_query(&session.client, &parsed.text).await?;
        prepared.push((c, parsed, qv));
    }
    let embed_ms = t.elapsed().as_millis();
    session.close().await;

    let fts_opts = SearchOptions::default();
    let mut modes: Vec<(String, Option<f64>)> = vec![("fts".into(), None), ("vec".into(), Some(1.0))];
    for w in &a.w_vec {
        modes.push((format!("rrf w_vec={w}"), Some(*w)));
    }
    println!("{:<16} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}", "mod", "lit@1", "lit@5", "par@1", "par@5", "top@1", "top@5", "ms/sorgu");
    for (name, w) in &modes {
        let mut lit = (0, 0, 0);
        let mut par = (0, 0, 0);
        let mut total_ms = 0u128;
        for (c, parsed, qv) in &prepared {
            let t = Instant::now();
            let paths: Vec<String> = match w {
                None => idx.search_fts_opts(&parsed.text, &parsed.filters, a.k, &fts_opts)?.into_iter().map(|h| h.file.rel_path).collect(),
                Some(wv) => {
                    let weights = HybridWeights { w_vec: *wv, w_bm25: 1.0 - *wv, w_vec_short: if *wv >= 1.0 { 1.0 } else { 0.45 }, w_bm25_short: if *wv >= 1.0 { 0.0 } else { 0.55 }, ..Default::default() };
                    dizin_search::search_hybrid(&idx, &parsed.text, Some(qv), &parsed.filters, a.k, &weights, &fts_opts)?.into_iter().map(|h| h.file.rel_path).collect()
                }
            };
            total_ms += t.elapsed().as_millis();
            let r = rank_of(&paths, &c.expect);
            let slot = if c.note == "paraphrase" { &mut par } else { &mut lit };
            slot.2 += 1;
            if r == Some(1) { slot.0 += 1; }
            if r.is_some() { slot.1 += 1; }
        }
        println!(
            "{:<16} {:>5}/{:<2} {:>5}/{:<2} {:>5}/{:<2} {:>5}/{:<2} {:>5}/{:<2} {:>5}/{:<2} {:>8.1}",
            name, lit.0, lit.2, lit.1, lit.2, par.0, par.2, par.1, par.2, lit.0 + par.0, lit.2 + par.2, lit.1 + par.1, lit.2 + par.2,
            total_ms as f64 / cases.len() as f64
        );
    }
    println!("sorgu embedding: {} sorgu {} ms (sidecar hazır dahil değil)", cases.len(), embed_ms);
    Ok(())
}

// ---------- watch --ai ----------

/// `watch` için açık tutulan AI oturumu: her olay grubundan sonra kural etiketleri + embedding + LLM etiket kuyrukları boşaltılır.
pub struct WatchAi {
    session: AiSession,
    dim: usize,
}

impl WatchAi {
    pub async fn start(idx: &Index, profile: Option<&str>, log: Option<PathBuf>) -> Result<Self> {
        let mm = manager();
        let p = resolve_profile(&mm, profile)?;
        if p == Profile::Klasik || !mm.all_present(p) {
            bail!("AI izleme için modeller gerekli (`dizin models download`)");
        }
        let dim = p.embed_dim();
        let (e, r, l) = ai_stage::backfill_ai_jobs(idx, dim)?;
        let session = AiSession::start_or_attach(&mm, p, log).await?;
        eprintln!("• AI ({}): sidecar {} ms · başlangıç: {e} embedding, {r} kural etiketi, {l} LLM etiketi", profile_name(p), session.ready_ms);
        if !session.is_attached() {
            let _ = dizin_pipeline::write_sidecar_info(&session.info());
        }
        let w = Self { session, dim };
        let line = w.run(idx).await?;
        if !line.is_empty() {
            eprintln!("  {}", line.trim_start_matches(" · "));
        }
        Ok(w)
    }

    pub async fn run(&self, idx: &Index) -> Result<String> {
        ai_stage::backfill_ai_jobs(idx, self.dim)?;
        let (e, ee, _) = ai_stage::drain_embed_queue(idx, &self.session.client, None, &Cancel::default(), |_, _, _| {}).await?;
        let (l, le, _) = ai_stage::drain_label_queue(idx, &self.session.client, 2, None, &Cancel::default(), |_, _, _| {}).await?;
        if e + l + ee + le == 0 {
            return Ok(String::new());
        }
        Ok(format!(" · AI: {e} embedding, {l} LLM etiketi{}", if ee + le > 0 { format!(", {} hata", ee + le) } else { String::new() }))
    }

    pub async fn close(self) {
        if !self.session.is_attached() {
            dizin_pipeline::remove_sidecar_info();
        }
        self.session.close().await;
    }
}
