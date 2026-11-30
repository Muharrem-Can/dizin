//! İçerik çıkarma (spec §8 [2]) — Faz 0 asgari sürüm; PDF tarafı Faz 1'de PDFium'a geçti.
//! Her çağrı ayrı bir iş parçacığında, panik yakalamalı ve 10 sn zaman aşımlı çalışır;
//! bozuk tek bir dosya pipeline'ı kilitleyemez.

pub mod ocr;
pub mod pdfium;

use anyhow::{Context, Result};
use dizin_core::text::truncate_chars;
use pdfium_render::prelude::PdfDocumentMetadataTagType;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Document,
    Image,
    Video,
    Audio,
    Code,
    Archive,
    Installer,
    Other,
}

pub fn kind_of(ext: Option<&str>) -> Kind {
    match ext.map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("pdf" | "docx" | "doc" | "pptx" | "ppt" | "xlsx" | "xls" | "csv" | "tsv" | "txt" | "md" | "rtf" | "odt" | "udf" | "json" | "xml" | "html") => Kind::Document,
        Some("png" | "jpg" | "jpeg" | "heic" | "webp" | "gif" | "bmp" | "tiff" | "tif" | "svg") => Kind::Image,
        Some("mp4" | "mov" | "mkv" | "avi" | "webm") => Kind::Video,
        Some("mp3" | "wav" | "m4a" | "flac" | "aac" | "ogg") => Kind::Audio,
        Some("rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "swift" | "c" | "h" | "cpp" | "cs" | "rb" | "php" | "sh" | "sql" | "toml" | "yaml" | "yml") => Kind::Code,
        Some("zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz") => Kind::Archive,
        Some("dmg" | "pkg" | "exe" | "msi" | "deb" | "rpm" | "appimage" | "apk") => Kind::Installer,
        _ => Kind::Other,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Extracted {
    pub kind: Kind,
    pub title: Option<String>,
    pub text: String,
    pub meta: Value,
    pub error: Option<String>,
    pub elapsed_ms: u128,
}

pub const TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_FILE_BYTES: u64 = 40 * 1024 * 1024;

/// Asla panik etmez; hata `error` alanına yazılır. İndeks alıntısı: PDF'te ilk 5 sayfa (+ orta), 10 sn.
pub fn extract(path: &Path, max_chars: usize) -> Extracted {
    extract_with(path, max_chars, false)
}

/// Uzun okuma (sohbet özeti / belge sorusu): PDF'te sayfalar sırayla `max_chars` dolana kadar, 60 sn zaman aşımı.
pub fn extract_long(path: &Path, max_chars: usize) -> Extracted {
    extract_with(path, max_chars, true)
}

fn extract_with(path: &Path, max_chars: usize, all_pages: bool) -> Extracted {
    let start = Instant::now();
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
    let kind = kind_of(ext.as_deref());
    let mut out = Extracted { kind, title: None, text: String::new(), meta: json!({}), error: None, elapsed_ms: 0 };

    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_FILE_BYTES && matches!(kind, Kind::Document) {
        out.error = Some(format!("dosya çok büyük ({} MB), atlandı", size / (1024 * 1024)));
        out.elapsed_ms = start.elapsed().as_millis();
        return out;
    }

    let (tx, rx) = mpsc::sync_channel(1);
    let p = path.to_path_buf();
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(|| extract_inner(&p, ext.as_deref(), max_chars, all_pages));
        let _ = tx.send(r);
    });

    // Görselde OCR: ısınma dahil ilk yanıt uzun sürebilir
    let timeout = if matches!(kind, Kind::Image) && ocr::enabled() && ocr::available() { ocr::OCR_TIMEOUT + Duration::from_secs(5) } else if all_pages { Duration::from_secs(60) } else { TIMEOUT };
    match rx.recv_timeout(timeout) {
        Ok(Ok(Ok((title, text, meta)))) => {
            out.title = title;
            out.text = text;
            out.meta = meta;
        }
        Ok(Ok(Err(e))) => fail(&mut out, e),
        Ok(Err(_)) => out.error = Some("çıkarıcı panik yaptı".into()),
        Err(_) => out.error = Some(format!("zaman aşımı ({} sn)", timeout.as_secs())),
    }
    out.elapsed_ms = start.elapsed().as_millis();
    out
}

type Inner = Result<(Option<String>, String, Value)>;

/// Çıkarıcı hatasını sonuca yazar. PDFium eksikse meta'ya `needs_pdfium: true` eklenir; böylece
/// UI/CLI kütüphane inince yeniden denenecek dosyaları ayırt edebilir.
fn fail(out: &mut Extracted, e: anyhow::Error) {
    if e.downcast_ref::<pdfium::PdfiumMissing>().is_some() {
        out.meta = json!({ "needs_pdfium": true });
    }
    out.error = Some(format!("{e:#}"));
}

fn extract_inner(path: &Path, ext: Option<&str>, max_chars: usize, all_pages: bool) -> Inner {
    match ext {
        Some("pdf") => extract_pdf(path, max_chars, all_pages),
        Some("docx") => extract_docx(path, max_chars),
        Some("pptx") => extract_pptx(path, max_chars),
        Some("xlsx" | "xlsm" | "xls" | "ods") => extract_xlsx(path, max_chars.min(2000)),
        Some("txt" | "md" | "csv" | "tsv" | "json" | "xml" | "html" | "sql" | "rtf" | "udf" | "yaml" | "yml" | "toml" | "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "swift" | "c" | "h" | "cpp" | "cs" | "rb" | "php" | "sh") => extract_text(path, max_chars),
        Some("jpg" | "jpeg" | "heic" | "heif" | "tiff" | "tif" | "png" | "webp" | "gif" | "bmp") => extract_image(path, ext.unwrap_or(""), max_chars),
        _ => Ok((None, String::new(), json!({}))),
    }
}

fn first_line_title(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|l| l.chars().count() >= 4).map(|l| truncate_chars(l, 100).to_string())
}

/// Okunacak sayfa indeksleri: ilk 5 sayfa; belge 6 sayfadan uzunsa orta sayfa da eklenir.
fn pdf_page_selection(page_count: i32) -> Vec<i32> {
    let mut pages: Vec<i32> = (0..page_count.min(5)).collect();
    if page_count > 6 {
        let mid = page_count / 2;
        if !pages.contains(&mid) {
            pages.push(mid);
        }
    }
    pages
}

/// PDFium açma hatasını tek satırlık Türkçe mesaja çevirir (`PdfiumError`'ın Display'i çok satırlı Debug basar).
fn pdf_open_error(e: pdfium_render::prelude::PdfiumError) -> anyhow::Error {
    use pdfium_render::prelude::{PdfiumError, PdfiumInternalError};
    let why = match &e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::FormatError) => "geçersiz PDF biçimi".to_string(),
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => "şifreli PDF (parola gerekli)".to_string(),
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::SecurityError) => "güvenlik kısıtlı PDF".to_string(),
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::FileError) => "dosya okunamadı".to_string(),
        PdfiumError::IoError(io) => io.to_string(),
        other => format!("{other:?}"),
    };
    anyhow::anyhow!("pdf açılamadı: {why}")
}

/// PDFium ile ilk 5 sayfa + orta sayfa (spec §8 [2]). Sayfa metinleri form feed (`\u{c}`) ile ayrılır.
/// Başlık: belge metadata `Title`, boşsa ilk anlamlı satır. Metin yoksa `needs_ocr` (taranmış PDF).
/// Şifreli/bozuk PDF anyhow hatası; kütüphane yoksa `PdfiumMissing` (sarmalayıcı `needs_pdfium` yazar).
fn extract_pdf(path: &Path, max_chars: usize, all_pages: bool) -> Inner {
    let (title, pages, page_count) = pdfium::with(|pdfium| -> Result<(Option<String>, Vec<String>, i32)> {
        let doc = pdfium.load_pdf_from_file(path, None).map_err(pdf_open_error)?;
        let page_count = doc.pages().len();
        let mut pages = Vec::new();
        let selection: Vec<i32> = if all_pages { (0..page_count).collect() } else { pdf_page_selection(page_count) };
        let mut chars = 0usize;
        for idx in selection {
            let page = doc.pages().get(idx).with_context(|| format!("sayfa {idx}"))?;
            let text = page.text().with_context(|| format!("sayfa {idx} metni"))?.all();
            let sq = squeeze(&text);
            chars += sq.chars().count();
            pages.push(sq);
            if all_pages && chars >= max_chars {
                break;
            }
        }
        let title = doc
            .metadata()
            .get(PdfDocumentMetadataTagType::Title)
            .map(|t| t.value().trim().to_string())
            .filter(|t| !t.is_empty());
        Ok((title, pages, page_count))
    })??;
    let text = pages.join("\u{c}");
    let needs_ocr = text.trim().is_empty();
    let title = title.or_else(|| first_line_title(&text));
    Ok((title, truncate_chars(&text, max_chars).to_string(), json!({ "page_count": page_count, "needs_ocr": needs_ocr })))
}

fn extract_text(path: &Path, max_chars: usize) -> Inner {
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; max_chars * 4];
    let n = f.read(&mut buf)?;
    buf.truncate(n);
    let s = String::from_utf8_lossy(&buf);
    let s = squeeze(&s);
    Ok((first_line_title(&s), truncate_chars(&s, max_chars).to_string(), json!({})))
}

fn xml_text(xml: &str, tag_suffix: &str, para_tag: &str) -> String {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = String::new();
    let mut in_t = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name();
                let n = String::from_utf8_lossy(name.as_ref()).to_string();
                in_t = n.ends_with(tag_suffix);
            }
            Ok(Event::End(e)) => {
                let name = e.name();
                let n = String::from_utf8_lossy(name.as_ref()).to_string();
                if n.ends_with(para_tag) {
                    out.push('\n');
                }
                in_t = false;
            }
            Ok(Event::Text(t)) if in_t => {
                if let Ok(s) = t.unescape() {
                    out.push_str(&s);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn zip_entry(archive: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<String> {
    let mut e = archive.by_name(name)?;
    let mut s = String::new();
    e.read_to_string(&mut s)?;
    Ok(s)
}

fn extract_docx(path: &Path, max_chars: usize) -> Inner {
    let f = std::fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(f)?;
    let body = zip_entry(&mut archive, "word/document.xml").context("word/document.xml")?;
    let text = squeeze(&xml_text(&body, ":t", ":p"));
    let title = zip_entry(&mut archive, "docProps/core.xml")
        .ok()
        .and_then(|core| {
            let t = xml_text(&core, "dc:title", "\u{0}");
            let t = t.trim().to_string();
            (!t.is_empty()).then_some(t)
        })
        .or_else(|| first_line_title(&text));
    Ok((title, truncate_chars(&text, max_chars).to_string(), json!({})))
}

fn extract_pptx(path: &Path, max_chars: usize) -> Inner {
    let f = std::fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(f)?;
    let mut slides: Vec<(usize, String)> = (0..archive.len())
        .filter_map(|i| {
            let n = archive.by_index(i).ok()?.name().to_string();
            let num = n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse::<usize>().ok()?;
            Some((num, n))
        })
        .collect();
    slides.sort();
    let mut text = String::new();
    for (_, name) in slides.iter().take(20) {
        if let Ok(xml) = zip_entry(&mut archive, name) {
            text.push_str(&xml_text(&xml, "a:t", "a:p"));
            text.push('\n');
        }
    }
    let text = squeeze(&text);
    Ok((first_line_title(&text), truncate_chars(&text, max_chars).to_string(), json!({ "slide_count": slides.len() })))
}

fn extract_xlsx(path: &Path, max_chars: usize) -> Inner {
    use calamine::{Data, Reader};
    let mut wb = calamine::open_workbook_auto(path).context("xlsx açılamadı")?;
    let names: Vec<String> = wb.sheet_names().to_vec();
    let mut text = String::new();
    for name in names.iter().take(5) {
        text.push_str(&format!("[{name}]\n"));
        if let Ok(range) = wb.worksheet_range(name) {
            for row in range.rows().take(20) {
                let cells: Vec<String> = row
                    .iter()
                    .filter_map(|c| match c {
                        Data::Empty => None,
                        other => Some(other.to_string()),
                    })
                    .collect();
                if !cells.is_empty() {
                    text.push_str(&cells.join(" | "));
                    text.push('\n');
                }
            }
        }
    }
    Ok((names.first().cloned(), truncate_chars(&text, max_chars).to_string(), json!({ "sheets": names })))
}

fn extract_image(path: &Path, ext: &str, max_chars: usize) -> Inner {
    let f = std::fs::File::open(path)?;
    let mut r = std::io::BufReader::new(f);
    let mut meta = serde_json::Map::new();
    if let Ok(exif) = exif::Reader::new().read_from_container(&mut r) {
        use exif::{In, Tag};
        let get = |tag: Tag| exif.get_field(tag, In::PRIMARY).map(|f| f.display_value().with_unit(&exif).to_string());
        if let Some(v) = get(Tag::DateTimeOriginal) {
            meta.insert("date_taken".into(), Value::String(v));
        }
        if let Some(v) = get(Tag::Make) {
            meta.insert("camera_make".into(), Value::String(v.trim_matches('"').to_string()));
        }
        if let Some(v) = get(Tag::Model) {
            meta.insert("camera_model".into(), Value::String(v.trim_matches('"').to_string()));
        }
        if let Some(v) = get(Tag::PixelXDimension) {
            meta.insert("width".into(), Value::String(v));
        }
        if let Some(v) = get(Tag::PixelYDimension) {
            meta.insert("height".into(), Value::String(v));
        }
        meta.insert("has_gps".into(), Value::Bool(exif.get_field(Tag::GPSLatitude, In::PRIMARY).is_some()));
    }
    let has_camera = meta.contains_key("camera_make") || meta.contains_key("camera_model");
    meta.insert("has_camera_exif".into(), Value::Bool(has_camera));
    // OCR (macOS Apple Vision): yazı varsa alıntı olur; başarısızlık EXIF sonucunu bozmaz
    let mut text = String::new();
    let mut title = None;
    if ocr::OCR_EXTS.contains(&ext) {
        match ocr::recognize(path) {
            Ok(Some(r)) => {
                meta.insert("ocr".into(), Value::Bool(true));
                meta.insert("ocr_lines".into(), Value::from(r.lines as u64));
                meta.insert("ocr_ms".into(), Value::from(r.ms));
                if r.lines > 0 {
                    text = truncate_chars(&r.text, max_chars).to_string();
                    title = first_line_title(&text);
                }
            }
            Ok(None) => {}
            Err(e) => {
                meta.insert("ocr_error".into(), Value::String(format!("{e:#}")));
            }
        }
    }
    Ok((title, text, Value::Object(meta)))
}

/// Fazla boşlukları sadeleştirir, satır yapısını korur.
fn squeeze(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_blank = false;
    for line in s.lines() {
        let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            if !last_blank {
                out.push('\n');
            }
            last_blank = true;
        } else {
            out.push_str(&l);
            out.push('\n');
            last_blank = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_mapping() {
        assert_eq!(kind_of(Some("PDF")), Kind::Document);
        assert_eq!(kind_of(Some("dmg")), Kind::Installer);
        assert_eq!(kind_of(None), Kind::Other);
    }

    #[test]
    fn missing_file_reports_error_not_panic() {
        let e = extract(Path::new("/nonexistent/x.pdf"), 100);
        assert!(e.error.is_some());
    }

    #[test]
    fn page_selection_first_five_plus_middle() {
        assert_eq!(pdf_page_selection(0), Vec::<i32>::new());
        assert_eq!(pdf_page_selection(3), vec![0, 1, 2]);
        assert_eq!(pdf_page_selection(6), vec![0, 1, 2, 3, 4]);
        assert_eq!(pdf_page_selection(7), vec![0, 1, 2, 3, 4]); // orta (3) zaten ilk 5'te
        assert_eq!(pdf_page_selection(48), vec![0, 1, 2, 3, 4, 24]);
    }

    /// (c) Kütüphane yokken: hata metni sabit, meta `needs_pdfium: true`, panik yok.
    /// PDFium süreç-global bağlandığından "yok" senaryosu sarmalayıcı düzeyinde doğrudan test edilir.
    #[test]
    fn missing_pdfium_marks_needs_pdfium() {
        let mut out = Extracted { kind: Kind::Document, title: None, text: String::new(), meta: json!({}), error: None, elapsed_ms: 0 };
        fail(&mut out, pdfium::PdfiumMissing.into());
        assert_eq!(out.error.as_deref(), Some("pdfium kütüphanesi yok (DIZIN_PDFIUM_DIR)"));
        assert_eq!(out.meta["needs_pdfium"], json!(true));
        assert!(out.text.is_empty());

        // Diğer hatalar işareti taşımaz.
        let mut other = Extracted { kind: Kind::Document, title: None, text: String::new(), meta: json!({}), error: None, elapsed_ms: 0 };
        fail(&mut other, anyhow::anyhow!("pdf açılamadı: format"));
        assert!(other.meta.get("needs_pdfium").is_none());
        assert!(other.error.unwrap().contains("format"));
    }
}
