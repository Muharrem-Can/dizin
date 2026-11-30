//! Görsellerde yazı tanıma (OCR): macOS'ta `dizin-ocr` yardımcı süreci (Apple Vision, Neural Engine; model indirmesi
//! yok, Türkçe destekli). Uzun ömürlü tek süreç: açılışta ~15 sn ısınır, sonra görsel başına ~0,3–1 sn. Yardımcı
//! yoksa / çökerse OCR sessizce atlanır (EXIF yine çıkar). Protokol: stdin satır = yol, stdout satır = JSON
//! `{"ok":true,"text":...,"lines":n,"ms":n}` / `{"ok":false,"error":...}`; ilk satır `{"ready":true}`.
//! Metin dışarı çıkmaz; süreç yalnızca 127.0.0.1 bile değil, boru üzerinden konuşur.

use anyhow::{Context, Result, anyhow};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// OCR uygulanan uzantılar (raster; svg hariç).
pub const OCR_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "heic", "heif", "tiff", "tif", "bmp", "gif"];
/// Isınma dahil ilk yanıt için üst sınır; sonraki isteklerde de aynı (5.000×3.000 fotoğraf < 1 sn).
pub const OCR_TIMEOUT: Duration = Duration::from_secs(45);
const READY_TIMEOUT: Duration = Duration::from_secs(60);

static ENABLED: AtomicBool = AtomicBool::new(true);
static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
static HELPER: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Ayar: kapalıysa `recognize` `Ok(None)` döner (yardımcı açık kalabilir).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

#[derive(Debug, Clone)]
pub struct OcrResult {
    pub text: String,
    pub lines: usize,
    pub ms: u64,
}

fn triple() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("aarch64-apple-darwin")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("x86_64-apple-darwin")
    } else {
        None
    }
}

/// Yardımcı yolu: `DIZIN_OCR_BIN` → `DIZIN_BIN_DIR/dizin-ocr-<üçlü>` → uygulama yanındaki `dizin-ocr` (Tauri externalBin)
/// → geliştirmede depo `binaries/`. Bir kez çözülür.
pub fn helper_path() -> Option<&'static Path> {
    HELPER
        .get_or_init(|| {
            if let Some(p) = std::env::var_os("DIZIN_OCR_BIN").filter(|v| !v.is_empty()) {
                return Some(PathBuf::from(p));
            }
            let triple = triple()?;
            let name = format!("dizin-ocr-{triple}");
            if let Some(dir) = std::env::var_os("DIZIN_BIN_DIR").filter(|v| !v.is_empty()) {
                let p = PathBuf::from(dir).join(&name);
                if p.is_file() {
                    return Some(p);
                }
            }
            if let Ok(exe) = std::env::current_exe()
                && let Some(dir) = exe.parent()
            {
                let p = dir.join("dizin-ocr");
                if p.is_file() {
                    return Some(p);
                }
            }
            if cfg!(debug_assertions) {
                let p = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/src-tauri/binaries")).join(&name);
                if p.is_file() {
                    return Some(p);
                }
            }
            None
        })
        .as_deref()
}

pub fn available() -> bool {
    helper_path().is_some()
}

struct Engine {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
}

impl Engine {
    fn spawn(path: &Path) -> Result<Self> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("dizin-ocr başlatılamadı: {}", path.display()))?;
        let stdin = child.stdin.take().context("stdin")?;
        let stdout = child.stdout.take().context("stdout")?;
        let (tx, rx) = sync_channel::<String>(8);
        std::thread::Builder::new()
            .name("dizin-ocr-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            })
            .context("okuyucu iş parçacığı")?;
        // Isınma bitene kadar bekle
        match rx.recv_timeout(READY_TIMEOUT) {
            Ok(l) if l.contains("\"ready\"") => {}
            Ok(other) => tracing_warn(&format!("dizin-ocr beklenmeyen ilk satır: {other}")),
            Err(_) => {
                let _ = child.kill();
                return Err(anyhow!("dizin-ocr ısınma zaman aşımı"));
            }
        }
        Ok(Self { child, stdin, rx })
    }

    fn request(&mut self, path: &Path) -> Result<OcrResult> {
        writeln!(self.stdin, "{}", path.display()).context("dizin-ocr yazma")?;
        self.stdin.flush().ok();
        match self.rx.recv_timeout(OCR_TIMEOUT) {
            Ok(line) => parse_line(&line),
            Err(RecvTimeoutError::Timeout) => Err(anyhow!("OCR zaman aşımı ({} sn)", OCR_TIMEOUT.as_secs())),
            Err(RecvTimeoutError::Disconnected) => Err(anyhow!("dizin-ocr kapandı")),
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn tracing_warn(msg: &str) {
    eprintln!("dizin-ocr: {msg}");
}

/// Yardımcının tek satır yanıtını çözer.
pub fn parse_line(line: &str) -> Result<OcrResult> {
    let v: serde_json::Value = serde_json::from_str(line).context("dizin-ocr JSON")?;
    if v.get("ok").and_then(|b| b.as_bool()) != Some(true) {
        return Err(anyhow!("{}", v.get("error").and_then(|e| e.as_str()).unwrap_or("OCR hatası")));
    }
    Ok(OcrResult {
        text: v.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string(),
        lines: v.get("lines").and_then(|n| n.as_u64()).unwrap_or(0) as usize,
        ms: v.get("ms").and_then(|n| n.as_u64()).unwrap_or(0),
    })
}

/// Yardımcıyı önceden başlatır (ısınma arka planda bitsin). Yoksa sessiz.
pub fn warm_up() {
    if !enabled() {
        return;
    }
    let Some(path) = helper_path() else { return };
    let mut g = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        match Engine::spawn(path) {
            Ok(e) => *g = Some(e),
            Err(e) => tracing_warn(&format!("{e:#}")),
        }
    }
}

/// Görseldeki yazı. `Ok(None)`: OCR kapalı ya da yardımcı yok. Hata: bu görsel için OCR başarısız (EXIF yine kullanılır).
/// Tek süreç → çağrılar sıralı; çökme/zaman aşımında süreç düşürülür, sonraki çağrı yeniden başlatır.
pub fn recognize(path: &Path) -> Result<Option<OcrResult>> {
    if !enabled() {
        return Ok(None);
    }
    let Some(helper) = helper_path() else { return Ok(None) };
    let mut g = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(Engine::spawn(helper)?);
    }
    let eng = g.as_mut().expect("engine");
    match eng.request(path) {
        Ok(r) => Ok(Some(r)),
        Err(e) => {
            *g = None; // süreç kuşkulu: düşür
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_helper_lines() {
        let r = parse_line(r#"{"ok":true,"text":"Fatura No: 12","lines":1,"ms":420}"#).unwrap();
        assert_eq!(r.text, "Fatura No: 12");
        assert_eq!(r.lines, 1);
        assert!(parse_line(r#"{"ok":false,"error":"görsel açılamadı"}"#).is_err());
        assert!(parse_line("bozuk").is_err());
    }

    /// Yardımcı derlenmişse (macOS) gerçek tanıma: metin içeren PNG'yi çalışma anında üretemiyoruz;
    /// yazısız 1×1 görselde boş ama başarılı yanıt beklenir.
    #[test]
    fn helper_roundtrip_if_available() {
        if !available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bos.bmp");
        // 64×64 beyaz BMP (24 bit): başlık elle, piksel verisi düz
        let (w, h) = (64u32, 64u32);
        let row = (w * 3).div_ceil(4) * 4;
        let data = row * h;
        let mut b = Vec::with_capacity(54 + data as usize);
        b.extend_from_slice(b"BM");
        b.extend_from_slice(&(54 + data).to_le_bytes());
        b.extend_from_slice(&[0, 0, 0, 0]);
        b.extend_from_slice(&54u32.to_le_bytes());
        b.extend_from_slice(&40u32.to_le_bytes());
        b.extend_from_slice(&w.to_le_bytes());
        b.extend_from_slice(&h.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&data.to_le_bytes());
        b.extend_from_slice(&[0x13, 0x0B, 0, 0, 0x13, 0x0B, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        b.resize(54 + data as usize, 0xFF);
        std::fs::write(&p, b).unwrap();
        let r = recognize(&p).unwrap().expect("yardımcı var");
        assert_eq!(r.lines, 0);
    }
}
