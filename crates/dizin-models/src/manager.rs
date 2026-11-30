//! Model Manager çekirdeği (spec §6.3 `ModelManager::ensure_models`): profil tespiti, model indirme ve
//! doğrulama, PDFium yerleşimi, sidecar yapılandırması. UI yok; CLI ve Tauri bu API'yi çağırır.
//!
//! Dizinler: `models_dir` (GGUF'lar + `presets.ini`) ve `bin_dir` (llama-server, dylib'ler, PDFium).
//! Ortam: `DIZIN_MODELS_DIR`, `DIZIN_BIN_DIR`, `DIZIN_PROFILE`, `DIZIN_LLAMA_SERVER`.

use crate::download::{Progress, download_file, with_suffix};
use crate::manifest::{Manifest, ModelSpec};
use crate::sidecar::SidecarConfig;
use crate::verify::{ModelStatus, verify};
use anyhow::{Context, Result, bail};
use dizin_core::Profile;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ModelManager {
    pub manifest: Manifest,
    pub models_dir: PathBuf,
    pub bin_dir: PathBuf,
}

impl ModelManager {
    /// `models_dir` = `DIZIN_MODELS_DIR` veya `<app_data>/models`; `bin_dir` = `DIZIN_BIN_DIR` veya `<app_data>/bin`.
    pub fn new(manifest: Manifest) -> Self {
        let models_dir = dizin_core::paths::models_dir();
        let bin_dir = std::env::var_os("DIZIN_BIN_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| dizin_core::paths::app_data_dir().join("bin"));
        Self::with_dirs(manifest, models_dir, bin_dir)
    }

    pub fn with_dirs(manifest: Manifest, models_dir: PathBuf, bin_dir: PathBuf) -> Self {
        Self { manifest, models_dir, bin_dir }
    }

    /// `DIZIN_PROFILE` (klasik|ultralite|lite|plus) varsa o; yoksa toplam RAM'den [`Profile::detect`].
    /// Tanınmayan değer uyarıyla yok sayılır.
    pub fn detect_profile(&self) -> Profile {
        if let Ok(v) = std::env::var("DIZIN_PROFILE") {
            match profile_from_str(&v) {
                Some(p) => return p,
                None => tracing::warn!(value = v, "DIZIN_PROFILE tanınmadı, RAM'den tespit ediliyor"),
            }
        }
        Profile::detect(total_ram_bytes())
    }

    /// Profilin ihtiyaç duyduğu modeller: embedding + `profile.chat_model()`; Klasik'te boş.
    /// Manifestte olmayan bir kimlik uyarıyla atlanır ([`Self::sidecar_config`] bunu hata sayar).
    pub fn required_models(&self, profile: Profile) -> Vec<ModelSpec> {
        required_ids(profile)
            .into_iter()
            .filter_map(|id| {
                let m = self.manifest.model(id);
                if m.is_none() {
                    tracing::warn!(id, "profilin istediği model manifestte yok");
                }
                m.cloned()
            })
            .collect()
    }

    /// Her gerekli model için hızlı durum (yalnızca varlık + boyut; hash hesaplanmaz).
    pub fn status(&self, profile: Profile) -> Result<Vec<(ModelSpec, ModelStatus)>> {
        self.required_models(profile)
            .into_iter()
            .map(|m| verify(&self.models_dir, &m, false).map(|st| (m, st)))
            .collect()
    }

    pub fn all_present(&self, profile: Profile) -> bool {
        self.status(profile).map(|v| v.iter().all(|(_, st)| st.is_ok())).unwrap_or(false)
    }

    /// Eksik ya da boyutu tutmayan modelleri **sırayla** indirir (tek akış; Faz 0'da paralel çift yazıcı dosyaları
    /// bozdu). İndirilen her dosyanın SHA-256'sı doğrulanır; boyutu doğru olan mevcut dosyalar (indirme anında
    /// doğrulanmış sayılır) yeniden hash'lenmez. `on_progress(model_id, progress)`.
    pub async fn ensure_models(&self, profile: Profile, mut on_progress: impl FnMut(&str, Progress)) -> Result<()> {
        let models = self.required_models(profile);
        if models.is_empty() {
            return Ok(());
        }
        tokio::fs::create_dir_all(&self.models_dir)
            .await
            .with_context(|| format!("model dizini oluşturulamadı: {}", self.models_dir.display()))?;
        for m in &models {
            let dest = self.models_dir.join(&m.file);
            match verify(&self.models_dir, m, false)? {
                ModelStatus::Ok => continue,
                ModelStatus::Missing => {}
                st => {
                    tracing::warn!(id = m.id, ?st, "model dosyası bozuk, yeniden indirilecek");
                    tokio::fs::remove_file(&dest).await.with_context(|| format!("silinemedi: {}", dest.display()))?;
                }
            }
            tracing::info!(id = m.id, size = m.size, url = m.url, "model indiriliyor");
            download_file(&m.url, &dest, Some(&m.sha256), Some(m.size), |p| on_progress(&m.id, p))
                .await
                .with_context(|| format!("model indirilemedi: {}", m.id))?;
        }
        Ok(())
    }

    /// `bin_dir / manifest.pdfium.library[host_triple]`; manifestte yoksa platform varsayılanı.
    pub fn pdfium_library_path(&self) -> PathBuf {
        let name: &str = match self.manifest.pdfium.as_ref().and_then(|p| p.library.get(crate::host_triple())) {
            Some(n) => n,
            None => default_pdfium_library_name(),
        };
        let local = self.bin_dir.join(name);
        if local.is_file() {
            return local;
        }
        // Paketlenmiş uygulama: Tauri `frameworks` → Dizin.app/Contents/Frameworks/libpdfium.dylib
        if let Some(fw) = bundle_frameworks_dir() {
            let p = fw.join(name);
            if p.is_file() {
                return p;
            }
        }
        local
    }

    pub fn pdfium_available(&self) -> bool {
        self.pdfium_library_path().is_file()
    }

    /// PDFium'u yerleştirir: manifest `pdfium` bölümündeki host asset'ini indirir, arşivden kütüphaneyi
    /// (`lib/libpdfium.dylib` | `lib/libpdfium.so` | `bin/pdfium.dll`) `bin_dir`'e çıkarır, macOS'ta ad-hoc
    /// `codesign -s - -f` dener (başarısızlık uyarı, hata değil). Kütüphane zaten varsa ağa çıkmaz.
    pub async fn ensure_pdfium(&self, on_progress: impl FnMut(Progress)) -> Result<PathBuf> {
        let lib = self.pdfium_library_path();
        if lib.is_file() {
            return Ok(lib);
        }
        let spec = self.manifest.pdfium.as_ref().context("manifestte pdfium bölümü yok")?;
        let triple = crate::host_triple();
        let asset = spec.assets.get(triple).with_context(|| format!("pdfium için {triple} asset'i yok"))?;
        let lib_name = lib.file_name().and_then(|n| n.to_str()).context("pdfium kütüphane adı geçersiz")?.to_string();

        tokio::fs::create_dir_all(&self.bin_dir)
            .await
            .with_context(|| format!("bin dizini oluşturulamadı: {}", self.bin_dir.display()))?;
        let url = format!("{}{}", spec.base_url, asset);
        let archive = self.bin_dir.join(asset);
        tracing::info!(tag = spec.tag, url, "pdfium indiriliyor");
        download_file(&url, &archive, None, None, on_progress).await.context("pdfium indirilemedi")?;

        let (a, out) = (archive.clone(), lib.clone());
        let extracted = tokio::task::spawn_blocking(move || extract_library(&a, &lib_name, &out)).await?;
        let _ = tokio::fs::remove_file(&archive).await;
        extracted?;

        #[cfg(target_os = "macos")]
        codesign_adhoc(&lib).await;

        tracing::info!(path = %lib.display(), "pdfium hazır");
        Ok(lib)
    }

    /// Sidecar binary: `DIZIN_LLAMA_SERVER` (varlık kontrolü yapılmaz; hata `Sidecar::spawn`'da) →
    /// `bin_dir/llama-server-<triple>[.exe]` → (yalnızca debug derlemede) repo `apps/desktop/src-tauri/binaries/`.
    pub fn sidecar_path(&self) -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("DIZIN_LLAMA_SERVER")
            && !p.is_empty()
        {
            return Some(PathBuf::from(p));
        }
        let name = crate::sidecar_file_name();
        let local = self.bin_dir.join(&name);
        if local.is_file() {
            return Some(local);
        }
        // Paketlenmiş uygulama: Tauri externalBin → yürütülebilirin yanında `llama-server` (üçlü eki düşer)
        if let Some(p) = bundle_sidecar_path()
            && p.is_file()
        {
            return Some(p);
        }
        if cfg!(debug_assertions) {
            let dev = repo_binaries_dir().join(&name);
            if dev.is_file() {
                return Some(dev);
            }
        }
        None
    }

    /// Profil için [`SidecarConfig`]: `models` = gerekli modeller, `presets_path` = `models_dir/presets.ini`,
    /// `max_models` 2, `gpu_layers` 99, `lib_dir` = binary'nin dizini (geliştirmede dylib'ler yanında).
    /// Klasik profil ve eksik binary/model hatadır.
    pub fn sidecar_config(&self, profile: Profile, log_path: Option<PathBuf>) -> Result<SidecarConfig> {
        let ids = required_ids(profile);
        if ids.is_empty() {
            bail!("{profile:?} profili sidecar gerektirmez");
        }
        let models = ids
            .into_iter()
            .map(|id| self.manifest.model(id).cloned().with_context(|| format!("manifestte model yok: {id}")))
            .collect::<Result<Vec<_>>>()?;
        let binary = self.sidecar_path().with_context(|| {
            format!(
                "llama-server bulunamadı (DIZIN_LLAMA_SERVER ya da {}); scripts/fetch-llama-server.sh çalıştırın",
                self.bin_dir.join(crate::sidecar_file_name()).display()
            )
        })?;
        // dylib'ler: geliştirmede binary'nin yanında; pakette Contents/Frameworks
        let lib_dir = match (binary.parent(), bundle_frameworks_dir()) {
            (Some(dir), Some(fw)) if bundle_sidecar_path().is_some_and(|b| b == binary) && fw.is_dir() => {
                let _ = dir;
                Some(fw)
            }
            (dir, _) => dir.map(Path::to_path_buf),
        };
        Ok(SidecarConfig {
            lib_dir,
            binary,
            models_dir: self.models_dir.clone(),
            presets_path: self.models_dir.join("presets.ini"),
            models,
            max_models: 2,
            gpu_layers: 99,
            log_path,
        })
    }
}

/// Profilin model kimlikleri: embedding önce, sonra chat. Klasik'te boş.
fn required_ids(profile: Profile) -> Vec<&'static str> {
    [profile.embed_model(), profile.chat_model()].into_iter().flatten().collect()
}

fn profile_from_str(s: &str) -> Option<Profile> {
    match dizin_core::text::tr_lowercase(s.trim()).as_str() {
        "klasik" => Some(Profile::Klasik),
        "ultralite" => Some(Profile::Ultralite),
        "lite" => Some(Profile::Lite),
        "plus" => Some(Profile::Plus),
        _ => None,
    }
}

/// Toplam fiziksel RAM. macOS `sysctl hw.memsize`, Linux `/proc/meminfo`; diğerleri ve hata: 16 GB varsay.
fn total_ram_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("sysctl").args(["-n", "hw.memsize"]).output();
        if let Ok(o) = out
            && let Ok(v) = String::from_utf8_lossy(&o.stdout).trim().parse::<u64>()
        {
            return v;
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(s) = std::fs::read_to_string("/proc/meminfo")
            && let Some(kb) = s
                .lines()
                .find_map(|l| l.strip_prefix("MemTotal:"))
                .and_then(|r| r.trim().split_whitespace().next())
                .and_then(|n| n.parse::<u64>().ok())
        {
            return kb * 1024;
        }
    }
    16 << 30
}

fn default_pdfium_library_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}

/// Geliştirme: `scripts/fetch-*.sh`'nin doldurduğu repo içi dizin.
/// Paket içi sidecar: `<exe dizini>/llama-server[.exe]` (Tauri externalBin adı).
fn bundle_sidecar_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let name = if cfg!(target_os = "windows") { "llama-server.exe" } else { "llama-server" };
    Some(dir.join(name))
}

/// macOS paketinde `Contents/Frameworks` (Tauri `bundle.macOS.frameworks`); diğer platformlarda exe dizini.
fn bundle_frameworks_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if cfg!(target_os = "macos") {
        let fw = dir.parent()?.join("Frameworks");
        return Some(fw);
    }
    Some(dir.to_path_buf())
}

fn repo_binaries_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/src-tauri/binaries"))
}

/// Arşivden (`.zip` → zip; diğerleri gzip'li tar) adı `lib_name` olan ilk dosyayı `out`'a çıkarır.
/// Önce `<out>.tmp`'ye yazılır, sonra `rename` — yarım dosya asla kütüphane adıyla görünmez.
fn extract_library(archive: &Path, lib_name: &str, out: &Path) -> Result<()> {
    let tmp = with_suffix(out, ".tmp");
    let is_zip = archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let found = if is_zip { extract_from_zip(archive, lib_name, &tmp) } else { extract_from_tgz(archive, lib_name, &tmp) }
        .with_context(|| format!("arşiv açılamadı: {}", archive.display()))?;
    if !found {
        let _ = std::fs::remove_file(&tmp);
        bail!("{lib_name} arşivde bulunamadı: {}", archive.display());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&tmp, out).with_context(|| format!("yeniden adlandırılamadı: {}", out.display()))?;
    Ok(())
}

fn extract_from_tgz(archive: &Path, lib_name: &str, out: &Path) -> Result<bool> {
    let f = std::fs::File::open(archive)?;
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(f)));
    for entry in ar.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let matches = entry.path()?.file_name().and_then(|n| n.to_str()) == Some(lib_name);
        if matches {
            let mut o = std::fs::File::create(out)?;
            std::io::copy(&mut entry, &mut o)?;
            return Ok(true);
        }
    }
    Ok(false)
}

fn extract_from_zip(archive: &Path, lib_name: &str, out: &Path) -> Result<bool> {
    let f = std::fs::File::open(archive)?;
    let mut ar = zip::ZipArchive::new(std::io::BufReader::new(f))?;
    for i in 0..ar.len() {
        let mut entry = ar.by_index(i)?;
        if !entry.is_file() {
            continue;
        }
        let matches = entry.enclosed_name().and_then(|p| p.file_name().and_then(|n| n.to_str()).map(String::from))
            == Some(lib_name.to_string());
        if matches {
            let mut o = std::fs::File::create(out)?;
            std::io::copy(&mut entry, &mut o)?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Ad-hoc imza (`codesign -s - -f`). Notarization Faz 5'te Developer ID ile; burada başarısızlık yalnızca uyarı.
#[cfg(target_os = "macos")]
async fn codesign_adhoc(path: &Path) {
    match tokio::process::Command::new("codesign").args(["-s", "-", "-f"]).arg(path).output().await {
        Ok(o) if o.status.success() => tracing::info!(path = %path.display(), "pdfium ad-hoc imzalandı"),
        Ok(o) => tracing::warn!(
            path = %path.display(),
            stderr = %String::from_utf8_lossy(&o.stderr).trim(),
            "codesign başarısız (devam ediliyor)"
        ),
        Err(e) => tracing::warn!(error = %e, "codesign çalıştırılamadı (devam ediliyor)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names_parse() {
        assert_eq!(profile_from_str("ultralite"), Some(Profile::Ultralite));
        assert_eq!(profile_from_str(" Plus "), Some(Profile::Plus));
        assert_eq!(profile_from_str("LİTE"), Some(Profile::Lite));
        assert_eq!(profile_from_str("klasik"), Some(Profile::Klasik));
        assert_eq!(profile_from_str("turbo"), None);
    }

    #[test]
    fn required_ids_per_profile() {
        assert!(required_ids(Profile::Klasik).is_empty());
        assert_eq!(required_ids(Profile::Ultralite), ["embeddinggemma-300m", "qwen3.5-0.8b"]);
        assert_eq!(required_ids(Profile::Lite), ["embeddinggemma-300m", "qwen3.5-2b"]);
        assert_eq!(required_ids(Profile::Plus), ["embeddinggemma-300m", "qwen3.5-2b"]);
    }

    #[test]
    fn ram_detection_is_sane() {
        let ram = total_ram_bytes();
        assert!(ram >= 1 << 30, "RAM {ram} bayt olamaz");
    }

    #[test]
    fn extracts_library_from_tgz_and_zip() {
        let dir = tempfile::tempdir().unwrap();
        let payload = b"dylib-bytes";

        // tgz: lib/libx.dylib
        let tgz = dir.path().join("a.tgz");
        {
            let f = std::fs::File::create(&tgz).unwrap();
            let enc = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
            let mut b = tar::Builder::new(enc);
            let mut h = tar::Header::new_gnu();
            h.set_size(payload.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, "lib/libx.dylib", &payload[..]).unwrap();
            b.into_inner().unwrap().finish().unwrap();
        }
        let out = dir.path().join("libx.dylib");
        extract_library(&tgz, "libx.dylib", &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), payload);
        assert!(extract_library(&tgz, "yok.dylib", &dir.path().join("yok.dylib")).is_err());

        // zip: bin/x.dll
        let zp = dir.path().join("a.zip");
        {
            use std::io::Write;
            let f = std::fs::File::create(&zp).unwrap();
            let mut w = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            w.start_file("bin/x.dll", opts).unwrap();
            w.write_all(payload).unwrap();
            w.finish().unwrap();
        }
        let out = dir.path().join("x.dll");
        extract_library(&zp, "x.dll", &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), payload);
    }
}
