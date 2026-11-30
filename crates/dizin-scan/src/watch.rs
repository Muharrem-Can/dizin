//! Canlı izleme: `notify` + `notify-debouncer-full`.
//!
//! Toplu değişiklikler (git checkout, npm install) debounce penceresinde birleştirilir; callback'e
//! etkilenen yolların tekilleştirilmiş listesi verilir.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use dizin_core::text::nfc;
use notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};

/// İzleme tutamağı; drop edilince izleme durur.
pub struct WatchHandle {
    debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
    roots: Vec<PathBuf>,
}

impl WatchHandle {
    /// İzlenen kökler (mutlak, NFC; `watch`'a verilen biçimde).
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// İzlemeyi durdurur ve debounce iş parçacığının bitmesini bekler (drop ile aynı, ama bloklar).
    pub fn stop(self) {
        self.debouncer.stop();
    }
}

impl fmt::Debug for WatchHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WatchHandle")
            .field("roots", &self.roots)
            .finish_non_exhaustive()
    }
}

/// Kökleri özyinelemeli izler. Her değişiklik grubunda (create/modify/remove/rename) etkilenen yolların
/// listesi `on_change`'e verilir: **mutlak** (köke göre relatif değil), NFC, tekilleştirilmiş; yeniden
/// adlandırmada eski ve yeni yol birlikte gelir. Yollar, `roots` içinde verilen kök biçimiyle başlar
/// (macOS'ta `/var` → `/private/var` gibi sembolik bağ çözümlemeleri geri çevrilir).
///
/// **Tam yeniden tarama sinyali:** olay tamponu taştığında (Windows `ReadDirectoryChangesW`, inotify
/// `IN_Q_OVERFLOW`, FSEvents rescan bayrağı) veya izleyici hata bildirdiğinde listede kök yolunun kendisi
/// yer alır; kökü gören çağıran o kökü baştan taramalıdır. Boş liste hiçbir zaman verilmez.
///
/// `debounce_ms`: olayların birleştirileceği sessizlik süresi ([`crate::DEFAULT_DEBOUNCE_MS`] önerilir).
pub fn watch(
    roots: &[PathBuf],
    debounce_ms: u64,
    mut on_change: impl FnMut(Vec<PathBuf>) + Send + 'static,
) -> anyhow::Result<WatchHandle> {
    anyhow::ensure!(!roots.is_empty(), "izlenecek kök verilmedi");

    // (verilen biçim, gerçek yol) çiftleri: izleme gerçek yolla kurulur, olaylar verilen biçime çevrilir.
    let mut mapped: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(roots.len());
    for root in roots {
        let given = nfc_path(
            &std::path::absolute(root)
                .with_context(|| format!("kök mutlak yola çevrilemedi: {}", root.display()))?,
        );
        let real = std::fs::canonicalize(&given)
            .with_context(|| format!("kök erişilemez: {}", given.display()))?;
        anyhow::ensure!(real.is_dir(), "kök bir dizin değil: {}", given.display());
        mapped.push((given, real));
    }
    let given_roots: Vec<PathBuf> = mapped.iter().map(|(given, _)| given.clone()).collect();

    let roots_for_handler = mapped.clone();
    let handler = move |result: DebounceEventResult| {
        let mut out: Vec<PathBuf> = Vec::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut push = |p: PathBuf, out: &mut Vec<PathBuf>| {
            if seen.insert(p.clone()) {
                out.push(p);
            }
        };
        match result {
            Ok(events) => {
                for event in events {
                    if event.need_rescan() {
                        tracing::warn!("izleme tamponu taştı; tam tarama gerekli");
                        for (given, _) in &roots_for_handler {
                            push(given.clone(), &mut out);
                        }
                        continue;
                    }
                    for path in &event.paths {
                        push(to_given_form(path, &roots_for_handler), &mut out);
                    }
                }
            }
            Err(errors) => {
                for err in &errors {
                    tracing::warn!(error = %err, "izleme hatası; tam tarama gerekli");
                }
                for (given, _) in &roots_for_handler {
                    push(given.clone(), &mut out);
                }
            }
        }
        if !out.is_empty() {
            on_change(out);
        }
    };

    let mut debouncer = new_debouncer(Duration::from_millis(debounce_ms), None, handler)
        .context("izleyici oluşturulamadı")?;
    for (given, real) in &mapped {
        debouncer
            .watch(real, RecursiveMode::Recursive)
            .with_context(|| format!("kök izlenemiyor: {}", given.display()))?;
    }
    tracing::debug!(roots = ?given_roots, debounce_ms, "izleme başladı");

    Ok(WatchHandle {
        debouncer,
        roots: given_roots,
    })
}

/// Olay yolunu NFC'ye çevirir ve gerçek kök önekini verilen kök biçimine geri döndürür.
fn to_given_form(path: &Path, roots: &[(PathBuf, PathBuf)]) -> PathBuf {
    let path = nfc_path(path);
    for (given, real) in roots {
        if given == real {
            continue;
        }
        if let Ok(rest) = path.strip_prefix(real) {
            return given.join(rest);
        }
    }
    path
}

/// Yolu (geçersiz UTF-8 bileşenler kayıplı olmak üzere) NFC normalize eder.
fn nfc_path(path: &Path) -> PathBuf {
    PathBuf::from(nfc(&path.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_paths_are_rewritten_to_given_root() {
        let roots = vec![(PathBuf::from("/var/x"), PathBuf::from("/private/var/x"))];
        assert_eq!(
            to_given_form(Path::new("/private/var/x/a/b.txt"), &roots),
            PathBuf::from("/var/x/a/b.txt")
        );
        // Kök dışı ve zaten verilen biçimde olan yollar dokunulmadan (NFC dışında) geçer.
        assert_eq!(
            to_given_form(Path::new("/var/x/c.txt"), &roots),
            PathBuf::from("/var/x/c.txt")
        );
        assert_eq!(
            to_given_form(Path::new("/private/var/x/s\u{327}.txt"), &roots),
            PathBuf::from("/var/x/ş.txt")
        );
    }

    #[test]
    fn empty_roots_rejected() {
        assert!(watch(&[], 100, |_| {}).is_err());
    }
}
