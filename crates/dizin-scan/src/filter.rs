//! Tarama sırasında uygulanan hariç tutma kuralları.
//!
//! Karar sırası (ilk eşleşen kazanır):
//! 1. [`NEVER_INDEX_FILES`] → her zaman atla (beyaz liste ile bile açılamaz).
//! 2. `extra_ignore_globs` → `Ignore` ise atla, `!` ile beyaz listeye alınmışsa gizli/varsayılan kontrolünü atlayarak tut.
//! 3. Gizli girdi (adı `.` ile başlayan) → atla.
//! 4. Dizinse [`DEFAULT_IGNORE_DIRS`], dosyaysa [`DEFAULT_IGNORE_FILES`] → atla.
//!
//! `.dizinignore` dosyaları burada değil, `ignore::WalkBuilder` içinde uygulanır.

use std::collections::HashSet;
use std::path::Path;

use anyhow::Context;
use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::{DEFAULT_IGNORE_DIRS, DEFAULT_IGNORE_FILES, NEVER_INDEX_FILES};

/// Kök başına bir kez kurulan, iş parçacıkları arasında paylaşılan filtre.
pub(crate) struct EntryFilter {
    dirs: HashSet<&'static str>,
    never: Gitignore,
    defaults: Gitignore,
    extra: Gitignore,
}

impl EntryFilter {
    pub(crate) fn new(root: &Path, extra_globs: &[String]) -> anyhow::Result<Self> {
        Ok(Self {
            dirs: DEFAULT_IGNORE_DIRS.iter().copied().collect(),
            never: build_matcher(root, NEVER_INDEX_FILES.iter().copied(), true)
                .context("güvenlik hariç tutma listesi kurulamadı")?,
            defaults: build_matcher(root, DEFAULT_IGNORE_FILES.iter().copied(), true)
                .context("varsayılan hariç tutma listesi kurulamadı")?,
            // Kullanıcı kalıpları büyük/küçük harf duyarsız: macOS/Windows dosya sistemleri öyle, `*.js` `App.JS`'i de yakalasın
            extra: build_matcher(root, extra_globs.iter().map(String::as_str), true)
                .context("extra_ignore_globs geçersiz")?,
        })
    }

    /// `true` → girdi taranır; `false` → atlanır (dizinse alt ağacına girilmez).
    /// `path` kök altındaki tam yol, `name` son bileşen.
    pub(crate) fn keep(&self, path: &Path, name: &str, is_dir: bool) -> bool {
        if self.never.matched(path, is_dir).is_ignore() {
            return false;
        }
        match self.extra.matched(path, is_dir) {
            Match::Ignore(_) => return false,
            Match::Whitelist(_) => return true,
            Match::None => {}
        }
        if name.starts_with('.') {
            return false;
        }
        if is_dir {
            !self.dirs.contains(name) && !crate::is_ignored_dir_name(name)
        } else {
            !self.defaults.matched(path, false).is_ignore()
        }
    }
}

/// İzleyici tek dosya olayları için: `abs` (kök altında) taranır mıydı? Kökten dosyaya kadar her dizin ve dosyanın
/// kendisi tarama filtresinden geçirilir (gizli, varsayılan listeler, güvenlik listesi, `extra_globs`).
/// `.dizinignore` dosyalarına bakılmaz (yürüyüş katmanında uygulanır); tam doğruluk için yeniden tarama yeterlidir.
pub fn should_index_path(root: &Path, abs: &Path, extra_globs: &[String]) -> anyhow::Result<bool> {
    let rel = match abs.strip_prefix(root) {
        Ok(r) => r,
        Err(_) => return Ok(false),
    };
    let filter = EntryFilter::new(root, extra_globs)?;
    let comps: Vec<_> = rel.components().collect();
    let mut cur = root.to_path_buf();
    for (i, c) in comps.iter().enumerate() {
        cur.push(c);
        let name = c.as_os_str().to_string_lossy();
        let is_dir = i + 1 < comps.len();
        if !filter.keep(&cur, &name, is_dir) {
            return Ok(false);
        }
    }
    Ok(!comps.is_empty())
}

/// Verilen gitignore satırlarından eşleştirici kurar; boş listede boş eşleştirici döner.
fn build_matcher<'a>(
    root: &Path,
    lines: impl Iterator<Item = &'a str>,
    case_insensitive: bool,
) -> anyhow::Result<Gitignore> {
    let mut builder = GitignoreBuilder::new(root);
    builder.case_insensitive(case_insensitive)?;
    let mut any = false;
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        builder
            .add_line(None, line)
            .with_context(|| format!("geçersiz kalıp: {line:?}"))?;
        any = true;
    }
    if any {
        Ok(builder.build()?)
    } else {
        Ok(Gitignore::empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(extra: &[&str]) -> EntryFilter {
        let extra: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
        EntryFilter::new(Path::new("/root"), &extra).unwrap()
    }

    #[test]
    fn never_index_beats_whitelist() {
        let f = filter(&["!id_rsa", "!*.pem", "!.env"]);
        assert!(!f.keep(Path::new("/root/id_rsa"), "id_rsa", false));
        assert!(!f.keep(Path::new("/root/a/sunucu.PEM"), "sunucu.PEM", false));
        assert!(!f.keep(Path::new("/root/.env"), ".env", false));
        assert!(!f.keep(Path::new("/root/.env.local"), ".env.local", false));
    }

    #[test]
    fn whitelist_reopens_defaults_and_hidden() {
        let f = filter(&["!node_modules", "!.github"]);
        assert!(f.keep(Path::new("/root/node_modules"), "node_modules", true));
        assert!(f.keep(Path::new("/root/.github"), ".github", true));
        assert!(!f.keep(Path::new("/root/target"), "target", true));
        assert!(!f.keep(Path::new("/root/.gizli"), ".gizli", false));
    }

    #[test]
    fn extra_globs_and_defaults() {
        let f = filter(&["*.iso", "yedek/"]);
        assert!(!f.keep(Path::new("/root/a/b.iso"), "b.iso", false));
        assert!(!f.keep(Path::new("/root/yedek"), "yedek", true));
        assert!(f.keep(Path::new("/root/yedek"), "yedek", false)); // `yedek/` yalnızca dizin
        assert!(!f.keep(Path::new("/root/x/THUMBS.DB"), "THUMBS.DB", false));
        assert!(!f.keep(Path::new("/root/x/Cargo.lock"), "Cargo.lock", false));
        assert!(f.keep(Path::new("/root/x/Cargo.toml"), "Cargo.toml", false));
        assert!(f.keep(Path::new("/root/Belgeler"), "Belgeler", true));
    }
}

#[cfg(test)]
mod ignore_defaults_tests {
    use crate::is_ignored_dir_name;

    #[test]
    fn package_dirs_and_bundles_are_ignored() {
        for d in ["node_modules", "vendor", "Pods", "DerivedData", "bower_components", "site-packages"] {
            assert!(is_ignored_dir_name(d), "{d} varsayılan hariç olmalı");
        }
        for b in ["Safari.app", "Foo.FRAMEWORK", "Photos Library.photoslibrary", "Proje.xcodeproj"] {
            assert!(is_ignored_dir_name(b), "{b} macOS paketi olarak atlanmalı");
        }
        for ok in ["Belgeler", "packages", "src", "application", "app"] {
            assert!(!is_ignored_dir_name(ok), "{ok} taranmalı");
        }
    }
}
