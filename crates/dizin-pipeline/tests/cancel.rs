//! İptal bayrağı: yarım tarama commit edilir ama "silindi" işaretlemez; çıkarma kuyruğu kiraları geri bırakılır.

use dizin_index::Index;
use dizin_pipeline::{Cancel, drain_extract_queue, scan_into_index, was_cancelled};
use dizin_scan::ScanOptions;
use std::fs;

fn tree() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for (name, body) in [("a.txt", "merhaba dünya"), ("b.md", "# not"), ("sub/c.txt", "üçüncü dosya")] {
        let p = d.path().join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }
    d
}

#[test]
fn cancelled_scan_keeps_partial_work_and_rescans_cleanly() {
    let dir = tree();
    let db = tempfile::tempdir().unwrap();
    let idx = Index::open(&db.path().join("i.db")).unwrap();
    let root = dir.path();

    // Tam tarama → 3 dosya
    let c = Cancel::new();
    let rep = scan_into_index(&idx, root, &ScanOptions::default(), &c).unwrap();
    assert_eq!(rep.inserted, 3);

    // Önceden kalkmış bayrakla tarama: iptal hatası, dosyalar 'silindi' olmamalı (yarım tarama)
    c.cancel();
    let err = scan_into_index(&idx, root, &ScanOptions::default(), &c).unwrap_err();
    assert!(was_cancelled(&err), "{err:#}");
    let stats = idx.stats().unwrap();
    assert_eq!(stats.files_total, 3, "iptal edilen tarama dosyaları silinmiş saymamalı");

    // Bayrak sıfırlanınca transaction açık kalmamış olmalı: yeniden tarama çalışır
    c.reset();
    let rep = scan_into_index(&idx, root, &ScanOptions::default(), &c).unwrap();
    assert_eq!(rep.inserted + rep.unchanged + rep.changed, 3);
    assert_eq!(rep.deleted, 0);
}

#[tokio::test]
async fn cancelled_extract_leaves_queue_intact() {
    let dir = tree();
    let db = tempfile::tempdir().unwrap();
    let idx = Index::open(&db.path().join("i.db")).unwrap();
    let c = Cancel::new();
    scan_into_index(&idx, dir.path(), &ScanOptions::default(), &c).unwrap();
    let pending = idx.pending_jobs("extract").unwrap();
    assert!(pending > 0, "tarama çıkarma işi kuyruklamalı");

    c.cancel();
    let err = drain_extract_queue(&idx, 2, &c, |_, _, _| {}).await.unwrap_err();
    assert!(was_cancelled(&err));
    assert_eq!(idx.pending_jobs("extract").unwrap(), pending, "iptal işleri düşürmemeli");

    c.reset();
    let (done, errors, _) = drain_extract_queue(&idx, 2, &c, |_, _, _| {}).await.unwrap();
    assert_eq!(done + errors, pending as usize);
    assert_eq!(idx.pending_jobs("extract").unwrap(), 0);
}
