//! Faz 0 kalite ve performans testi (spec §16 Faz 0).
//! Gerçek bir klasörden örneklem alır; çıkarma → kural → LLM etiket → embedding → sorgu → kümeleme → rapor.

use crate::common::{Common, expand_tilde, mb, today};
use dizin_cluster::kmeans;
use crate::sample;
use anyhow::{Context, Result};
use dizin_ai::{ChatStats, ClusterName, DocInput, FileCtx, LabelOut, QueryFilters, RepFile, cosine, label_file, name_cluster, parse_query};
use dizin_core::text::{tr_fold, truncate_chars};
use dizin_core::{Category, RuleMatch, classify_by_rules};
use dizin_extract::{Extracted, Kind};
use dizin_models::Manifest;
use dizin_models::sidecar::llama_rss_bytes;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(clap::Args, Debug, Clone)]
pub struct BenchArgs {
    /// Test edilecek klasör (örn. ~/Downloads)
    pub folder: PathBuf,
    #[arg(long, default_value_t = 200)]
    pub limit: usize,
    #[arg(long, default_value_t = 42)]
    pub seed: u64,
    /// Sorgu fixture'ı: JSON [{ "query": "...", "expect": ["ad parçası", ...], "note": "" }]
    #[arg(long)]
    pub queries: Option<PathBuf>,
    #[arg(long, default_value = "docs/faz0")]
    pub out: PathBuf,
    /// Küme sayısı (varsayılan: sqrt(n/2), 4..12 aralığında)
    #[arg(long)]
    pub k: Option<usize>,
    /// LLM etiketleme eşzamanlılığı (preset `parallel = 2`)
    #[arg(long, default_value_t = 2)]
    pub concurrency: usize,
    /// Kural güveni bu eşiğin altındaysa LLM'e danışılır
    #[arg(long, default_value_t = 0.8)]
    pub rule_threshold: f32,
    /// Rapor dosya adı etiketi (varsayılan: chat model id)
    #[arg(long)]
    pub tag: Option<String>,
    /// Alt klasör derinliği (1 = yalnızca klasörün kendisi)
    #[arg(long, default_value_t = 1)]
    pub max_depth: usize,
}

#[derive(Serialize, Clone)]
struct LlmLabel {
    category: Category,
    confidence: f32,
    title: String,
    latency_ms: u128,
    prompt_tokens: u64,
    completion_tokens: u64,
}

#[derive(Serialize)]
struct FileRow {
    idx: usize,
    name: String,
    rel: String,
    ext: Option<String>,
    size: u64,
    mtime: String,
    kind: Kind,
    extract_ms: u128,
    text_chars: usize,
    extract_error: Option<String>,
    extracted_title: Option<String>,
    rule: Option<RuleMatch>,
    llm: Option<LlmLabel>,
    llm_error: Option<String>,
    final_category: Category,
    final_source: String,
    #[serde(skip)]
    excerpt: String,
    #[serde(skip)]
    folder: String,
}

#[derive(Deserialize, Clone)]
struct QueryCase {
    query: String,
    expect: Vec<String>,
    #[serde(default)]
    note: String,
}

#[derive(Serialize)]
struct QueryResult {
    query: String,
    expect: Vec<String>,
    note: String,
    hit_rank: Option<usize>,
    top: Vec<(String, f32)>,
    embed_ms: u128,
    parsed: Option<QueryFilters>,
    parse_ms: u128,
    parse_error: Option<String>,
}

#[derive(Serialize)]
struct ClusterRow {
    id: usize,
    size: usize,
    reps: Vec<String>,
    name: Option<ClusterName>,
    latency_ms: u128,
    error: Option<String>,
    members: Vec<String>,
}

#[derive(Serialize, Default)]
struct Timings {
    sidecar_ready_ms: u128,
    embed_load_ms: u128,
    chat_load_ms: u128,
    extract_total_ms: u128,
    llm_label_total_ms: u128,
    embed_total_ms: u128,
    queries_total_ms: u128,
    cluster_total_ms: u128,
    total_ms: u128,
}

#[derive(Serialize)]
struct Report {
    generated_at: String,
    folder: String,
    chat_model: String,
    embed_model: String,
    embed_dim: usize,
    llama_server_tag: String,
    n_files: usize,
    rule_threshold: f32,
    timings: Timings,
    rss_mb: BTreeMap<String, u64>,
    files: Vec<FileRow>,
    queries: Vec<QueryResult>,
    clusters: Vec<ClusterRow>,
}

fn folder_tail(path: &Path) -> String {
    let parent = match path.parent() {
        Some(p) => p,
        None => return String::new(),
    };
    let comps: Vec<String> = parent.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    comps.into_iter().rev().collect::<Vec<_>>().join("/")
}

fn fmt_time(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn pct(sorted: &[u128], p: f64) -> u128 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub async fn run(common: &Common, a: &BenchArgs) -> Result<()> {
    let manifest = Manifest::embedded();
    let t_total = Instant::now();
    let folder = expand_tilde(&a.folder);
    std::fs::create_dir_all(&a.out)?;
    let tag = a.tag.clone().unwrap_or_else(|| common.chat_model.clone());
    let mut timings = Timings::default();
    let mut rss: BTreeMap<String, u64> = BTreeMap::new();

    // [0] Sorgular (örneklem hedefleri kesin dahil edilsin diye önce okunur)
    let cases: Vec<QueryCase> = match &a.queries {
        Some(qp) => serde_json::from_str(&std::fs::read_to_string(qp).with_context(|| qp.display().to_string())?)?,
        None => Vec::new(),
    };
    let must_include: Vec<String> = cases.iter().flat_map(|c| c.expect.iter().map(|e| tr_fold(e))).collect();

    // [1] Örneklem
    let files = sample::sample_folder(&folder, a.limit, a.seed, &must_include, a.max_depth)?;
    let n = files.len();
    let sample_path = a.out.join(format!("sample-{n}.txt"));
    std::fs::write(&sample_path, files.iter().map(|f| f.rel.clone()).collect::<Vec<_>>().join("\n"))?;
    eprintln!("[1/7] örneklem: {n} dosya → {}", sample_path.display());

    // [2] Çıkarma (4 paralel, sıra korunur)
    let t = Instant::now();
    let extracted: Vec<Extracted> = futures::stream::iter(files.iter().cloned())
        .map(|f| tokio::task::spawn_blocking(move || dizin_extract::extract(&f.path, 4000)))
        .buffered(4)
        .map(|r| r.expect("extract görevi"))
        .collect()
        .await;
    timings.extract_total_ms = t.elapsed().as_millis();
    eprintln!("[2/7] çıkarma: {} ms", timings.extract_total_ms);

    // [3] Kural motoru
    let mut rows: Vec<FileRow> = files
        .iter()
        .zip(extracted)
        .enumerate()
        .map(|(i, (f, e))| {
            let has_camera = e.meta.get("has_camera_exif").and_then(|v| v.as_bool()).unwrap_or(false);
            let rule = classify_by_rules(&f.name, f.ext.as_deref(), has_camera);
            let (final_category, final_source) = match &rule {
                Some(r) => (r.category, "rule".to_string()),
                None => (Category::Diger, "none".to_string()),
            };
            FileRow {
                idx: i,
                name: f.name.clone(),
                rel: f.rel.clone(),
                ext: f.ext.clone(),
                size: f.size,
                mtime: fmt_time(f.mtime),
                kind: e.kind,
                extract_ms: e.elapsed_ms,
                text_chars: e.text.chars().count(),
                extract_error: e.error,
                extracted_title: e.title,
                rule,
                llm: None,
                llm_error: None,
                final_category,
                final_source,
                excerpt: e.text,
                folder: folder_tail(&f.path),
            }
        })
        .collect();
    let rule_confident = rows.iter().filter(|r| r.rule.as_ref().map(|m| m.confidence >= a.rule_threshold).unwrap_or(false)).count();
    eprintln!("[3/7] kural motoru: {rule_confident}/{n} dosya LLM'siz çözüldü");

    // [4] Sidecar + model yükleme
    let (sc, client, ready) = common.start(&manifest).await?;
    timings.sidecar_ready_ms = ready.as_millis();
    rss.insert("1_router".into(), mb(llama_rss_bytes()));
    let t = Instant::now();
    client.embed_query("ısınma").await.context("embedding modeli yüklenemedi")?;
    timings.embed_load_ms = t.elapsed().as_millis();
    rss.insert("2_embed_loaded".into(), mb(llama_rss_bytes()));
    let t = Instant::now();
    let warm = label_file(&client, &FileCtx { name: "isinma.txt", folder: "tmp", excerpt: "merhaba dünya" }).await;
    timings.chat_load_ms = t.elapsed().as_millis();
    if let Err(e) = &warm {
        eprintln!("  uyarı: chat ısınma hatası: {e:#}");
    }
    rss.insert("3_chat_loaded".into(), mb(llama_rss_bytes()));
    eprintln!("[4/7] sidecar {} ms · embed yükleme {} ms · chat yükleme {} ms · RSS {} MB", timings.sidecar_ready_ms, timings.embed_load_ms, timings.chat_load_ms, rss["3_chat_loaded"]);

    // [5] LLM etiketleme (kural yok veya güven eşiğin altında)
    let need: Vec<usize> = rows.iter().filter(|r| r.rule.as_ref().map(|m| m.confidence < a.rule_threshold).unwrap_or(true)).map(|r| r.idx).collect();
    let t = Instant::now();
    let jobs = need.iter().copied().map(|i| {
        let client = client.clone();
        let name = rows[i].name.clone();
        let folder = rows[i].folder.clone();
        let excerpt = rows[i].excerpt.clone();
        async move {
            let r: Result<(LabelOut, ChatStats)> = label_file(&client, &FileCtx { name: &name, folder: &folder, excerpt: &excerpt }).await;
            (i, r)
        }
    });
    let results: Vec<(usize, Result<(LabelOut, ChatStats)>)> = futures::stream::iter(jobs).buffer_unordered(a.concurrency.max(1)).collect().await;
    let mut llm_errors = 0usize;
    for (i, r) in results {
        match r {
            Ok((l, s)) => {
                rows[i].final_category = l.category;
                rows[i].final_source = "llm".into();
                rows[i].llm = Some(LlmLabel { category: l.category, confidence: l.confidence, title: l.title, latency_ms: s.latency_ms, prompt_tokens: s.prompt_tokens, completion_tokens: s.completion_tokens });
            }
            Err(e) => {
                llm_errors += 1;
                rows[i].llm_error = Some(format!("{e:#}"));
                if rows[i].rule.is_none() {
                    rows[i].final_source = "fallback".into();
                }
            }
        }
    }
    timings.llm_label_total_ms = t.elapsed().as_millis();
    rss.insert("4_after_labels".into(), mb(llama_rss_bytes()));
    eprintln!("[5/7] LLM etiket: {} çağrı, {} hata, {} ms", need.len(), llm_errors, timings.llm_label_total_ms);

    // [6] Embedding (16'lık toplu istekler)
    let t = Instant::now();
    let mut vecs: Vec<Vec<f32>> = Vec::with_capacity(n);
    for chunk in rows.chunks(16) {
        let docs: Vec<DocInput<'_>> = chunk
            .iter()
            .map(|r| DocInput { name: &r.name, folder: &r.folder, title: r.llm.as_ref().map(|l| l.title.as_str()).or(r.extracted_title.as_deref()), excerpt: &r.excerpt })
            .collect();
        let v = client.embed_documents(&docs).await.with_context(|| format!("embedding batch (ilk: {})", chunk[0].rel))?;
        vecs.extend(v);
    }
    timings.embed_total_ms = t.elapsed().as_millis();
    rss.insert("5_after_embed".into(), mb(llama_rss_bytes()));
    eprintln!("[6/7] embedding: {} belge, {} ms, {:.1} belge/sn", n, timings.embed_total_ms, n as f64 / (timings.embed_total_ms.max(1) as f64 / 1000.0));

    // [7a] Sorgular
    let mut queries = Vec::new();
    let t = Instant::now();
    {
        for c in cases {
            let t1 = Instant::now();
            let qv = client.embed_query(&c.query).await?;
            let embed_ms = t1.elapsed().as_millis();
            let mut scored: Vec<(usize, f32)> = vecs.iter().enumerate().map(|(i, v)| (i, cosine(&qv, v))).collect();
            scored.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(Ordering::Equal));
            let top: Vec<(String, f32)> = scored.iter().take(5).map(|(i, s)| (rows[*i].rel.clone(), *s)).collect();
            let expects: Vec<String> = c.expect.iter().map(|e| tr_fold(e)).collect();
            let hit_rank = scored
                .iter()
                .take(10)
                .position(|(i, _)| {
                    let f = tr_fold(&rows[*i].rel);
                    expects.iter().any(|e| f.contains(e.as_str()))
                })
                .map(|p| p + 1);
            let t2 = Instant::now();
            let (parsed, parse_error) = match parse_query(&client, &c.query, &today()).await {
                Ok((p, _)) => (Some(p), None),
                Err(e) => (None, Some(format!("{e:#}"))),
            };
            queries.push(QueryResult { query: c.query, expect: c.expect, note: c.note, hit_rank, top, embed_ms, parsed, parse_ms: t2.elapsed().as_millis(), parse_error });
        }
    }
    timings.queries_total_ms = t.elapsed().as_millis();
    if !queries.is_empty() {
        let h1 = queries.iter().filter(|q| q.hit_rank == Some(1)).count();
        let h5 = queries.iter().filter(|q| q.hit_rank.map(|r| r <= 5).unwrap_or(false)).count();
        eprintln!("[7a] sorgular: {} · hit@1 {} · hit@5 {}", queries.len(), h1, h5);
    }

    // [7b] Kümeleme + isimlendirme
    let t = Instant::now();
    let k = a.k.unwrap_or_else(|| (((n as f64) / 2.0).sqrt().round() as usize).clamp(4, 12));
    let km = kmeans::kmeans(&vecs, k, 25, a.seed);
    let scope = folder.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut clusters = Vec::new();
    for j in 0..km.centroids.len() {
        let mut members: Vec<(usize, f32)> = km.assignments.iter().enumerate().filter(|(_, c)| **c == j).map(|(i, _)| (i, kmeans::distance(&vecs[i], &km.centroids[j]))).collect();
        members.sort_by(|x, y| x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal));
        let reps: Vec<RepFile> = members
            .iter()
            .take(10)
            .map(|(i, _)| RepFile { name: rows[*i].name.clone(), title: rows[*i].llm.as_ref().map(|l| l.title.clone()).or_else(|| rows[*i].extracted_title.clone()) })
            .collect();
        let (name, latency_ms, error) = if members.len() >= 3 {
            match name_cluster(&client, &reps, &scope).await {
                Ok((nm, s)) => (Some(nm), s.latency_ms, None),
                Err(e) => (None, 0, Some(format!("{e:#}"))),
            }
        } else {
            (None, 0, Some("küme çok küçük (<3)".into()))
        };
        clusters.push(ClusterRow { id: j, size: members.len(), reps: reps.iter().map(|r| r.name.clone()).collect(), name, latency_ms, error, members: members.iter().map(|(i, _)| rows[*i].rel.clone()).collect() });
    }
    clusters.sort_by_key(|c| std::cmp::Reverse(c.size));
    timings.cluster_total_ms = t.elapsed().as_millis();
    rss.insert("6_after_cluster".into(), mb(llama_rss_bytes()));
    eprintln!("[7b] kümeleme: k={} · {} ms", km.centroids.len(), timings.cluster_total_ms);

    sc.stop().await;
    timings.total_ms = t_total.elapsed().as_millis();

    let report = Report {
        generated_at: chrono::Local::now().to_rfc3339(),
        folder: folder.display().to_string(),
        chat_model: common.chat_model.clone(),
        embed_model: common.embed_model.clone(),
        embed_dim: common.embed_dim,
        llama_server_tag: manifest.llama_server.tag.clone(),
        n_files: n,
        rule_threshold: a.rule_threshold,
        timings,
        rss_mb: rss,
        files: rows,
        queries,
        clusters,
    };
    let json_path = a.out.join(format!("report-{tag}.json"));
    std::fs::write(&json_path, serde_json::to_string_pretty(&report)?)?;
    let md_path = a.out.join(format!("report-{tag}.md"));
    std::fs::write(&md_path, render_md(&report))?;
    eprintln!("rapor: {} · {}", md_path.display(), json_path.display());
    Ok(())
}

fn esc(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn render_md(r: &Report) -> String {
    let mut s = String::new();
    let n = r.n_files.max(1) as f64;
    let _ = writeln!(s, "# Faz 0 Kalite Raporu — {}\n", r.chat_model);
    let _ = writeln!(s, "| | |\n|---|---|");
    let _ = writeln!(s, "| Tarih | {} |", r.generated_at);
    let _ = writeln!(s, "| Klasör | `{}` |", r.folder);
    let _ = writeln!(s, "| Örneklem | {} dosya |", r.n_files);
    let _ = writeln!(s, "| Embedding | {} · {} boyut |", r.embed_model, r.embed_dim);
    let _ = writeln!(s, "| LLM | {} |", r.chat_model);
    let _ = writeln!(s, "| llama-server | {} |", r.llama_server_tag);
    let _ = writeln!(s, "| Kural eşiği | {} |\n", r.rule_threshold);

    // Zamanlama
    let t = &r.timings;
    let llm_rows: Vec<&FileRow> = r.files.iter().filter(|f| f.llm.is_some()).collect();
    let mut lat: Vec<u128> = llm_rows.iter().map(|f| f.llm.as_ref().unwrap().latency_ms).collect();
    lat.sort();
    let avg_lat = if lat.is_empty() { 0 } else { lat.iter().sum::<u128>() / lat.len() as u128 };
    let avg_pt = if llm_rows.is_empty() { 0 } else { llm_rows.iter().map(|f| f.llm.as_ref().unwrap().prompt_tokens).sum::<u64>() / llm_rows.len() as u64 };
    let avg_ct = if llm_rows.is_empty() { 0 } else { llm_rows.iter().map(|f| f.llm.as_ref().unwrap().completion_tokens).sum::<u64>() / llm_rows.len() as u64 };
    let _ = writeln!(s, "## Zamanlama ve kaynak\n");
    let _ = writeln!(s, "| Aşama | Süre |\n|---|---|");
    let _ = writeln!(s, "| Sidecar /health | {} ms |", t.sidecar_ready_ms);
    let _ = writeln!(s, "| Embedding modeli yükleme (ilk istek) | {} ms |", t.embed_load_ms);
    let _ = writeln!(s, "| Chat modeli yükleme (ilk istek) | {} ms |", t.chat_load_ms);
    let _ = writeln!(s, "| İçerik çıkarma ({} dosya, 4 paralel) | {} ms · {:.0} ms/dosya |", r.n_files, t.extract_total_ms, t.extract_total_ms as f64 / n);
    let _ = writeln!(s, "| LLM etiketleme ({} çağrı) | {} ms · ort {} ms · p50 {} · p95 {} · {}+{} token/çağrı |", llm_rows.len(), t.llm_label_total_ms, avg_lat, pct(&lat, 0.5), pct(&lat, 0.95), avg_pt, avg_ct);
    let _ = writeln!(s, "| Embedding ({} belge, 16'lık batch) | {} ms · {:.1} belge/sn |", r.n_files, t.embed_total_ms, n / (t.embed_total_ms.max(1) as f64 / 1000.0));
    let _ = writeln!(s, "| Sorgular ({}) | {} ms |", r.queries.len(), t.queries_total_ms);
    let _ = writeln!(s, "| Kümeleme + isimlendirme ({} küme) | {} ms |", r.clusters.len(), t.cluster_total_ms);
    let _ = writeln!(s, "| **Toplam** | **{:.1} sn** |\n", t.total_ms as f64 / 1000.0);
    let _ = writeln!(s, "RSS (llama-server süreç ağacı): {}\n", r.rss_mb.iter().map(|(k, v)| format!("{k} {v} MB")).collect::<Vec<_>>().join(" · "));

    // Örneklem bileşimi
    let _ = writeln!(s, "## Örneklem ve çıkarma\n");
    let mut by_ext: BTreeMap<String, (usize, u128, usize, usize)> = BTreeMap::new();
    for f in &r.files {
        let e = by_ext.entry(f.ext.clone().unwrap_or_else(|| "(yok)".into())).or_default();
        e.0 += 1;
        e.1 += f.extract_ms;
        e.2 += f.text_chars;
        if f.extract_error.is_some() {
            e.3 += 1;
        }
    }
    let mut ext_rows: Vec<_> = by_ext.into_iter().collect();
    ext_rows.sort_by_key(|(_, v)| std::cmp::Reverse(v.0));
    let _ = writeln!(s, "| Uzantı | n | Çıkarma ort ms | Ort karakter | Hata |\n|---|---|---|---|---|");
    for (k, (cnt, ms, chars, err)) in ext_rows {
        let _ = writeln!(s, "| {k} | {cnt} | {} | {} | {err} |", ms / cnt as u128, chars / cnt);
    }
    let errs: Vec<&FileRow> = r.files.iter().filter(|f| f.extract_error.is_some()).collect();
    if !errs.is_empty() {
        let _ = writeln!(s, "\nÇıkarma hataları:\n");
        for f in errs.iter().take(30) {
            let _ = writeln!(s, "- `{}` — {}", esc(&f.rel), esc(f.extract_error.as_deref().unwrap_or("")));
        }
    }

    // Etiketleme
    let rule_conf = r.files.iter().filter(|f| f.rule.as_ref().map(|m| m.confidence >= r.rule_threshold).unwrap_or(false)).count();
    let llm_err = r.files.iter().filter(|f| f.llm_error.is_some()).count();
    let _ = writeln!(s, "\n## Etiketleme\n");
    let _ = writeln!(s, "- Kural motoru LLM'siz çözdü: **{} / {} (%{:.0})**", rule_conf, r.n_files, 100.0 * rule_conf as f64 / n);
    let _ = writeln!(s, "- LLM'e danışıldı: **{}** (%{:.0}) · hata: {}", llm_rows.len() + llm_err, 100.0 * (llm_rows.len() + llm_err) as f64 / n, llm_err);
    let mut dist: BTreeMap<String, usize> = BTreeMap::new();
    for f in &r.files {
        *dist.entry(f.final_category.to_string()).or_default() += 1;
    }
    let mut dist: Vec<_> = dist.into_iter().collect();
    dist.sort_by_key(|(_, v)| std::cmp::Reverse(*v));
    let _ = writeln!(s, "- Kategori dağılımı: {}\n", dist.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(" · "));
    let _ = writeln!(s, "### LLM etiketleri (insan değerlendirmesi için)\n");
    let _ = writeln!(s, "| # | Dosya | Kural | LLM kategori | Güven | LLM başlık | ms |\n|---|---|---|---|---|---|---|");
    for f in r.files.iter().filter(|f| f.llm.is_some() || f.llm_error.is_some()) {
        let rule = f.rule.as_ref().map(|m| format!("{} ({:.1})", m.category, m.confidence)).unwrap_or_else(|| "—".into());
        match &f.llm {
            Some(l) => {
                let _ = writeln!(s, "| {} | `{}` | {} | **{}** | {:.2} | {} | {} |", f.idx, esc(truncate_chars(&f.rel, 60)), rule, l.category, l.confidence, esc(&l.title), l.latency_ms);
            }
            None => {
                let _ = writeln!(s, "| {} | `{}` | {} | HATA | | {} | |", f.idx, esc(truncate_chars(&f.rel, 60)), rule, esc(truncate_chars(f.llm_error.as_deref().unwrap_or(""), 80)));
            }
        }
    }

    // Arama
    if !r.queries.is_empty() {
        let h1 = r.queries.iter().filter(|q| q.hit_rank == Some(1)).count();
        let h5 = r.queries.iter().filter(|q| q.hit_rank.map(|x| x <= 5).unwrap_or(false)).count();
        let qn = r.queries.len() as f64;
        let _ = writeln!(s, "\n## Anlamsal arama ({} sorgu)\n", r.queries.len());
        let _ = writeln!(s, "- **hit@1: {} (%{:.0}) · hit@5: {} (%{:.0})** — hedef H2: ilk 5'te ≥ %85", h1, 100.0 * h1 as f64 / qn, h5, 100.0 * h5 as f64 / qn);
        let avg_e = r.queries.iter().map(|q| q.embed_ms).sum::<u128>() / r.queries.len() as u128;
        let avg_p = r.queries.iter().map(|q| q.parse_ms).sum::<u128>() / r.queries.len() as u128;
        let _ = writeln!(s, "- Sorgu embed ort {} ms · LLM ayrıştırma ort {} ms (hedef < 800 ms)\n", avg_e, avg_p);
        let _ = writeln!(s, "| Sorgu | Beklenen | Sıra | İlk 3 sonuç | LLM filtreleri |\n|---|---|---|---|---|");
        for q in &r.queries {
            let rank = q.hit_rank.map(|x| x.to_string()).unwrap_or_else(|| "✗".into());
            let top = q.top.iter().take(3).map(|(p, sc)| format!("{} ({:.2})", esc(truncate_chars(p, 40)), sc)).collect::<Vec<_>>().join("<br>");
            let parsed = match (&q.parsed, &q.parse_error) {
                (Some(p), _) => esc(&serde_json::to_string(p).unwrap_or_default()),
                (None, Some(e)) => format!("HATA: {}", esc(truncate_chars(e, 60))),
                _ => String::new(),
            };
            let _ = writeln!(s, "| {} | {} | {} | {} | `{}` |", esc(&q.query), esc(&q.expect.join(", ")), rank, top, parsed);
        }
    }

    // Kümeler
    let _ = writeln!(s, "\n## Kümeler (k-means, {} küme)\n", r.clusters.len());
    let _ = writeln!(s, "| # | n | LLM küme adı | Önerilen klasör | Gerekçe | Temsilci dosyalar | ms |\n|---|---|---|---|---|---|---|");
    for c in &r.clusters {
        let (name, folder, reason) = match &c.name {
            Some(nm) => (esc(&nm.name), esc(&nm.suggested_folder), esc(&nm.reason)),
            None => (format!("— ({})", esc(c.error.as_deref().unwrap_or(""))), String::new(), String::new()),
        };
        let reps = c.reps.iter().take(5).map(|x| esc(truncate_chars(x, 45))).collect::<Vec<_>>().join("<br>");
        let _ = writeln!(s, "| {} | {} | **{}** | {} | {} | {} | {} |", c.id, c.size, name, folder, reason, reps, c.latency_ms);
    }
    let _ = writeln!(s, "\n<details><summary>Küme üyeleri</summary>\n");
    for c in &r.clusters {
        let _ = writeln!(s, "**Küme {} ({} dosya)**\n", c.id, c.size);
        for m in &c.members {
            let _ = writeln!(s, "- `{}`", esc(m));
        }
        let _ = writeln!(s);
    }
    let _ = writeln!(s, "</details>");
    s
}
