//! Gerçek PDF'lerle PDFium çıkarımını dener; dosya başına karakter sayısı, süre ve hata basar (TSV).
//! Kullanım: cargo run -p dizin-extract --example pdf_check -- <pdf>...
//! İçerik yazdırılmaz (kişisel dosyalar); yalnızca sayılar.

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    eprintln!("pdfium: available={} path={:?}", dizin_extract::pdfium::available(), dizin_extract::pdfium::library_path());
    println!("dosya\tkarakter\tms\tsayfa\tneeds_ocr\thata");
    for a in &args {
        let path = Path::new(a);
        let e = dizin_extract::extract(path, 4000);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        println!(
            "{name}\t{}\t{}\t{}\t{}\t{}",
            e.text.chars().count(),
            e.elapsed_ms,
            e.meta.get("page_count").map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            e.meta.get("needs_ocr").map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            e.error.as_deref().unwrap_or("-"),
        );
    }
}
