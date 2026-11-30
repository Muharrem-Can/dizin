//! İndeksleme pipeline'ı (spec v0.2 §8): tarama → upsert → çıkarma kuyruğu.

use crate::cancel::{Cancel, Cancelled};
use anyhow::{Context, Result};
use dizin_index::{ContentInput, FileInput, Index, Upsert};
use dizin_scan::{FileMeta, ScanOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Default, Clone)]
pub struct IndexReport {
    pub root_id: i64,
    pub scanned: u64,
    pub inserted: usize,
    pub changed: usize,
    pub unchanged: usize,
    pub deleted: usize,
    pub scan_ms: u128,
}

/// Özel anahtar / erişim jetonu kalıpları: bu metinler indekslenmez (spec §14).
pub fn looks_like_secret(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let head: String = text.chars().take(20_000).collect();
    if head.contains("PRIVATE KEY-----") || head.contains("\"private_key\"") || head.contains("\"private_key_id\"") {
        return true;
    }
    // AWS erişim anahtarı, Slack/GitHub jetonları, OpenAI anahtarı
    for pat in ["AKIA", "xoxb-", "xoxp-", "ghp_", "github_pat_", "sk-proj-", "-----BEGIN OPENSSH"] {
        if let Some(i) = head.find(pat) {
            if pat.starts_with("-----") {
                return true;
            }
            // Jeton: kalıptan itibaren kesintisiz alfanümerik dizi (≥ 20 karakter)
            let run = head[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').count();
            if run >= 20 {
                return true;
            }
        }
    }
    false
}

/// blake3(ilk 1 MB) + boyut (spec §7): hızlı içerik parmak izi; yinelenen adaylarında tam hash ayrıca.
pub fn quick_hash(path: &Path, size: u64) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; (1 << 20).min(size as usize).max(1)];
    let n = f.read(&mut buf).ok()?;
    let mut h = blake3::Hasher::new();
    h.update(&buf[..n]);
    h.update(&size.to_le_bytes());
    Some(h.finalize().as_bytes().to_vec())
}

fn detect_lang(text: &str) -> Option<String> {
    if text.chars().count() < 40 {
        return None;
    }
    whatlang::detect(text).filter(|i| i.is_reliable()).map(|i| i.lang().code().to_string())
}

/// Bir kökü tarar ve metadata katmanını günceller (tek transaction). Çıkarma yapmaz.
pub fn scan_into_index(idx: &Index, root: &Path, opts: &ScanOptions, cancel: &Cancel) -> Result<IndexReport> {
    scan_into_index_with(idx, root, opts, cancel, |_, _| {})
}

/// Silinen parça boyutu: her parça kendi transaction'ında; arada iptal kontrolü ve ilerleme.
const DELETE_BATCH: usize = 500;

/// [`scan_into_index`] + silme ilerlemesi: `on_delete_progress(işaretlenen, toplam)`. Görülmeyen dosyaların
/// silinmiş işaretlenmesi parçalı ve iptal edilebilir (büyük hariç tutma değişikliğinde on binlerce dosya olabilir;
/// 3 Eyl 2026'da tek transaction + iptalsiz sürüm kök kaldırmayı saatlerce bekletti).
pub fn scan_into_index_with(idx: &Index, root: &Path, opts: &ScanOptions, cancel: &Cancel, mut on_delete_progress: impl FnMut(usize, usize)) -> Result<IndexReport> {
    let root_row = idx.add_root(root)?;
    let scan_start = dizin_index::now_ms();
    let t = Instant::now();
    let mut rep = IndexReport { root_id: root_row.id, ..Default::default() };
    idx.begin()?;
    // Tarayıcı ayrı iş parçacığında (callback Send ister), upsert tek yazıcı bağlantıyla bu iş parçacığında.
    let (tx, rx) = std::sync::mpsc::sync_channel::<FileMeta>(4096);
    let (root2, mut opts2) = (root.to_path_buf(), opts.clone());
    opts2.cancel = Some(cancel.flag()); // yürüyüş de dursun, yalnızca alıcı değil
    let scanner = std::thread::spawn(move || dizin_scan::scan(&root2, &opts2, move |m| { let _ = tx.send(m); }));
    let mut cancelled = false;
    for m in rx {
        if cancel.is_cancelled() {
            cancelled = true;
            break; // rx düşer → tarayıcının send'i başarısız olur → WalkState::Quit
        }
        let kind = dizin_extract::kind_of(m.ext.as_deref());
        let input = FileInput {
            rel_path: &m.rel_path,
            name: &m.name,
            ext: m.ext.as_deref(),
            size: m.size,
            mtime_ms: m.mtime_ms,
            ctime_ms: m.ctime_ms,
            inode: m.inode,
            kind: kind_str(kind),
        };
        match idx.upsert_file(root_row.id, &input, scan_start) {
            Ok(Upsert::Inserted(_)) => rep.inserted += 1,
            Ok(Upsert::Changed(_)) => rep.changed += 1,
            Ok(Upsert::Unchanged(_)) => rep.unchanged += 1,
            Err(e) => tracing::warn!("upsert {}: {e:#}", m.rel_path),
        }
    }
    let joined = scanner.join().map_err(|_| anyhow::anyhow!("tarayıcı iş parçacığı panik yaptı"))?;
    if cancelled {
        // Görülenler kalsın; görülmeyenleri 'silindi' işaretlemek yanlış olur (tarama yarım)
        idx.commit()?;
        return Err(Cancelled.into());
    }
    let stats = joined?;
    idx.commit()?;
    // Görülmeyenler: parça parça, her parça kendi transaction'ında; iptalde o ana kadarki işaretler geçerli kalır
    let unseen = idx.unseen_ids(root_row.id, scan_start)?;
    for chunk in unseen.chunks(DELETE_BATCH) {
        cancel.check()?;
        idx.begin()?;
        idx.mark_deleted_batch(chunk)?;
        idx.commit()?;
        rep.deleted += chunk.len();
        on_delete_progress(rep.deleted, unseen.len());
    }
    if rep.deleted > 0 {
        idx.checkpoint_truncate(); // büyük silmede WAL şişmesin
    }
    rep.scanned = stats.files;
    rep.scan_ms = t.elapsed().as_millis();
    Ok(rep)
}

pub fn kind_str(k: dizin_extract::Kind) -> &'static str {
    use dizin_extract::Kind::*;
    match k {
        Document => "document",
        Image => "image",
        Video => "video",
        Audio => "audio",
        Code => "code",
        Archive => "archive",
        Installer => "installer",
        Other => "other",
    }
}

/// Tek dosya için upsert (watcher). Dosya yoksa silinmiş işaretler.
pub fn upsert_path(idx: &Index, root_id: i64, root: &Path, abs: &Path) -> Result<Option<Upsert>> {
    let rel = abs.strip_prefix(root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    if rel.is_empty() {
        return Ok(None);
    }
    let meta = match std::fs::metadata(abs) {
        Ok(m) if m.is_file() => m,
        _ => {
            idx.mark_deleted_by_path(root_id, &rel)?;
            return Ok(None);
        }
    };
    let name = abs.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let ext = abs.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    let mtime_ms = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0);
    let input = FileInput { rel_path: &rel, name: &name, ext: ext.as_deref(), size: meta.len(), mtime_ms, ctime_ms: None, inode: None, kind: kind_str(dizin_extract::kind_of(ext.as_deref())) };
    Ok(Some(idx.upsert_file(root_id, &input, dizin_index::now_ms())?))
}

pub struct ExtractOutcome {
    pub job: dizin_index::Job,
    pub result: std::result::Result<ContentInput, String>,
}

/// Çıkarma işi (bloklayan): metin + hash + dil. Panik yakalama ve zaman aşımı `dizin_extract::extract` içinde.
pub fn run_extract_job(job: dizin_index::Job, abs: PathBuf, size: u64, kind: &str) -> ExtractOutcome {
    // Kod/JSON alıntısı kısa tutulur (Faz 1 bulgusu: DB ~7 KB/dosya kod ağırlıklı klasörlerde; arama için ilk 1.500 karakter yeterli)
    let max_chars = if kind == "code" || abs.extension().map(|e| matches!(e.to_string_lossy().to_ascii_lowercase().as_str(), "json" | "xml" | "html" | "sql" | "csv")).unwrap_or(false) { 1500 } else { dizin_index::EXCERPT_MAX_CHARS };
    let e = dizin_extract::extract(&abs, max_chars);
    if let Some(err) = e.error {
        // İçeriksiz türlerde (görsel/arşiv) hata değil, boş içerik; belge türünde gerçek hata.
        if kind == "document" || kind == "code" {
            return ExtractOutcome { job, result: Err(err) };
        }
    }
    let mut meta = e.meta;
    let page_count = meta.get("page_count").and_then(|v| v.as_i64());
    // Gizli anahtar/parola içeren metinler indekse GİRMEZ (spec §14): alıntı ve başlık saklanmaz, yalnızca işaret.
    let (text, title) = if looks_like_secret(&e.text) {
        if let Some(m) = meta.as_object_mut() {
            m.insert("secret".into(), serde_json::Value::Bool(true));
        }
        (None, None)
    } else {
        ((!e.text.trim().is_empty()).then_some(e.text), e.title)
    };
    let exif_json = if meta.as_object().map(|m| !m.is_empty()).unwrap_or(false) { Some(meta.to_string()) } else { None };
    let content = ContentInput {
        lang: text.as_deref().and_then(detect_lang),
        title,
        text_excerpt: text,
        page_count,
        exif_json,
        phash: None,
        content_hash: quick_hash(&abs, size),
    };
    ExtractOutcome { job, result: Ok(content) }
}

/// Kuyruktaki çıkarma işlerini `concurrency` paralellikle bitirir; ilerlemeyi `progress` ile bildirir.
pub async fn drain_extract_queue(idx: &Index, concurrency: usize, cancel: &Cancel, mut progress: impl FnMut(usize, usize, i64)) -> Result<(usize, usize, u128)> {
    let t = Instant::now();
    let (mut done, mut errors) = (0usize, 0usize);
    let concurrency = concurrency.max(1);
    let total_start = idx.pending_jobs("extract")?;
    loop {
        cancel.check()?;
        let jobs = idx.claim_jobs("extract", concurrency * 4)?;
        if jobs.is_empty() {
            break;
        }
        let mut handles = Vec::with_capacity(jobs.len());
        let sem = Arc::new(tokio::sync::Semaphore::new(concurrency));
        let mut cancelled = false;
        let mut jobs = jobs.into_iter();
        while let Some(job) = jobs.next() {
            if cancel.is_cancelled() {
                // Bu ve kalan kiralar geri bırakılır; başlamış görevler bitirilir
                idx.release_job(job.id)?;
                for j in jobs.by_ref() {
                    idx.release_job(j.id)?;
                }
                cancelled = true;
                break;
            }
            let file = match idx.get_file(job.file_id)? {
                Some(f) => f,
                None => {
                    idx.complete_job(job.id)?;
                    continue;
                }
            };
            let abs = file.abs_path();
            let kind = file.kind.clone();
            let size = file.size;
            let permit = sem.clone().acquire_owned().await.context("semaphore")?;
            handles.push(tokio::task::spawn_blocking(move || {
                let _p = permit;
                run_extract_job(job, abs, size, &kind)
            }));
        }
        for h in handles {
            let out = h.await.context("extract görevi")?;
            match out.result {
                Ok(content) => {
                    idx.set_content(out.job.file_id, &content)?;
                    idx.complete_job(out.job.id)?;
                    done += 1;
                }
                Err(e) => {
                    idx.fail_job(&out.job, &e)?;
                    errors += 1;
                }
            }
            progress(done, errors, total_start);
        }
        if cancelled {
            return Err(Cancelled.into());
        }
    }
    Ok((done, errors, t.elapsed().as_millis()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_detection() {
        assert!(looks_like_secret("{\"type\": \"service_account\", \"private_key\": \"-----BEGIN PRIVATE KEY-----\\nMII...\"}"));
        assert!(looks_like_secret("aws_access_key_id = AKIAIOSFODNN7EXAMPLE12345"));
        assert!(looks_like_secret("token: ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
        assert!(!looks_like_secret("Kira sözleşmesi taraflar arasında imzalanmıştır."));
        assert!(!looks_like_secret("AKIA kısaltması hakkında bir not")); // kısa, jeton değil
    }
}
