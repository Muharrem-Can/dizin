//! AI aşamaları (spec v0.2 §8 [3]-[4]): kural etiketleri, embedding kuyruğu, LLM etiket kuyruğu, sorgu embedding'i.
//! LLM yalnızca JSON üretir; hiçbir çıktı eylem üretmez (§4 ilke 2).

use crate::cancel::{Cancel, Cancelled};
use anyhow::{Context, Result};
use dizin_ai::{AiClient, DocChunks, FileCtx, label_file, split_chunks};
use dizin_core::{Profile, classify_by_rules};
use dizin_index::{DocForEmbedding, Index};
use dizin_models::{ModelManager, Sidecar};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const RULE_THRESHOLD: f32 = 0.8;
pub const EMBED_BATCH_DOCS: usize = 8;

/// Çalışan sidecar + istemci. `start` kendi sidecar'ını açar; `attach` çalışan bir sidecar'a (uygulamanın) bağlanır ve onu durdurmaz.
pub struct AiSession {
    /// Sahip olunan süreç; `attach` ile bağlanıldıysa None.
    pub sidecar: Option<Sidecar>,
    pub client: AiClient,
    pub profile: Profile,
    pub ready_ms: u128,
    pub base_url: String,
    pub api_key: String,
}

/// Çalışan sidecar'ın paylaşım kaydı: uygulama `<app_data>/sidecar.json` yazar, CLI bulursa yeni süreç açmaz.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SidecarInfo {
    pub url: String,
    pub api_key: String,
    pub profile: Profile,
    pub pid: u32,
}

pub fn sidecar_info_path() -> PathBuf {
    dizin_core::paths::app_data_dir().join("sidecar.json")
}

pub fn write_sidecar_info(info: &SidecarInfo) -> Result<()> {
    let p = sidecar_info_path();
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&p, serde_json::to_string(info)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn remove_sidecar_info() {
    let _ = std::fs::remove_file(sidecar_info_path());
}

/// Bağlanılabilir çalışan sidecar var mı: env `DIZIN_SIDECAR_URL` (+ `DIZIN_SIDECAR_KEY`) veya `sidecar.json` (süreç canlı ve /health 200).
pub async fn discover_sidecar() -> Option<SidecarInfo> {
    let info = if let Ok(url) = std::env::var("DIZIN_SIDECAR_URL") {
        SidecarInfo { url, api_key: std::env::var("DIZIN_SIDECAR_KEY").unwrap_or_default(), profile: Profile::Lite, pid: 0 }
    } else {
        let s = std::fs::read_to_string(sidecar_info_path()).ok()?;
        serde_json::from_str(&s).ok()?
    };
    let client = reqwest::Client::builder().timeout(Duration::from_millis(800)).build().ok()?;
    let ok = client.get(format!("{}/health", info.url.trim_end_matches('/'))).send().await.map(|r| r.status().is_success()).unwrap_or(false);
    if !ok {
        return None;
    }
    Some(info)
}

impl AiSession {
    pub async fn start(mm: &ModelManager, profile: Profile, log_path: Option<PathBuf>) -> Result<Self> {
        if profile == Profile::Klasik {
            anyhow::bail!("Klasik profilde AI yok");
        }
        if !mm.all_present(profile) {
            anyhow::bail!("modeller eksik: `dizin models download --profile {}`", profile_name(profile));
        }
        let cfg = mm.sidecar_config(profile, log_path)?;
        let mut sidecar = Sidecar::spawn(&cfg).await?;
        let ready = sidecar.wait_ready(Duration::from_secs(30)).await?;
        let (base_url, api_key) = (sidecar.base_url(), sidecar.api_key.clone());
        let client = Self::client_for(&base_url, &api_key, profile)?;
        Ok(Self { sidecar: Some(sidecar), client, profile, ready_ms: ready.as_millis(), base_url, api_key })
    }

    /// Çalışan sidecar'a bağlanır (uygulamanınki). Profil, sunucudaki modellerle uyumlu olmalı.
    pub fn attach(info: &SidecarInfo, profile: Profile) -> Result<Self> {
        let client = Self::client_for(&info.url, &info.api_key, profile)?;
        Ok(Self { sidecar: None, client, profile, ready_ms: 0, base_url: info.url.clone(), api_key: info.api_key.clone() })
    }

    /// Önce çalışan sidecar'a bağlanmayı dener, yoksa kendi sidecar'ını açar.
    pub async fn start_or_attach(mm: &ModelManager, profile: Profile, log_path: Option<PathBuf>) -> Result<Self> {
        if let Some(info) = discover_sidecar().await
            && (info.profile == profile || info.pid == 0) {
                return Self::attach(&info, profile);
            }
        Self::start(mm, profile, log_path).await
    }

    fn client_for(base_url: &str, api_key: &str, profile: Profile) -> Result<AiClient> {
        let embed = profile.embed_model().unwrap_or("embeddinggemma-300m");
        let chat = profile.chat_model().unwrap_or("qwen3.5-2b");
        AiClient::new(base_url.trim_end_matches('/'), api_key, embed, chat, profile.embed_dim())
    }

    pub fn is_attached(&self) -> bool {
        self.sidecar.is_none()
    }

    pub fn info(&self) -> SidecarInfo {
        SidecarInfo { url: self.base_url.clone(), api_key: self.api_key.clone(), profile: self.profile, pid: self.sidecar.as_ref().and_then(|s| s.pid()).unwrap_or(0) }
    }

    pub async fn close(self) {
        if let Some(s) = self.sidecar {
            s.stop().await;
        }
    }
}

pub fn profile_name(p: Profile) -> &'static str {
    match p {
        Profile::Klasik => "klasik",
        Profile::Ultralite => "ultralite",
        Profile::Lite => "lite",
        Profile::Plus => "plus",
    }
}

pub fn parse_profile(s: &str) -> Option<Profile> {
    match s.to_ascii_lowercase().as_str() {
        "klasik" | "classic" => Some(Profile::Klasik),
        "ultralite" => Some(Profile::Ultralite),
        "lite" => Some(Profile::Lite),
        "plus" => Some(Profile::Plus),
        _ => None,
    }
}

fn has_camera_exif(exif_json: Option<&str>) -> bool {
    exif_json
        .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
        .and_then(|v| v.get("has_camera_exif").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

/// Kural motoru: güven ≥ eşik → etiket yazılır, LLM'e gitmez. Aksi halde (kural varsa düşük güvenle yazılır ve) LLM işi kuyruğa girer.
/// Dönüş: LLM'e gidecek mi.
pub fn apply_rule_label(idx: &Index, d: &DocForEmbedding) -> Result<bool> {
    let rule = classify_by_rules(&d.name, d.ext.as_deref(), has_camera_exif(d.exif_json.as_deref()));
    match rule {
        Some(m) if m.confidence >= RULE_THRESHOLD => {
            idx.set_label(d.file_id, m.category.as_str(), m.confidence, "rule", Some(&format!("{{\"rule\":\"{}\"}}", m.rule)))?;
            Ok(false)
        }
        Some(m) => {
            idx.set_label(d.file_id, m.category.as_str(), m.confidence, "rule", Some(&format!("{{\"rule\":\"{}\"}}", m.rule)))?;
            idx.enqueue("label", d.file_id, 7)?;
            Ok(true)
        }
        None => {
            // İçeriksiz dosyaya (görsel/arşiv kuralı yakalamadıysa) LLM adından tahmin yapmasın (§6.4a)
            if d.excerpt.as_deref().map(|t| t.trim().is_empty()).unwrap_or(true) {
                idx.set_label(d.file_id, "diğer", 0.3, "rule", Some("{\"rule\":\"no-content\"}"))?;
                return Ok(false);
            }
            idx.enqueue("label", d.file_id, 7)?;
            Ok(true)
        }
    }
}

/// Mevcut indekste (Faz 1 ile çıkarılmış) AI işi olmayan dosyalar için embed/label işlerini kuyruğa alır.
/// Dönüş: (embed işi, kural etiketi, LLM'e giden).
/// Toplu veri klasörü eşiği: aynı klasörde aynı uzantıdan en az bu kadar dosya ve klasörün en az %90'ı.
pub const BULK_DIR_MIN_FILES: usize = 200;
pub const BULK_DIR_MIN_SHARE: f64 = 0.9;

pub fn backfill_ai_jobs(idx: &Index, dim: usize) -> Result<(usize, usize, usize)> {
    if let Some(have) = idx.embed_dim()?
        && have != dim
    {
        tracing::warn!("embedding boyutu {have} → {dim} (profil değişti): vektör tablosu sıfırlanıyor, embedding'ler yeniden üretilecek");
        idx.reset_vec_table(dim)?;
    }
    idx.ensure_vec_table(dim)?;
    // Veri seti klasörleri (JSON dökümleri vb.) AI aşamalarına girmez; bekleyen işleri de düşer
    let bulk = idx.refresh_bulk_files(BULK_DIR_MIN_FILES, BULK_DIR_MIN_SHARE)?;
    let dropped = idx.drop_ai_jobs_for_bulk()?;
    if bulk > 0 {
        tracing::info!("toplu veri klasörü: {bulk} dosya AI dışı, {dropped} bekleyen iş düşürüldü");
    }
    let conn = idx.conn();
    let ids: Vec<i64> = {
        let mut st = conn.prepare("SELECT id FROM files WHERE status = 'extracted' AND id NOT IN (SELECT id FROM bulk_files) AND id NOT IN (SELECT file_id FROM file_vec) AND id NOT IN (SELECT file_id FROM jobs WHERE kind = 'embed')")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    idx.begin()?;
    for id in &ids {
        idx.enqueue("embed", *id, 5)?;
    }
    idx.commit()?;
    let unlabeled: Vec<i64> = {
        let mut st = conn.prepare("SELECT id FROM files WHERE status = 'extracted' AND id NOT IN (SELECT id FROM bulk_files) AND id NOT IN (SELECT file_id FROM labels) AND id NOT IN (SELECT file_id FROM jobs WHERE kind = 'label')")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    let (mut ruled, mut to_llm) = (0usize, 0usize);
    idx.begin()?;
    for chunk in unlabeled.chunks(500) {
        for d in idx.docs_for_embedding(chunk)? {
            if apply_rule_label(idx, &d)? { to_llm += 1 } else { ruled += 1 }
        }
    }
    idx.commit()?;
    Ok((ids.len(), ruled, to_llm))
}

/// Embedding kuyruğu: 8 belge/istek (≤ 16 girdi; ubatch 512), iki parçalı ortalama.
/// `max`: en az bu kadar iş bitince döner (parti sınırında; parça parça çalıştırma / görev döngüsü için).
pub async fn drain_embed_queue(idx: &Index, client: &AiClient, max: Option<usize>, cancel: &Cancel, mut progress: impl FnMut(usize, usize, i64)) -> Result<(usize, usize, u128)> {
    let t = Instant::now();
    let (mut done, mut errors) = (0usize, 0usize);
    let total = idx.pending_jobs("embed")?;
    loop {
        cancel.check()?;
        let jobs = idx.claim_jobs("embed", EMBED_BATCH_DOCS * 4)?;
        if jobs.is_empty() {
            break;
        }
        let mut chunks = jobs.chunks(EMBED_BATCH_DOCS);
        while let Some(batch) = chunks.next() {
            if cancel.is_cancelled() {
                for j in batch.iter().chain(chunks.by_ref().flatten()) {
                    idx.release_job(j.id)?;
                }
                return Err(Cancelled.into());
            }
            let ids: Vec<i64> = batch.iter().map(|j| j.file_id).collect();
            let docs = idx.docs_for_embedding(&ids)?;
            if docs.is_empty() {
                for j in batch {
                    idx.complete_job(j.id)?;
                }
                continue;
            }
            let chunks: Vec<DocChunks<'_>> = docs
                .iter()
                .map(|d| {
                    let (head, middle) = d.excerpt.as_deref().map(|t| split_chunks(t, dizin_ai::client::EXCERPT_CHARS)).unwrap_or(("", None));
                    DocChunks { name: &d.name, folder: &d.folder_tail, title: d.title.as_deref(), head, middle }
                })
                .collect();
            match client.embed_docs_chunked(&chunks).await {
                Ok(vecs) => {
                    idx.begin()?;
                    for (d, v) in docs.iter().zip(vecs) {
                        idx.set_embedding(d.file_id, &v)?;
                    }
                    for j in batch {
                        idx.complete_job(j.id)?;
                    }
                    idx.commit()?;
                    done += docs.len();
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    for j in batch {
                        idx.fail_job(j, &msg)?;
                    }
                    errors += batch.len();
                    tracing::warn!("embedding batch hatası: {msg}");
                }
            }
            progress(done, errors, total);
        }
        if max.is_some_and(|m| done + errors >= m) {
            break;
        }
    }
    Ok((done, errors, t.elapsed().as_millis()))
}

/// LLM etiket kuyruğu: `concurrency` paralel (preset parallel = 2), isteğe bağlı üst sınır.
pub async fn drain_label_queue(idx: &Index, client: &AiClient, concurrency: usize, max: Option<usize>, cancel: &Cancel, mut progress: impl FnMut(usize, usize, i64)) -> Result<(usize, usize, u128)> {
    use futures::StreamExt;
    let t = Instant::now();
    let (mut done, mut errors) = (0usize, 0usize);
    let total = idx.pending_jobs("label")?;
    let concurrency = concurrency.max(1);
    'outer: loop {
        cancel.check()?;
        let jobs = idx.claim_jobs("label", concurrency * 4)?;
        if jobs.is_empty() {
            break;
        }
        let ids: Vec<i64> = jobs.iter().map(|j| j.file_id).collect();
        let docs = idx.docs_for_embedding(&ids)?;
        let futs = jobs.iter().filter_map(|j| {
            let d = docs.iter().find(|d| d.file_id == j.file_id)?;
            let client = client.clone();
            let (name, folder, excerpt) = (d.name.clone(), d.folder_tail.clone(), d.excerpt.clone().unwrap_or_default());
            let job = j.clone();
            Some(async move {
                let r = label_file(&client, &FileCtx { name: &name, folder: &folder, excerpt: &excerpt }).await;
                (job, r)
            })
        });
        let results: Vec<_> = futures::stream::iter(futs).buffer_unordered(concurrency).collect().await;
        for (job, r) in results {
            match r {
                Ok((label, _stats)) => {
                    let ent = format!("{{\"title\":{}}}", serde_json::to_string(&label.title).unwrap_or_default());
                    idx.set_label(job.file_id, label.category.as_str(), label.confidence, "llm", Some(&ent))?;
                    // LLM başlığı, çıkarılmış başlık yoksa içerik başlığı olur
                    let no_title = matches!(idx.get_content(job.file_id), Ok(Some((None, _))));
                    if no_title && !label.title.is_empty() {
                        idx.conn().execute("UPDATE content SET title = ?1, title_fold = ?2 WHERE file_id = ?3", rusqlite::params![label.title, dizin_core::text::fold_stem(&label.title), job.file_id])?;
                    }
                    idx.complete_job(job.id)?;
                    done += 1;
                }
                Err(e) => {
                    idx.fail_job(&job, &format!("{e:#}"))?;
                    errors += 1;
                }
            }
            progress(done, errors, total);
        }
        // `max` parti sınırında: parti içinde kesmek kiralanmış işleri (ve hesaplanmış LLM sonuçlarını) çöpe atıyordu
        if max.is_some_and(|m| done + errors >= m) {
            break 'outer;
        }
    }
    Ok((done, errors, t.elapsed().as_millis()))
}

pub async fn embed_query(client: &AiClient, text: &str) -> Result<Vec<f32>> {
    client.embed_query(text).await.context("sorgu embedding")
}

/// Dosyalar için kuyruktaki işlerin sayısını satır olarak döndürür (ilerleme çıktısı).
pub fn queue_line(idx: &Index) -> String {
    let e = idx.pending_jobs("embed").unwrap_or(0);
    let l = idx.pending_jobs("label").unwrap_or(0);
    format!("kuyruk: embed {e} · label {l}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dizin_index::{ContentInput, FileInput};
    use std::path::Path;

    fn add(idx: &Index, root: i64, name: &str, ext: &str, text: Option<&str>, exif: Option<&str>) -> i64 {
        let f = FileInput { rel_path: name, name, ext: Some(ext), size: 10, mtime_ms: 1, ctime_ms: None, inode: None, kind: "document" };
        let id = idx.upsert_file(root, &f, 1).unwrap().id();
        idx.set_content(id, &ContentInput { text_excerpt: text.map(String::from), exif_json: exif.map(String::from), ..Default::default() }).unwrap();
        id
    }

    #[test]
    fn rule_labels_and_llm_queue() {
        let idx = Index::open_in_memory().unwrap();
        let root = idx.add_root(Path::new("/tmp/x")).unwrap().id;
        let dmg = add(&idx, root, "Setup.dmg", "dmg", None, None);
        let png = add(&idx, root, "ChatGPT Image 1.png", "png", None, Some("{\"has_camera_exif\":false}"));
        let jpg = add(&idx, root, "IMG_1.jpg", "jpg", None, Some("{\"has_camera_exif\":true}"));
        let pdf = add(&idx, root, "document (3).pdf", "pdf", Some("Bir metin"), None);
        let empty = add(&idx, root, "bos.pdf", "pdf", None, None);
        let (embed_jobs, ruled, to_llm) = backfill_ai_jobs(&idx, 4).unwrap();
        assert_eq!(embed_jobs, 5);
        assert_eq!((ruled, to_llm), (4, 1));
        assert_eq!(idx.effective_label(dmg).unwrap().unwrap().category, "kurulum_dosyası");
        assert_eq!(idx.effective_label(png).unwrap().unwrap().category, "görsel");
        assert_eq!(idx.effective_label(jpg).unwrap().unwrap().category, "fotoğraf");
        assert_eq!(idx.effective_label(empty).unwrap().unwrap().category, "diğer");
        assert!(idx.effective_label(pdf).unwrap().is_none());
        assert_eq!(idx.pending_jobs("label").unwrap(), 1);
        assert_eq!(idx.pending_jobs("embed").unwrap(), 5);
        // İkinci çağrı iş eklemez
        assert_eq!(backfill_ai_jobs(&idx, 4).unwrap(), (0, 0, 0));
    }
}
