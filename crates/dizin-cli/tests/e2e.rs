//! Uçtan uca: `dizin index` → `dizin search` (FTS5 + kural filtreleri), gerçek binary ile.

use assert_cmd::Command;
use std::fs;
use std::path::Path;

fn dizin(db: &Path) -> Command {
    let mut c = Command::cargo_bin("dizin").unwrap();
    c.env("DIZIN_DB", db).env_remove("DIZIN_MODELS_DIR");
    c
}

fn make_tree(root: &Path) {
    fs::create_dir_all(root.join("Belgeler")).unwrap();
    fs::create_dir_all(root.join("node_modules/x")).unwrap();
    fs::write(root.join("Belgeler/Kira Sözleşmesi 2025.txt"), "KİRA SÖZLEŞMESİ\nTaraflar arasında aylık kira bedeli 25.000 TL olarak belirlenmiştir. Ilık bir gün.").unwrap();
    fs::write(root.join("Belgeler/Fatura_2026-08.txt"), "e-ARŞİV FATURA\nFatura No: ABC2026000123 Toplam 1.250,00 TL").unwrap();
    // NFD ad (macOS taklidi)
    fs::write(root.join("Bilirkis\u{327}ilik u\u{308}cret tarifesi.md"), "# Bilirkişilik Asgari Ücret Tarifesi\n2026 yılı için geçerli tarife.").unwrap();
    fs::write(root.join("notlar.json"), "{\"a\":1}").unwrap();
    fs::write(root.join("node_modules/x/index.js"), "// gizli").unwrap();
    fs::write(root.join(".env"), "SECRET=1").unwrap();
    fs::write(root.join("resim.png"), [0u8; 64]).unwrap();
}

#[test]
fn index_then_search_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Klasör");
    make_tree(&root);
    let db = dir.path().join("index.db");

    let out = dizin(&db).args(["index"]).arg(&root).output().unwrap();
    assert!(out.status.success(), "index: {}", String::from_utf8_lossy(&out.stderr));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("5 dosya") || err.contains("dosya · 5 yeni"), "beklenen 5 dosya (node_modules ve .env hariç): {err}");

    // ASCII yazım + Türkçe katlama, snippet orijinal
    let out = dizin(&db).args(["search", "sozlesme", "--json"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let hits = v["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "{v}");
    assert_eq!(hits[0]["file"]["name"], "Kira Sözleşmesi 2025.txt");
    assert!(hits[0]["snippet"].as_str().unwrap_or("").contains("SÖZLEŞMESİ") || hits[0]["snippet"].as_str().unwrap_or("").contains("kira"));

    // Noktasız ı: "ilik" → "Ilık"
    let out = dizin(&db).args(["search", "ilik", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["hits"].as_array().unwrap().len(), 1);

    // NFD ad NFC olarak bulunur
    let out = dizin(&db).args(["search", "bilirkişilik", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["hits"][0]["file"]["name"], "Bilirkişilik ücret tarifesi.md");

    // Kural filtresi: "txt" uzantı çipi + kalan metin
    let out = dizin(&db).args(["search", "fatura txt dosyaları", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["text"], "fatura");
    assert_eq!(v["hits"][0]["file"]["name"], "Fatura_2026-08.txt");
    // Çipler
    let chips = v["chips"].as_array().unwrap();
    assert!(chips.iter().any(|c| c["kind"] == "ext"));

    // Gizli/ignore dosyalar aranamaz
    let out = dizin(&db).args(["search", "gizli", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["hits"].as_array().unwrap().len(), 0);

    // Silme → yeniden index → arama boş
    fs::remove_file(root.join("Belgeler/Fatura_2026-08.txt")).unwrap();
    dizin(&db).args(["index", "--no-extract"]).arg(&root).assert().success();
    let out = dizin(&db).args(["search", "fatura", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["hits"].as_array().unwrap().len(), 0, "{v}");

    // stats çalışır
    dizin(&db).args(["stats"]).assert().success();
}
