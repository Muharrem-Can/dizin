//! `download_file` senaryoları: tam indirme, `.part`'tan devam, yanlış SHA-256, canlı kilit.

mod common;

use common::{MockServer, random_bytes, sha256_hex};
use dizin_models::download::{Progress, download_file, lock_path, part_path};
use std::sync::{Arc, Mutex};

const SIZE: usize = 1 << 20;

#[tokio::test]
async fn full_download_verifies_sha256() {
    let content = random_bytes(SIZE);
    let sha = sha256_hex(&content);
    let srv = MockServer::start(vec![("/m.bin", content.clone())], true);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("sub").join("m.bin");

    let seen: Arc<Mutex<Vec<Progress>>> = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    download_file(&srv.url("/m.bin"), &dest, Some(&sha), Some(SIZE as u64), move |p| s2.lock().unwrap().push(p))
        .await
        .unwrap();

    assert_eq!(std::fs::read(&dest).unwrap(), content);
    assert!(!part_path(&dest).exists(), ".part kalmamalı");
    assert!(!lock_path(&dest).exists(), ".lock kalmamalı");
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty());
    let last = seen.last().unwrap();
    assert_eq!(last.downloaded, SIZE as u64);
    assert_eq!(last.total, Some(SIZE as u64));
    assert_eq!(srv.requests().len(), 1);
    assert!(srv.requests()[0].header("range").is_none());
}

#[tokio::test]
async fn resumes_partial_with_range() {
    let content = random_bytes(SIZE);
    let sha = sha256_hex(&content);
    let srv = MockServer::start(vec![("/m.bin", content.clone())], true);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("m.bin");
    let half = SIZE / 2 + 123;
    std::fs::write(part_path(&dest), &content[..half]).unwrap();

    let mut first: Option<Progress> = None;
    download_file(&srv.url("/m.bin"), &dest, Some(&sha), Some(SIZE as u64), |p| {
        first.get_or_insert(p);
    })
    .await
    .unwrap();

    assert_eq!(std::fs::read(&dest).unwrap(), content);
    assert!(!part_path(&dest).exists());
    let reqs = srv.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].header("range"), Some(format!("bytes={half}-").as_str()));
    // İlerleme mevcut kısımdan başlar.
    assert_eq!(first.unwrap().downloaded, half as u64);
}

#[tokio::test]
async fn restarts_when_server_ignores_range() {
    let content = random_bytes(SIZE);
    let sha = sha256_hex(&content);
    let srv = MockServer::start(vec![("/m.bin", content.clone())], false);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("m.bin");
    // Bozuk kısmi dosya: sunucu Range'i yok sayınca baştan yazılmalı, eski bayt kalmamalı.
    std::fs::write(part_path(&dest), vec![0xAB; SIZE / 3]).unwrap();

    download_file(&srv.url("/m.bin"), &dest, Some(&sha), Some(SIZE as u64), |_| {}).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), content);
    assert!(srv.requests()[0].header("range").is_some());
}

#[tokio::test]
async fn wrong_sha256_fails_and_removes_part() {
    let content = random_bytes(SIZE);
    let srv = MockServer::start(vec![("/m.bin", content)], true);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("m.bin");
    let bad = "0".repeat(64);

    let err = download_file(&srv.url("/m.bin"), &dest, Some(&bad), Some(SIZE as u64), |_| {}).await.unwrap_err();
    assert!(format!("{err:#}").contains("SHA-256"), "{err:#}");
    assert!(!dest.exists());
    assert!(!part_path(&dest).exists(), ".part silinmeli");
    assert!(!lock_path(&dest).exists());
}

#[tokio::test]
async fn wrong_size_fails() {
    let content = random_bytes(SIZE);
    let sha = sha256_hex(&content);
    let srv = MockServer::start(vec![("/m.bin", content)], true);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("m.bin");

    let err = download_file(&srv.url("/m.bin"), &dest, Some(&sha), Some(SIZE as u64 + 1), |_| {}).await.unwrap_err();
    assert!(format!("{err:#}").contains("boyut"), "{err:#}");
    assert!(!dest.exists());
}

#[tokio::test]
async fn live_lock_blocks_download() {
    let content = random_bytes(1024);
    let srv = MockServer::start(vec![("/m.bin", content)], true);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("m.bin");
    let lock = lock_path(&dest);
    std::fs::write(&lock, std::process::id().to_string()).unwrap();

    let err = download_file(&srv.url("/m.bin"), &dest, None, None, |_| {}).await.unwrap_err();
    assert!(format!("{err:#}").contains("başka bir indirme"), "{err:#}");
    assert!(lock.exists(), "canlı kilit silinmemeli");
    assert!(srv.requests().is_empty(), "ağa çıkılmamalı");
    assert!(!dest.exists());
}

#[tokio::test]
async fn stale_lock_is_cleaned() {
    let content = random_bytes(1024);
    let sha = sha256_hex(&content);
    let srv = MockServer::start(vec![("/m.bin", content.clone())], true);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("m.bin");
    // Var olmayan bir PID (üst sınırın hemen altı; canlı olma ihtimali yok denecek kadar az).
    std::fs::write(lock_path(&dest), "4194303").unwrap();

    download_file(&srv.url("/m.bin"), &dest, Some(&sha), None, |_| {}).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), content);
    assert!(!lock_path(&dest).exists());
}

#[tokio::test]
async fn http_404_is_error() {
    let srv = MockServer::start(vec![], true);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("m.bin");
    // 3 deneme × 2 sn bekleme yerine kısa tutmak için: hata mesajı yeterli, süreye bakılmaz.
    let err = download_file(&srv.url("/yok.bin"), &dest, None, None, |_| {}).await.unwrap_err();
    assert!(format!("{err:#}").contains("404"), "{err:#}");
    assert!(!dest.exists());
}
