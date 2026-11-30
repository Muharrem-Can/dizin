//! `watch` entegrasyon testleri: gerçek dosya sistemi olayları.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dizin_scan::watch;

fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Callback gruplarında `wanted` dosyası görülene kadar (en fazla `timeout`) bekler; bildirilen yolu döndürür.
fn wait_for(
    rx: &mpsc::Receiver<Vec<PathBuf>>,
    wanted: &Path,
    timeout: Duration,
) -> Option<PathBuf> {
    let deadline = Instant::now() + timeout;
    let wanted = canon(wanted);
    loop {
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        let paths = rx.recv_timeout(deadline - now).ok()?;
        assert!(!paths.is_empty(), "boş liste verilmemeli");
        assert!(
            paths.iter().all(|p| p.is_absolute()),
            "yollar mutlak olmalı: {paths:?}"
        );
        if let Some(p) = paths.into_iter().find(|p| canon(p) == wanted) {
            return Some(p);
        }
    }
}

#[test]
fn created_file_is_reported_then_watch_stops_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let handle = watch(&[dir.path().to_path_buf()], 100, move |paths| {
        let _ = tx.send(paths);
    })
    .expect("izleme başlatılamadı");
    assert_eq!(handle.roots().len(), 1);
    assert!(handle.roots()[0].is_absolute());

    // FSEvents akışının kurulması için kısa bir pay.
    std::thread::sleep(Duration::from_millis(300));
    let file = dir.path().join("yeni.txt");
    std::fs::write(&file, b"merhaba").unwrap();
    let reported = wait_for(&rx, &file, Duration::from_secs(5))
        .expect("oluşturulan dosya 5 sn içinde bildirilmedi");
    assert!(
        reported.starts_with(dir.path()),
        "yol verilen kök biçimiyle başlamalı: {} / {}",
        reported.display(),
        dir.path().display()
    );

    drop(handle);

    // Drop sonrası yeni olay gelmemeli.
    std::fs::write(dir.path().join("sonra.txt"), b"x").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let late: Vec<PathBuf> = rx.try_iter().flatten().collect();
    assert!(
        late.iter().all(|p| !p.ends_with("sonra.txt")),
        "izleme durduktan sonra olay geldi: {late:?}"
    );
}

#[test]
fn reported_paths_are_nfc() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let _handle = watch(&[dir.path().to_path_buf()], 100, move |paths| {
        let _ = tx.send(paths);
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));

    let nfd = dir.path().join("Bilirkis\u{327}ilik.pdf");
    std::fs::write(&nfd, b"pdf").unwrap();
    let reported =
        wait_for(&rx, &nfd, Duration::from_secs(5)).expect("NFD adlı dosya bildirilmedi");
    assert_eq!(
        reported.file_name().unwrap().to_string_lossy(),
        "Bilirkişilik.pdf"
    );
}
