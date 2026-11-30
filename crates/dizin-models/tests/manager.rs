//! `ModelManager` senaryoları: profil tespiti, gerekli modeller, durum, `ensure_models` (yerel sunucu),
//! sidecar yapılandırması, PDFium yolu. Gerçek ağ isteyen `ensure_pdfium` `#[ignore]`.

mod common;

use common::{MockServer, random_bytes, sha256_hex};
use dizin_core::Profile;
use dizin_models::{LlamaServerSpec, Manifest, ModelManager, ModelSpec, ModelStatus, Role};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

fn spec(id: &str, role: Role, file: &str, url: &str, data: &[u8]) -> ModelSpec {
    ModelSpec {
        id: id.into(),
        role,
        file: file.into(),
        url: url.into(),
        sha256: sha256_hex(data),
        size: data.len() as u64,
        profiles: vec!["lite".into()],
        ctx_size: 2048,
        extra: BTreeMap::new(),
    }
}

fn manifest_with(models: Vec<ModelSpec>) -> Manifest {
    Manifest {
        schema: 1,
        llama_server: LlamaServerSpec { tag: "test".into(), base_url: "http://x/".into(), assets: BTreeMap::new() },
        pdfium: None,
        models,
    }
}

#[test]
fn detect_profile_honors_env() {
    // Ortam değişkeni süreç genelinde; testler paralel koştuğundan yalnızca bu test DIZIN_PROFILE'a dokunur.
    let mm = ModelManager::with_dirs(Manifest::embedded(), "/tmp/x".into(), "/tmp/y".into());
    unsafe { std::env::set_var("DIZIN_PROFILE", "ultralite") };
    let p = mm.detect_profile();
    unsafe { std::env::remove_var("DIZIN_PROFILE") };
    assert_eq!(p, Profile::Ultralite);

    unsafe { std::env::set_var("DIZIN_PROFILE", "saçma") };
    let p = mm.detect_profile();
    unsafe { std::env::remove_var("DIZIN_PROFILE") };
    // Tanınmayan değer → RAM'den tespit; hangi profil olursa olsun panik yok.
    let _ = p;
}

#[test]
fn required_models_per_profile() {
    let mm = ModelManager::with_dirs(Manifest::embedded(), "/tmp/x".into(), "/tmp/y".into());
    assert!(mm.required_models(Profile::Klasik).is_empty());
    let ids = |p: Profile| mm.required_models(p).into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(ids(Profile::Ultralite), ["embeddinggemma-300m", "qwen3.5-0.8b"]);
    assert_eq!(ids(Profile::Lite), ["embeddinggemma-300m", "qwen3.5-2b"]);
    assert_eq!(ids(Profile::Plus), ["embeddinggemma-300m", "qwen3.5-2b"]);
}

#[test]
fn status_reports_missing_in_empty_dir() {
    let dir = tempfile::tempdir().unwrap();
    let mm = ModelManager::with_dirs(Manifest::embedded(), dir.path().join("models"), dir.path().join("bin"));
    let st = mm.status(Profile::Lite).unwrap();
    assert_eq!(st.len(), 2);
    assert!(st.iter().all(|(_, s)| *s == ModelStatus::Missing));
    assert!(!mm.all_present(Profile::Lite));
    assert!(mm.all_present(Profile::Klasik), "Klasik model istemez");
}

#[tokio::test]
async fn ensure_models_downloads_missing_and_corrupt() {
    let emb = random_bytes(64 * 1024);
    let chat = random_bytes(96 * 1024);
    let srv = MockServer::start(vec![("/emb.gguf", emb.clone()), ("/chat.gguf", chat.clone())], true);
    let manifest = manifest_with(vec![
        spec("embeddinggemma-300m", Role::Embedding, "emb.gguf", &srv.url("/emb.gguf"), &emb),
        spec("qwen3.5-2b", Role::Chat, "chat.gguf", &srv.url("/chat.gguf"), &chat),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let models_dir = dir.path().join("models");
    let mm = ModelManager::with_dirs(manifest, models_dir.clone(), dir.path().join("bin"));

    // Chat dosyası bozuk (yanlış boyut) → silinip yeniden indirilmeli.
    std::fs::create_dir_all(&models_dir).unwrap();
    std::fs::write(models_dir.join("chat.gguf"), b"bozuk").unwrap();
    assert!(matches!(mm.status(Profile::Lite).unwrap()[1].1, ModelStatus::SizeMismatch { .. }));

    let ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let ids2 = ids.clone();
    mm.ensure_models(Profile::Lite, move |id, _p| ids2.lock().unwrap().push(id.to_string())).await.unwrap();

    assert!(mm.all_present(Profile::Lite));
    assert_eq!(std::fs::read(models_dir.join("emb.gguf")).unwrap(), emb);
    assert_eq!(std::fs::read(models_dir.join("chat.gguf")).unwrap(), chat);
    let ids = ids.lock().unwrap().clone();
    assert!(ids.contains(&"embeddinggemma-300m".to_string()));
    assert!(ids.contains(&"qwen3.5-2b".to_string()));
    // Sıralı: embedding'in tüm ilerlemesi chat'ten önce.
    let last_emb = ids.iter().rposition(|i| i == "embeddinggemma-300m").unwrap();
    let first_chat = ids.iter().position(|i| i == "qwen3.5-2b").unwrap();
    assert!(last_emb < first_chat);

    // İkinci çağrı ağa çıkmaz.
    let before = srv.requests().len();
    mm.ensure_models(Profile::Lite, |_, _| {}).await.unwrap();
    assert_eq!(srv.requests().len(), before);
}

#[tokio::test]
async fn ensure_models_klasik_is_noop() {
    let dir = tempfile::tempdir().unwrap();
    let mm = ModelManager::with_dirs(Manifest::embedded(), dir.path().join("models"), dir.path().join("bin"));
    mm.ensure_models(Profile::Klasik, |_, _| panic!("Klasik indirme yapmaz")).await.unwrap();
    assert!(!dir.path().join("models").exists());
}

#[test]
fn sidecar_config_for_profile() {
    let dir = tempfile::tempdir().unwrap();
    let bin_dir = dir.path().join("bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    let fake = bin_dir.join(dizin_models::sidecar_file_name());
    std::fs::write(&fake, b"#!/bin/sh\n").unwrap();
    let models_dir = dir.path().join("models");
    let mm = ModelManager::with_dirs(Manifest::embedded(), models_dir.clone(), bin_dir.clone());

    let cfg = mm.sidecar_config(Profile::Plus, Some(dir.path().join("llama.log"))).unwrap();
    let ids: Vec<_> = cfg.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["embeddinggemma-300m", "qwen3.5-2b"]);
    assert_eq!(cfg.presets_path, models_dir.join("presets.ini"));
    assert_eq!(cfg.models_dir, models_dir);
    assert_eq!(cfg.max_models, 2);
    assert_eq!(cfg.gpu_layers, 99);
    assert_eq!(cfg.log_path, Some(dir.path().join("llama.log")));
    // DIZIN_LLAMA_SERVER dış ortamdan gelebilir; gelmediyse bin_dir'deki sahte binary seçilmeli.
    if std::env::var_os("DIZIN_LLAMA_SERVER").is_none() {
        assert_eq!(cfg.binary, fake);
        assert_eq!(cfg.lib_dir, Some(bin_dir));
    }

    assert!(mm.sidecar_config(Profile::Klasik, None).is_err(), "Klasik sidecar istemez");
}

#[test]
fn pdfium_path_follows_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let mm = ModelManager::with_dirs(Manifest::embedded(), dir.path().join("models"), dir.path().join("bin"));
    let expected = Manifest::embedded().pdfium.unwrap().library[dizin_models::host_triple()].clone();
    assert_eq!(mm.pdfium_library_path(), dir.path().join("bin").join(expected));
    assert!(!mm.pdfium_available());
}

/// Gerçek ağ: `cargo test -p dizin-models -- --ignored`. `.tmp/mm-test/bin` altına indirir (≈3,5 MB).
#[tokio::test]
#[ignore = "gerçek ağ; elle çalıştırılır"]
async fn ensure_pdfium_downloads_real_library() {
    let bin_dir = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.tmp/mm-test/bin"));
    let _ = std::fs::remove_dir_all(&bin_dir);
    let mm = ModelManager::with_dirs(Manifest::embedded(), bin_dir.join("../models"), bin_dir.clone());
    let mut last = None;
    let lib = mm.ensure_pdfium(|p| last = Some(p)).await.unwrap();
    assert!(lib.is_file(), "{}", lib.display());
    assert!(mm.pdfium_available());
    let len = std::fs::metadata(&lib).unwrap().len();
    assert!(len > 1 << 20, "kütüphane çok küçük: {len}");
    let last = last.expect("ilerleme raporlanmalı");
    assert!(last.downloaded > 0);
    // Arşiv temizlenmiş olmalı.
    assert!(std::fs::read_dir(&bin_dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tgz")));
    // İkinci çağrı indirmez, aynı yolu döner.
    assert_eq!(mm.ensure_pdfium(|_| panic!("yeniden indirmemeli")).await.unwrap(), lib);
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("otool").arg("-L").arg(&lib).output().unwrap();
        let s = String::from_utf8_lossy(&out.stdout);
        println!("otool -L:\n{s}");
        assert!(out.status.success());
        assert!(s.contains("libpdfium.dylib"));
    }
}
