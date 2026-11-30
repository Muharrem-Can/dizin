//! Akışlı, kaldığı yerden devam eden ve doğrulamalı dosya indirme (spec §6.3: tek yazıcı, `.part` → rename).
//!
//! Akış: `<dest>.lock` ile tek yazıcı garantisi → `<dest>.part`'a yaz (varsa `Range` ile devam; sunucu 206
//! vermezse baştan) → SHA-256 / boyut doğrula → atomik `rename`. Ağ hatalarında 3 deneme, aralarda 2 sn.
//! Doğrulama hatası kalıcıdır: `.part` silinir, yeniden denenmez (bir sonraki çağrı sıfırdan başlar).
//!
//! Faz 0 dersi: aynı dosyaya paralel iki yazıcı GGUF'u bozdu; bu yüzden kilit dosyası PID taşır ve
//! yalnızca süreci ölmüş (bayat) kilitler temizlenir.

use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, RANGE};
use reqwest::{Client, Response, StatusCode};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// İndirme ilerlemesi. `total`, ne beklenen boyut verilmiş ne de sunucu bildirmişse `None`.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

const ATTEMPTS: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_secs(2);
/// `on_progress` en fazla bu sıklıkta çağrılır (~10 Hz); başlangıç ve bitişte her zaman çağrılır.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// `<dest>.part` — kısmi indirme dosyası.
pub fn part_path(dest: &Path) -> PathBuf {
    with_suffix(dest, ".part")
}

/// `<dest>.lock` — tek yazıcı kilidi; içeriği yazan sürecin PID'i.
pub fn lock_path(dest: &Path) -> PathBuf {
    with_suffix(dest, ".lock")
}

pub(crate) fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// `url`'yi `dest`'e indirir. Ayrıntılar modül belgesinde.
///
/// - `expected_sha256` / `expected_size` verilmişse bitişte doğrulanır; uyuşmazsa `.part` silinir, hata döner.
/// - `expected_size` biliniyorsa ve `.part` zaten o boyuttaysa ağa çıkılmaz, yalnızca doğrulanır.
/// - Başarıda `.part` → `dest` atomik `rename`; kilit dosyası çıkışta (hata dahil) silinir.
pub async fn download_file(
    url: &str,
    dest: &Path,
    expected_sha256: Option<&str>,
    expected_size: Option<u64>,
    mut on_progress: impl FnMut(Progress),
) -> Result<()> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("dizin oluşturulamadı: {}", parent.display()))?;
    }
    let part = part_path(dest);
    let _lock = LockFile::acquire(&lock_path(dest))?;

    let client = Client::builder()
        .user_agent(concat!("dizin/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()
        .context("HTTP istemcisi oluşturulamadı")?;

    let mut attempt = 1;
    loop {
        match fetch_to_part(&client, url, &part, expected_size, &mut on_progress).await {
            Ok(()) => break,
            Err(e) if attempt < ATTEMPTS => {
                tracing::warn!(url, attempt, error = format!("{e:#}"), "indirme denemesi başarısız, yeniden denenecek");
                attempt += 1;
                tokio::time::sleep(RETRY_DELAY).await;
            }
            Err(e) => return Err(e.context(format!("indirme {ATTEMPTS} denemede tamamlanamadı: {url}"))),
        }
    }

    verify_part(&part, expected_sha256, expected_size).await?;
    tokio::fs::rename(&part, dest)
        .await
        .with_context(|| format!("yeniden adlandırılamadı: {} → {}", part.display(), dest.display()))?;
    tracing::info!(url, dest = %dest.display(), "indirme tamamlandı");
    Ok(())
}

/// Tek deneme: `.part`'ın kaldığı yerden (varsa) devam eder, akışı dosyaya yazar. Doğrulama yapmaz.
async fn fetch_to_part(
    client: &Client,
    url: &str,
    part: &Path,
    expected_size: Option<u64>,
    on_progress: &mut impl FnMut(Progress),
) -> Result<()> {
    let mut existing = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
    if let Some(exp) = expected_size {
        if existing == exp {
            // Dosya tam; yalnızca doğrulama kaldı.
            on_progress(Progress { downloaded: existing, total: Some(exp) });
            return Ok(());
        }
        if existing > exp {
            tracing::warn!(part = %part.display(), existing, expected = exp, ".part beklenenden büyük, baştan indiriliyor");
            existing = 0;
        }
    }

    // En fazla iki tur: Range ile devam denemesi, gerekirse baştan.
    let mut resume = existing > 0;
    loop {
        let mut req = client.get(url);
        if resume {
            req = req.header(RANGE, format!("bytes={existing}-"));
        }
        let resp = req.send().await.with_context(|| format!("istek başarısız: {url}"))?;
        let status = resp.status();

        let (offset, total) = match status {
            StatusCode::PARTIAL_CONTENT if resume => {
                let cr = header_str(&resp, CONTENT_RANGE).and_then(parse_content_range);
                match cr {
                    Some(ContentRange { start: Some(start), total }) if start == existing => (existing, total),
                    other => {
                        tracing::warn!(?other, existing, "Content-Range beklenen ofsette değil, baştan indiriliyor");
                        resume = false;
                        existing = 0;
                        continue;
                    }
                }
            }
            StatusCode::RANGE_NOT_SATISFIABLE if resume => {
                // `.part` sunucudaki dosyayla aynı boyuttaysa zaten tam; değilse baştan.
                let total = header_str(&resp, CONTENT_RANGE).and_then(parse_content_range).and_then(|c| c.total);
                if total == Some(existing) {
                    on_progress(Progress { downloaded: existing, total });
                    return Ok(());
                }
                tracing::warn!(existing, ?total, "Range karşılanamadı, baştan indiriliyor");
                resume = false;
                existing = 0;
                continue;
            }
            StatusCode::OK => {
                if resume {
                    tracing::info!(url, "sunucu Range'i yok saydı, baştan indiriliyor");
                }
                let total = header_str(&resp, CONTENT_LENGTH).and_then(|s| s.trim().parse::<u64>().ok());
                (0, total)
            }
            s if s.is_success() => bail!("beklenmeyen HTTP durumu {s}: {url}"),
            s => bail!("HTTP {s}: {url}"),
        };

        if let (Some(exp), Some(t)) = (expected_size, total)
            && exp != t
        {
            bail!("sunucu boyutu manifest ile uyuşmuyor: beklenen {exp}, sunucu {t} ({url})");
        }
        return write_body(resp, part, offset, expected_size.or(total), on_progress).await;
    }
}

/// Yanıt gövdesini `.part`'a yazar; `offset > 0` ise sona ekler, değilse dosyayı sıfırlar.
async fn write_body(
    resp: Response,
    part: &Path,
    offset: u64,
    total: Option<u64>,
    on_progress: &mut impl FnMut(Progress),
) -> Result<()> {
    let file = if offset > 0 {
        tokio::fs::OpenOptions::new().append(true).open(part).await
    } else {
        tokio::fs::File::create(part).await
    }
    .with_context(|| format!("yazılamadı: {}", part.display()))?;
    let mut out = tokio::io::BufWriter::with_capacity(1 << 20, file);

    let mut downloaded = offset;
    let mut last_emit = Instant::now();
    on_progress(Progress { downloaded, total });

    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("akış kesildi")?;
        out.write_all(&chunk).await.with_context(|| format!("yazılamadı: {}", part.display()))?;
        downloaded += chunk.len() as u64;
        if last_emit.elapsed() >= PROGRESS_INTERVAL {
            on_progress(Progress { downloaded, total });
            last_emit = Instant::now();
        }
    }
    out.flush().await?;
    out.into_inner().sync_all().await?;
    on_progress(Progress { downloaded, total });
    Ok(())
}

/// Boyut ve SHA-256 doğrulaması; uyuşmazlıkta `.part` silinir.
async fn verify_part(part: &Path, expected_sha256: Option<&str>, expected_size: Option<u64>) -> Result<()> {
    let actual_size = tokio::fs::metadata(part).await.with_context(|| format!("okunamadı: {}", part.display()))?.len();
    if let Some(exp) = expected_size
        && actual_size != exp
    {
        let _ = tokio::fs::remove_file(part).await;
        bail!("boyut uyuşmuyor: beklenen {exp}, gelen {actual_size} ({})", part.display());
    }
    if let Some(exp) = expected_sha256 {
        let p = part.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || crate::verify::sha256_file(&p)).await??;
        if !actual.eq_ignore_ascii_case(exp) {
            let _ = tokio::fs::remove_file(part).await;
            bail!("SHA-256 uyuşmuyor: beklenen {exp}, gelen {actual} ({})", part.display());
        }
    }
    Ok(())
}

fn header_str(resp: &Response, name: reqwest::header::HeaderName) -> Option<&str> {
    resp.headers().get(name).and_then(|v| v.to_str().ok())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ContentRange {
    /// `bytes */N` biçiminde (416) yok.
    start: Option<u64>,
    /// `bytes A-B/*` biçiminde yok.
    total: Option<u64>,
}

/// `Content-Range: bytes <start>-<end>/<total|*>` ya da `bytes */<total>`.
fn parse_content_range(v: &str) -> Option<ContentRange> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let total = total.trim().parse::<u64>().ok();
    let start = if range.trim() == "*" {
        None
    } else {
        Some(range.split_once('-')?.0.trim().parse::<u64>().ok()?)
    };
    Some(ContentRange { start, total })
}

/// `<dest>.lock`: `create_new` ile atomik oluşturulur, içine PID yazılır, `Drop`'ta silinir.
struct LockFile {
    path: PathBuf,
}

impl LockFile {
    fn acquire(path: &Path) -> Result<Self> {
        // İlk tur: oluşturmayı dene; varsa ve bayatsa temizle. İkinci tur: yeniden dene.
        for _ in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut f) => {
                    use std::io::Write;
                    let _ = write!(f, "{}", std::process::id());
                    return Ok(Self { path: path.to_path_buf() });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let pid = std::fs::read_to_string(path).ok().and_then(|s| s.trim().parse::<u32>().ok());
                    match pid {
                        Some(pid) if process_alive(pid) => {
                            bail!("başka bir indirme sürüyor (pid {pid}): {}", path.display())
                        }
                        _ => {
                            tracing::warn!(path = %path.display(), ?pid, "bayat kilit temizleniyor");
                            let _ = std::fs::remove_file(path);
                        }
                    }
                }
                Err(e) => return Err(e).with_context(|| format!("kilit oluşturulamadı: {}", path.display())),
            }
        }
        bail!("kilit alınamadı: {}", path.display())
    }
}

impl Drop for LockFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Süreç canlı mı? Emin olunamayan durumlarda `true` (kilidi korumak daha güvenli).
#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    // `kill -0`: sinyal göndermez, yalnızca varlık/izin kontrolü. EPERM = var ama başka kullanıcının.
    match std::process::Command::new("kill").args(["-0", &pid.to_string()]).output() {
        Ok(o) => o.status.success() || String::from_utf8_lossy(&o.stderr).to_ascii_lowercase().contains("not permitted"),
        Err(_) => true,
    }
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    match std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")),
        Err(_) => true,
    }
}

#[cfg(not(any(unix, windows)))]
fn process_alive(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parses() {
        assert_eq!(parse_content_range("bytes 100-999/1000"), Some(ContentRange { start: Some(100), total: Some(1000) }));
        assert_eq!(parse_content_range("bytes 5-9/*"), Some(ContentRange { start: Some(5), total: None }));
        assert_eq!(parse_content_range("bytes */1000"), Some(ContentRange { start: None, total: Some(1000) }));
        assert_eq!(parse_content_range("items 1-2/3"), None);
        assert_eq!(parse_content_range("bytes x-2/3"), None);
    }

    #[test]
    fn suffix_paths() {
        let d = Path::new("/tmp/m/model.gguf");
        assert_eq!(part_path(d), PathBuf::from("/tmp/m/model.gguf.part"));
        assert_eq!(lock_path(d), PathBuf::from("/tmp/m/model.gguf.lock"));
    }

    #[test]
    fn own_process_is_alive() {
        assert!(process_alive(std::process::id()));
    }
}
