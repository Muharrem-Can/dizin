//! Paralel ilk tarama: `ignore::WalkBuilder` ile yürüyüş, kanal üzerinden tek tüketiciye teslim.

use std::path::{Component, Path};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use dizin_core::text::{nfc, tr_lowercase};
use ignore::{WalkBuilder, WalkState};

use crate::IGNORE_FILE_NAME;
use crate::filter::EntryFilter;

/// Yürüyüş iş parçacıkları ile tüketici arasındaki kanalın sınırı (geri basınç için).
const CHANNEL_CAPACITY: usize = 4096;

/// Tek bir dosyanın `stat` bilgisi; `files` tablosunun metadata katmanı (spec §7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMeta {
    /// Köke göre relatif, '/' ayırıcılı, NFC normalize ("Belgeler/Kira Sözleşmesi.pdf").
    pub rel_path: String,
    /// NFC dosya adı.
    pub name: String,
    /// Küçük harf, noktasız uzantı; uzantı yoksa `None`.
    pub ext: Option<String>,
    pub size: u64,
    /// Unix ms.
    pub mtime_ms: i64,
    /// Unix ms; yalnızca unix (inode değişim zamanı), Windows'ta `None`.
    pub ctime_ms: Option<i64>,
    /// macOS/Linux inode; Windows'ta `None`.
    pub inode: Option<u64>,
}

/// Tarama seçenekleri. `Default`: bağlar izlenmez, boyut sınırı yok, ek kalıp yok, iş parçacığı otomatik.
#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// Sembolik bağlar izlensin mi (varsayılan `false`).
    pub follow_links: bool,
    /// Bu boyutu (byte) aşan dosyalar atlanır ve `ScanStats::skipped_large` sayılır (varsayılan `None`).
    pub max_file_size: Option<u64>,
    /// Ek hariç tutma kalıpları (gitignore sözdizimi, köke göre, büyük/küçük harf duyarlı).
    /// `!kalıp` ile gizli girdiler ve varsayılan listeler geri açılabilir; [`crate::NEVER_INDEX_FILES`] açılamaz.
    pub extra_ignore_globs: Vec<String>,
    /// Yürüyüş iş parçacığı sayısı; `0` = otomatik.
    pub threads: usize,
    /// Alt klasör derinliği; `None` = sınırsız, `Some(1)` = yalnızca kökün kendisi.
    pub max_depth: Option<usize>,
    /// İptal bayrağı: `true` olunca yürüyüş en kısa sürede biter (`on_file` çağrıları durur), `Ok` döner.
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

/// Tarama istatistikleri.
#[derive(Debug, Default, Clone)]
pub struct ScanStats {
    /// `on_file`'a teslim edilen dosya sayısı.
    pub files: u64,
    /// Girilen dizin sayısı (kökün kendisi sayılmaz).
    pub dirs: u64,
    /// Gizli, varsayılan liste, güvenlik listesi veya `extra_ignore_globs` nedeniyle atlanan girdi (dosya + dizin) sayısı.
    /// `.dizinignore` ile elenenler yürüyüş katmanında budandığından buraya yansımaz.
    pub skipped_ignored: u64,
    /// `max_file_size` nedeniyle atlanan dosya sayısı.
    pub skipped_large: u64,
    /// Okunamayan girdi/dizin ve bozuk `.dizinignore` sayısı (tarama devam eder).
    pub errors: u64,
    pub elapsed_ms: u128,
}

#[derive(Default)]
struct Counters {
    files: AtomicU64,
    dirs: AtomicU64,
    skipped_ignored: AtomicU64,
    skipped_large: AtomicU64,
    errors: AtomicU64,
}

impl Counters {
    fn bump(&self, counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// Kökü paralel tarar; her dosya için `on_file` çağrılır (çağrı sırası tanımsız, çağrılar `scan`'i çağıran
/// iş parçacığında yapılır). Sembolik bağlar `opts.follow_links` açık değilse izlenmez.
///
/// Gizli girdiler (adı '.' ile başlayan) ve varsayılan hariç tutmalar ([`crate::DEFAULT_IGNORE_DIRS`],
/// [`crate::DEFAULT_IGNORE_FILES`], [`crate::NEVER_INDEX_FILES`]) atlanır; her dizindeki `.dizinignore`
/// (gitignore sözdizimi, alt dizinlerde geçerli) uygulanır. `.gitignore` / `.ignore` dosyaları
/// dikkate alınmaz. Okuma hataları taramayı durdurmaz; `ScanStats::errors` sayılır ve `tracing` ile loglanır.
pub fn scan(
    root: &Path,
    opts: &ScanOptions,
    mut on_file: impl FnMut(FileMeta) + Send,
) -> anyhow::Result<ScanStats> {
    let start = Instant::now();
    let root_meta =
        std::fs::metadata(root).with_context(|| format!("kök okunamadı: {}", root.display()))?;
    anyhow::ensure!(
        root_meta.is_dir(),
        "kök bir dizin değil: {}",
        root.display()
    );

    let filter = Arc::new(EntryFilter::new(root, &opts.extra_ignore_globs)?);
    let counters = Arc::new(Counters::default());

    let mut builder = WalkBuilder::new(root);
    builder
        // Gizli girdileri sayabilmek için kendimiz eliyoruz (filter_entry).
        .hidden(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .ignore(false)
        .parents(false)
        .follow_links(opts.follow_links)
        .max_depth(opts.max_depth)
        .threads(opts.threads)
        .add_custom_ignore_filename(IGNORE_FILE_NAME);
    {
        let filter = Arc::clone(&filter);
        let counters = Arc::clone(&counters);
        builder.filter_entry(move |entry| {
            // Kökün kendisi hiçbir kurala tabi değil (kullanıcı ~/Library'yi bilerek seçmiş olabilir).
            if entry.depth() == 0 {
                return true;
            }
            let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
            let name = entry.file_name().to_string_lossy();
            if filter.keep(entry.path(), &name, is_dir) {
                true
            } else {
                counters.bump(&counters.skipped_ignored);
                false
            }
        });
    }
    let walker = builder.build_parallel();

    let (tx, rx) = mpsc::sync_channel::<FileMeta>(CHANNEL_CAPACITY);
    let max_file_size = opts.max_file_size;
    let counters_ref = &*counters;
    let cancel = opts.cancel.clone();
    let cancelled = move || cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed));
    let cancelled_walker = cancelled.clone();

    std::thread::scope(|s| {
        s.spawn(move || {
            walker.run(|| {
                let tx = tx.clone();
                let cancelled_walker = cancelled_walker.clone();
                Box::new(move |result| {
                    let entry = match result {
                        Ok(entry) => entry,
                        Err(err) => {
                            counters_ref.bump(&counters_ref.errors);
                            tracing::warn!(error = %err, "tarama hatası");
                            return WalkState::Continue;
                        }
                    };
                    // Örn. bozuk `.dizinignore`: girdi yine de işlenir.
                    if let Some(err) = entry.error() {
                        counters_ref.bump(&counters_ref.errors);
                        tracing::warn!(path = %entry.path().display(), error = %err, "girdi uyarısı");
                    }
                    if cancelled_walker() {
                        return WalkState::Quit;
                    }
                    if entry.depth() == 0 {
                        return WalkState::Continue;
                    }
                    let Some(file_type) = entry.file_type() else {
                        return WalkState::Continue;
                    };
                    if file_type.is_dir() {
                        counters_ref.bump(&counters_ref.dirs);
                        return WalkState::Continue;
                    }
                    // İzlenmeyen sembolik bağ, soket, fifo vb.
                    if !file_type.is_file() {
                        return WalkState::Continue;
                    }
                    let metadata = match entry.metadata() {
                        Ok(m) => m,
                        Err(err) => {
                            counters_ref.bump(&counters_ref.errors);
                            tracing::warn!(path = %entry.path().display(), error = %err, "stat başarısız");
                            return WalkState::Continue;
                        }
                    };
                    if max_file_size.is_some_and(|max| metadata.len() > max) {
                        counters_ref.bump(&counters_ref.skipped_large);
                        return WalkState::Continue;
                    }
                    let Some(meta) = build_meta(root, entry.path(), &metadata) else {
                        counters_ref.bump(&counters_ref.errors);
                        tracing::warn!(path = %entry.path().display(), "yol köke göre çözülemedi");
                        return WalkState::Continue;
                    };
                    counters_ref.bump(&counters_ref.files);
                    // Tüketici kapandıysa (panic vb.) yürüyüşü bitir.
                    if tx.send(meta).is_err() { WalkState::Quit } else { WalkState::Continue }
                })
            });
            // `tx` burada düşer; alıcı döngüsü sona erer.
        });
        for meta in rx {
            if cancelled() {
                break; // rx düşer → gönderici hata alır → yürüyüş Quit
            }
            on_file(meta);
        }
    });

    Ok(ScanStats {
        files: counters.files.load(Ordering::Relaxed),
        dirs: counters.dirs.load(Ordering::Relaxed),
        skipped_ignored: counters.skipped_ignored.load(Ordering::Relaxed),
        skipped_large: counters.skipped_large.load(Ordering::Relaxed),
        errors: counters.errors.load(Ordering::Relaxed),
        elapsed_ms: start.elapsed().as_millis(),
    })
}

/// Tam yol + metadata'dan `FileMeta` üretir; yol kök altında değilse `None`.
fn build_meta(root: &Path, path: &Path, metadata: &std::fs::Metadata) -> Option<FileMeta> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts: Vec<String> = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(os) => parts.push(nfc(&os.to_string_lossy())),
            _ => return None,
        }
    }
    let name = parts.last()?.clone();
    let rel_path = parts.join("/");
    let ext = Path::new(&name)
        .extension()
        .map(|e| tr_lowercase(&e.to_string_lossy()))
        .filter(|e| !e.is_empty());

    Some(FileMeta {
        rel_path,
        name,
        ext,
        size: metadata.len(),
        mtime_ms: metadata.modified().map(system_time_ms).unwrap_or(0),
        ctime_ms: ctime_ms(metadata),
        inode: inode(metadata),
    })
}

/// `SystemTime` → unix ms (1970 öncesi negatif).
fn system_time_ms(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

#[cfg(unix)]
fn ctime_ms(metadata: &std::fs::Metadata) -> Option<i64> {
    use std::os::unix::fs::MetadataExt;
    Some(metadata.ctime() * 1000 + metadata.ctime_nsec() / 1_000_000)
}

#[cfg(not(unix))]
fn ctime_ms(_metadata: &std::fs::Metadata) -> Option<i64> {
    None
}

#[cfg(unix)]
fn inode(metadata: &std::fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(metadata.ino())
}

#[cfg(not(unix))]
fn inode(_metadata: &std::fs::Metadata) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn system_time_to_unix_ms() {
        assert_eq!(system_time_ms(UNIX_EPOCH), 0);
        assert_eq!(
            system_time_ms(UNIX_EPOCH + Duration::from_millis(1500)),
            1500
        );
        assert_eq!(
            system_time_ms(UNIX_EPOCH - Duration::from_millis(250)),
            -250
        );
    }

    #[test]
    fn meta_paths_are_nfc_and_slash_separated() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("Belgeler");
        std::fs::create_dir(&sub).unwrap();
        let file = sub.join("Kira So\u{308}zles\u{327}mesi.PDF");
        std::fs::write(&file, b"x").unwrap();
        let md = std::fs::metadata(&file).unwrap();
        let meta = build_meta(dir.path(), &file, &md).unwrap();
        assert_eq!(meta.rel_path, "Belgeler/Kira Sözleşmesi.PDF");
        assert_eq!(meta.name, "Kira Sözleşmesi.PDF");
        assert_eq!(meta.ext.as_deref(), Some("pdf"));
        assert_eq!(meta.size, 1);
        assert!(meta.mtime_ms > 0);
    }

    #[test]
    fn meta_without_extension() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("README");
        std::fs::write(&file, b"").unwrap();
        let md = std::fs::metadata(&file).unwrap();
        let meta = build_meta(dir.path(), &file, &md).unwrap();
        assert_eq!(meta.ext, None);
        assert_eq!(meta.rel_path, "README");
    }
}
