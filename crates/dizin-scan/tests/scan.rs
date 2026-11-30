//! `scan` entegrasyon testleri (tempfile ile gerçek dosya sistemi).

use std::path::Path;

use dizin_scan::{FileMeta, ScanOptions, ScanStats, scan};

/// Kökü tarar, sonuçları `rel_path`'e göre sıralı döndürür.
fn scan_sorted(root: &Path, opts: &ScanOptions) -> (Vec<FileMeta>, ScanStats) {
    let mut files = Vec::new();
    let stats = scan(root, opts, |m| files.push(m)).expect("tarama başarısız");
    files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    (files, stats)
}

fn rel_paths(files: &[FileMeta]) -> Vec<&str> {
    files.iter().map(|f| f.rel_path.as_str()).collect()
}

fn write(root: &Path, rel: &str, contents: &[u8]) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

#[test]
fn nfd_names_become_nfc() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "Bilirkis\u{327}ilik.pdf", b"pdf");
    write(dir.path(), "Belgeler/RAPOR.PDF", b"pdf");

    let (files, stats) = scan_sorted(dir.path(), &ScanOptions::default());
    assert_eq!(
        rel_paths(&files),
        vec!["Belgeler/RAPOR.PDF", "Bilirkişilik.pdf"]
    );
    assert_eq!(files[1].name, "Bilirkişilik.pdf");
    assert_eq!(files[1].ext.as_deref(), Some("pdf"));
    assert_eq!(
        files[0].ext.as_deref(),
        Some("pdf"),
        "uzantı küçük harfe çevrilmeli"
    );
    assert_eq!(files[0].size, 3);
    assert!(files[0].mtime_ms > 0);
    #[cfg(unix)]
    {
        assert!(files[0].inode.is_some());
        assert!(files[0].ctime_ms.is_some());
    }
    assert_eq!(stats.files, 2);
    assert_eq!(stats.dirs, 1);
    assert_eq!(stats.errors, 0);
}

#[test]
fn default_dirs_are_pruned() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "a.txt", b"a");
    write(dir.path(), "sub/b.txt", b"b");
    write(dir.path(), "node_modules/pkg/index.js", b"js");
    write(dir.path(), "sub/target/debug/bin", b"bin");

    let (files, stats) = scan_sorted(dir.path(), &ScanOptions::default());
    assert_eq!(rel_paths(&files), vec!["a.txt", "sub/b.txt"]);
    assert_eq!(
        stats.dirs, 1,
        "yalnızca `sub` girilmeli; node_modules ve target budanmalı"
    );
    assert_eq!(stats.skipped_ignored, 2);
    assert_eq!(stats.files, 2);
}

#[test]
fn dizinignore_applies_to_subtree() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".dizinignore", b"*.log\n");
    write(dir.path(), "x.log", b"log");
    write(dir.path(), "keep.txt", b"k");
    write(dir.path(), "a.bak", b"bak");
    write(dir.path(), "sub/y.log", b"log");
    write(dir.path(), "sub/z.txt", b"z");
    write(dir.path(), "sub/.dizinignore", b"*.bak\n");
    write(dir.path(), "sub/b.bak", b"bak");
    write(dir.path(), "sub/deeper/c.bak", b"bak");
    write(dir.path(), "sub/deeper/w.log", b"log");
    write(dir.path(), "sub/deeper/ok.md", b"md");

    let (files, _) = scan_sorted(dir.path(), &ScanOptions::default());
    assert_eq!(
        rel_paths(&files),
        vec!["a.bak", "keep.txt", "sub/deeper/ok.md", "sub/z.txt"]
    );
}

#[test]
fn hidden_entries_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".gizli.txt", b"h");
    write(dir.path(), ".gizlidir/a.txt", b"h");
    write(dir.path(), "normal.txt", b"n");

    let (files, stats) = scan_sorted(dir.path(), &ScanOptions::default());
    assert_eq!(rel_paths(&files), vec!["normal.txt"]);
    assert_eq!(stats.skipped_ignored, 2);
    assert_eq!(stats.dirs, 0);
}

#[test]
fn max_file_size_skips_large_files() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "small.bin", &[0u8; 10]);
    write(dir.path(), "big.bin", &[0u8; 2000]);

    let opts = ScanOptions {
        max_file_size: Some(1000),
        ..ScanOptions::default()
    };
    let (files, stats) = scan_sorted(dir.path(), &opts);
    assert_eq!(rel_paths(&files), vec!["small.bin"]);
    assert_eq!(stats.skipped_large, 1);
    assert_eq!(stats.files, 1);
}

#[test]
fn never_index_files_cannot_be_whitelisted() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ".env", b"SECRET=1");
    write(dir.path(), ".env.local", b"SECRET=2");
    write(dir.path(), "id_rsa", b"key");
    write(dir.path(), "sunucu.pem", b"pem");
    write(dir.path(), "kasa.kdbx", b"db");
    write(dir.path(), "ok.txt", b"ok");
    // Hem .dizinignore hem extra_ignore_globs ile beyaz listeye alma denemesi.
    write(
        dir.path(),
        ".dizinignore",
        b"!.env\n!.env.*\n!id_rsa\n!*.pem\n!*.kdbx\n",
    );
    let opts = ScanOptions {
        extra_ignore_globs: ["!.env", "!.env.*", "!id_rsa", "!*.pem", "!*.kdbx"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        ..ScanOptions::default()
    };

    let (files, _) = scan_sorted(dir.path(), &opts);
    assert_eq!(rel_paths(&files), vec!["ok.txt"]);
    let (files, _) = scan_sorted(dir.path(), &ScanOptions::default());
    assert_eq!(rel_paths(&files), vec!["ok.txt"]);
}

#[test]
fn extra_globs_and_default_file_patterns() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "film.iso", b"iso");
    write(dir.path(), "yedek/eski.txt", b"e");
    write(dir.path(), "indirilen.part", b"p");
    write(dir.path(), "Cargo.lock", b"l");
    write(dir.path(), "notlar.txt", b"n");

    let opts = ScanOptions {
        extra_ignore_globs: vec!["*.iso".to_string(), "yedek/".to_string()],
        ..ScanOptions::default()
    };
    let (files, stats) = scan_sorted(dir.path(), &opts);
    assert_eq!(rel_paths(&files), vec!["notlar.txt"]);
    assert_eq!(stats.skipped_ignored, 4);
}

#[test]
fn whitelist_reopens_default_dir() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "node_modules/pkg/index.js", b"js");
    let opts = ScanOptions {
        extra_ignore_globs: vec!["!node_modules".to_string()],
        ..ScanOptions::default()
    };
    let (files, _) = scan_sorted(dir.path(), &opts);
    assert_eq!(rel_paths(&files), vec!["node_modules/pkg/index.js"]);
}

#[cfg(unix)]
#[test]
fn symlinks_are_not_followed_by_default() {
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "dis.txt", b"d");
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "ic.txt", b"i");
    std::os::unix::fs::symlink(outside.path(), dir.path().join("bag")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("dis.txt"), dir.path().join("bag.txt")).unwrap();

    let (files, stats) = scan_sorted(dir.path(), &ScanOptions::default());
    assert_eq!(rel_paths(&files), vec!["ic.txt"]);
    assert_eq!(stats.dirs, 0);

    let opts = ScanOptions {
        follow_links: true,
        ..ScanOptions::default()
    };
    let (files, _) = scan_sorted(dir.path(), &opts);
    assert_eq!(rel_paths(&files), vec!["bag.txt", "bag/dis.txt", "ic.txt"]);
}

#[test]
fn missing_root_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("yok");
    assert!(scan(&missing, &ScanOptions::default(), |_| {}).is_err());
    write(dir.path(), "dosya.txt", b"x");
    assert!(
        scan(
            &dir.path().join("dosya.txt"),
            &ScanOptions::default(),
            |_| {}
        )
        .is_err()
    );
}

#[test]
fn cloud_credentials_are_never_indexed() {
    let dir = tempfile::tempdir().unwrap();
    for n in ["golden-horse-firebase-adminsdk-abc.json", "gcp-key.json", "my-service-account.json", "aws_credentials.json", "app.jks", "normal.json"] {
        std::fs::write(dir.path().join(n), "{}").unwrap();
    }
    let mut names = Vec::new();
    dizin_scan::scan(dir.path(), &dizin_scan::ScanOptions::default(), |m| names.push(m.name)).unwrap();
    assert_eq!(names, vec!["normal.json"]);
}

#[test]
fn should_index_path_applies_all_layers() {
    use dizin_scan::should_index_path;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let extra = vec!["*.py".to_string(), "*.JS".to_string()];
    let ok = |rel: &str| should_index_path(root, &root.join(rel), &extra).unwrap();
    assert!(ok("Belgeler/rapor.pdf"));
    assert!(!ok("Belgeler/.gizli/rapor.pdf"), "gizli dizin");
    assert!(!ok("proje/vendor/x.pdf"), "varsayılan paket klasörü");
    assert!(!ok("proje/main.py"), "kullanıcı kalıbı");
    assert!(!ok("proje/app.js"), "kullanıcı kalıbı büyük/küçük harf duyarsız");
    assert!(!ok("proje/Foo.app/Contents/x.pdf"), "macOS paketi");
    assert!(!ok(".env"), "güvenlik listesi");
    assert!(!should_index_path(root, std::path::Path::new("/başka/yer/a.pdf"), &extra).unwrap(), "kök dışı");
}
