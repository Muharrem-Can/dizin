//! PDFium ile PDF çıkarma — gerçek kütüphaneyle uçtan uca. Kütüphane yoksa (temiz klon,
//! `scripts/fetch-pdfium.sh` çalıştırılmamış) testler atlanır; `extract` yine de hata döner, panik yapmaz.

use dizin_extract::{Kind, extract, pdfium};
use pdfium_render::prelude::*;
use std::path::Path;

/// Tek sayfalık A4 PDF üretir; başlık metadata'sı yok. `ttf` verilirse o TrueType font CID olarak
/// gömülür (Türkçe ş/ı/ğ için şart), yoksa yerleşik Helvetica (WinAnsi: ö/ü/ç var, ş/ı/ğ yok).
fn make_pdf(path: &Path, text: &str, ttf: Option<&Path>) {
    pdfium::with(|p| -> Result<(), PdfiumError> {
        let mut doc = p.create_new_pdf()?;
        let font = match ttf {
            Some(f) => doc.fonts_mut().load_true_type_from_file(f, true)?,
            None => doc.fonts_mut().helvetica(),
        };
        let mut page = doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4())?;
        let mut obj = PdfPageTextObject::new(&doc, text, font, PdfPoints::new(14.0))?;
        obj.translate(PdfPoints::new(72.0), PdfPoints::new(700.0))?;
        page.objects_mut().add_text_object(obj)?;
        doc.save_to_file(path)?;
        Ok(())
    })
    .expect("pdfium")
    .expect("pdf üretimi");
}

fn skip_without_pdfium() -> bool {
    if pdfium::available() {
        return false;
    }
    eprintln!("pdfium kütüphanesi yok, test atlandı (scripts/fetch-pdfium.sh)");
    true
}

/// (a) Metin çıkar, gerçek sayfa sayısı, needs_ocr=false, Türkçe karakterli dosya adı (NFC ve NFD).
/// Yerleşik Helvetica WinAnsi kodlu olduğundan metin Latin-1 harfleriyle sınırlı (ö/Ü/Ç).
#[test]
fn extracts_text_from_generated_pdf_with_turkish_filename() {
    if skip_without_pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let body = "Kira Sözlesmesi 2025 - Kiraci: Ünal Çelik";
    for name in ["Kira Sözleşmesi 2025.pdf", "Kira So\u{308}zles\u{327}mesi 2025 (NFD).pdf"] {
        let path = dir.path().join(name);
        make_pdf(&path, body, None);
        let e = extract(&path, 4000);
        assert_eq!(e.error, None, "{name}");
        assert_eq!(e.kind, Kind::Document);
        assert!(e.text.contains(body), "{name}: {:?}", e.text);
        assert_eq!(e.meta["page_count"], serde_json::json!(1));
        assert_eq!(e.meta["needs_ocr"], serde_json::json!(false));
        assert!(e.meta.get("needs_pdfium").is_none());
        assert_eq!(e.title.as_deref(), Some(body), "metadata Title yok → ilk satır");
    }
}

/// Gömülü TrueType (CID) fontla ş/ı/ğ/İ gidiş-dönüş — pdf-extract'in Faz 0'da bozduğu durum.
/// Sistem fontu bulunamazsa atlanır.
#[test]
fn turkish_glyphs_roundtrip_with_embedded_truetype() {
    if skip_without_pdfium() {
        return;
    }
    let candidates = [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
    ];
    let Some(ttf) = candidates.iter().map(Path::new).find(|p| p.is_file()) else {
        eprintln!("TrueType font bulunamadı, test atlandı");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sözleşme.pdf");
    let body = "Kira Sözleşmesi 2025 - Kiracı: Şahıs İğne Ğ";
    make_pdf(&path, body, Some(ttf));
    let e = extract(&path, 4000);
    assert_eq!(e.error, None);
    assert!(e.text.contains(body), "{:?}", e.text);
    assert_eq!(e.meta["needs_ocr"], serde_json::json!(false));
}

/// Metinsiz (boş sayfa) PDF → needs_ocr=true, hata yok.
#[test]
fn empty_page_marks_needs_ocr() {
    if skip_without_pdfium() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bos.pdf");
    pdfium::with(|p| -> Result<(), PdfiumError> {
        let mut doc = p.create_new_pdf()?;
        doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4())?;
        doc.pages_mut().create_page_at_end(PdfPagePaperSize::a4())?;
        doc.save_to_file(&path)
    })
    .unwrap()
    .unwrap();
    let e = extract(&path, 4000);
    assert_eq!(e.error, None);
    assert_eq!(e.meta["needs_ocr"], serde_json::json!(true));
    assert_eq!(e.meta["page_count"], serde_json::json!(2));
    assert!(e.text.trim().is_empty());
}

/// (b) Bozuk PDF (rastgele baytlar / kesik başlık) → `error` dolu, panik yok, needs_pdfium yok.
#[test]
fn corrupt_pdf_reports_error_without_panic() {
    let dir = tempfile::tempdir().unwrap();
    let mut junk = Vec::with_capacity(4096);
    let mut x: u32 = 0x9E37_79B9;
    for _ in 0..4096 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        junk.push((x & 0xff) as u8);
    }
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("rastgele.pdf", junk.clone()),
        ("kesik.pdf", b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog".to_vec()),
        ("bos.pdf", Vec::new()),
        ("stub.pdf", b"%PDF-1.4\n%%EOF\n".to_vec()),
    ];
    for (name, bytes) in cases {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let e = extract(&path, 4000);
        let err = e.error.as_deref().unwrap_or_else(|| panic!("{name}: hata bekleniyordu"));
        assert_ne!(err, "çıkarıcı panik yaptı", "{name}");
        assert!(e.text.is_empty(), "{name}");
        if pdfium::available() {
            assert!(err.starts_with("pdf açılamadı"), "{name}: {err}");
            assert!(e.meta.get("needs_pdfium").is_none(), "{name}");
        }
    }
}
