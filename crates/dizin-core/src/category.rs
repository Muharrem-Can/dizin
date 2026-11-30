//! Dosya kategorileri ve kural motoru.
//! Kural motoru yüksek güvenle çözülebilen dosyaları LLM'e hiç göndermez (spec §6.4a).

use crate::text::tr_fold;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Category {
    #[serde(rename = "sözleşme")]
    Sozlesme,
    /// Talimat, yönetmelik, tebliğ, kural kitabı (v0.2)
    #[serde(rename = "mevzuat_talimat")]
    MevzuatTalimat,
    /// Dilekçe, itiraz, ihbarname, resmi yazışma, e-posta metni (v0.2)
    #[serde(rename = "dilekçe_yazışma")]
    DilekceYazisma,
    #[serde(rename = "fatura_dekont")]
    FaturaDekont,
    #[serde(rename = "kimlik_resmi_belge")]
    KimlikResmiBelge,
    #[serde(rename = "rapor")]
    Rapor,
    /// Kurulum/kullanım rehberi, kılavuz (v0.2)
    #[serde(rename = "rehber_kılavuz")]
    RehberKilavuz,
    #[serde(rename = "sunum")]
    Sunum,
    #[serde(rename = "tablo_veri")]
    TabloVeri,
    #[serde(rename = "kaynak_kod")]
    KaynakKod,
    #[serde(rename = "tasarım")]
    Tasarim,
    #[serde(rename = "fotoğraf")]
    Fotograf,
    /// Kamera fotoğrafı olmayan resim: AI üretimi, web görseli, logo, tarama. (Spec v0.1 listesine Faz 0'da eklendi.)
    #[serde(rename = "görsel")]
    Gorsel,
    #[serde(rename = "ekran_görüntüsü")]
    EkranGoruntusu,
    #[serde(rename = "kurulum_dosyası")]
    KurulumDosyasi,
    #[serde(rename = "arşiv")]
    Arsiv,
    #[serde(rename = "medya")]
    Medya,
    #[serde(rename = "not_taslak")]
    NotTaslak,
    #[serde(rename = "diğer")]
    Diger,
}

impl Category {
    pub const ALL: [Category; 19] = [
        Category::Sozlesme,
        Category::MevzuatTalimat,
        Category::DilekceYazisma,
        Category::FaturaDekont,
        Category::KimlikResmiBelge,
        Category::Rapor,
        Category::RehberKilavuz,
        Category::Sunum,
        Category::TabloVeri,
        Category::KaynakKod,
        Category::Tasarim,
        Category::Fotograf,
        Category::Gorsel,
        Category::EkranGoruntusu,
        Category::KurulumDosyasi,
        Category::Arsiv,
        Category::Medya,
        Category::NotTaslak,
        Category::Diger,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Category::Sozlesme => "sözleşme",
            Category::MevzuatTalimat => "mevzuat_talimat",
            Category::DilekceYazisma => "dilekçe_yazışma",
            Category::FaturaDekont => "fatura_dekont",
            Category::KimlikResmiBelge => "kimlik_resmi_belge",
            Category::Rapor => "rapor",
            Category::RehberKilavuz => "rehber_kılavuz",
            Category::Sunum => "sunum",
            Category::TabloVeri => "tablo_veri",
            Category::KaynakKod => "kaynak_kod",
            Category::Tasarim => "tasarım",
            Category::Fotograf => "fotoğraf",
            Category::Gorsel => "görsel",
            Category::EkranGoruntusu => "ekran_görüntüsü",
            Category::KurulumDosyasi => "kurulum_dosyası",
            Category::Arsiv => "arşiv",
            Category::Medya => "medya",
            Category::NotTaslak => "not_taslak",
            Category::Diger => "diğer",
        }
    }

    /// Kullanıcıya gösterilen çoğul Türkçe ad (şablon küme adı, UI rozeti).
    pub fn display_name(self) -> &'static str {
        match self {
            Category::Sozlesme => "Sözleşmeler",
            Category::MevzuatTalimat => "Mevzuat ve Talimatlar",
            Category::DilekceYazisma => "Dilekçe ve Yazışmalar",
            Category::FaturaDekont => "Fatura ve Dekontlar",
            Category::KimlikResmiBelge => "Kimlik ve Resmi Belgeler",
            Category::Rapor => "Raporlar",
            Category::RehberKilavuz => "Rehber ve Kılavuzlar",
            Category::Sunum => "Sunumlar",
            Category::TabloVeri => "Tablo ve Veriler",
            Category::KaynakKod => "Kaynak Kod",
            Category::Tasarim => "Tasarım Dosyaları",
            Category::Fotograf => "Fotoğraflar",
            Category::Gorsel => "Görseller",
            Category::EkranGoruntusu => "Ekran Görüntüleri",
            Category::KurulumDosyasi => "Kurulum Dosyaları",
            Category::Arsiv => "Arşivler",
            Category::Medya => "Medya",
            Category::NotTaslak => "Not ve Taslaklar",
            Category::Diger => "Diğer",
        }
    }

    pub fn parse(s: &str) -> Option<Category> {
        Self::ALL.iter().copied().find(|c| c.as_str() == s)
    }

    pub fn names() -> Vec<&'static str> {
        Self::ALL.iter().map(|c| c.as_str()).collect()
    }
}

impl std::fmt::Display for Category {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleMatch {
    pub category: Category,
    pub confidence: f32,
    pub rule: &'static str,
}

const INSTALLER: &[&str] = &["dmg", "pkg", "exe", "msi", "msix", "deb", "rpm", "appimage", "apk", "ipa"];
const ARCHIVE: &[&str] = &["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst"];
const CODE: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "kt", "swift", "c", "h", "cpp", "hpp",
    "cs", "rb", "php", "sh", "zsh", "sql", "toml", "yaml", "yml", "lock", "ipynb",
];
const MEDIA: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "mp3", "wav", "m4a", "flac", "aac", "ogg"];
const PRESENTATION: &[&str] = &["pptx", "ppt", "key", "odp"];
const TABLE: &[&str] = &["xlsx", "xls", "xlsm", "csv", "tsv", "numbers", "ods"];
const DESIGN: &[&str] = &["svg", "fig", "sketch", "psd", "ai", "xd", "afdesign"];
const IMAGE: &[&str] = &["png", "jpg", "jpeg", "heic", "webp", "gif", "bmp", "tiff", "tif"];
const SCREENSHOT_PREFIX: &[&str] = &["screenshot", "screen shot", "ekran resmi", "ekran goruntusu", "cleanshot", "capture", "snipaste"];
const INVOICE_PAT: &[&str] = &["fatura", "invoice", "dekont", "receipt", "makbuz", "e-arsiv", "earsiv"];
const CONTRACT_PAT: &[&str] = &["sozlesme", "contract", "agreement", "protokol", "taahhutname"];

/// Ad, uzantı ve (görseller için) EXIF kamera bilgisine bakarak kural tabanlı sınıflandırma.
/// `None` dönerse dosya belirsizdir ve LLM'e gider. `confidence < 0.8` olan sonuçlar da LLM'e danışılır.
pub fn classify_by_rules(name: &str, ext: Option<&str>, image_has_camera_exif: bool) -> Option<RuleMatch> {
    let ext_lc = ext.map(|e| e.to_ascii_lowercase());
    let ext = ext_lc.as_deref();
    let folded = tr_fold(name);
    let hit = |category, confidence, rule| Some(RuleMatch { category, confidence, rule });

    if let Some(e) = ext {
        if INSTALLER.contains(&e) {
            return hit(Category::KurulumDosyasi, 0.99, "ext:installer");
        }
        if ARCHIVE.contains(&e) {
            return hit(Category::Arsiv, 0.99, "ext:archive");
        }
        if MEDIA.contains(&e) {
            return hit(Category::Medya, 0.97, "ext:media");
        }
        if CODE.contains(&e) {
            return hit(Category::KaynakKod, 0.95, "ext:code");
        }
        if PRESENTATION.contains(&e) {
            return hit(Category::Sunum, 0.92, "ext:presentation");
        }
        if DESIGN.contains(&e) {
            return hit(Category::Tasarim, 0.9, "ext:design");
        }
        if TABLE.contains(&e) {
            return hit(Category::TabloVeri, 0.85, "ext:table");
        }
    }

    if SCREENSHOT_PREFIX.iter().any(|p| folded.starts_with(p)) || folded.contains("screenshot") {
        return hit(Category::EkranGoruntusu, 0.95, "name:screenshot");
    }

    if let Some(e) = ext
        && IMAGE.contains(&e) {
            if image_has_camera_exif {
                return hit(Category::Fotograf, 0.9, "exif:camera");
            }
            // İçeriği olmayan görseli LLM'e göndermek anlamsız (Faz 0 bulgusu: 0.8B hepsine "medya" dedi).
            // OCR/CLIP gelene kadar (v1.1) kural ile kapatılır; jpg/heic EXIF'siz de olsa büyük olasılıkla fotoğraftır.
            return match e {
                "jpg" | "jpeg" | "heic" => hit(Category::Fotograf, 0.8, "ext:photo-no-exif"),
                _ => hit(Category::Gorsel, 0.85, "ext:image-no-exif"),
            };
        }

    if INVOICE_PAT.iter().any(|p| folded.contains(p)) {
        return hit(Category::FaturaDekont, 0.85, "name:invoice");
    }
    if CONTRACT_PAT.iter().any(|p| folded.contains(p)) {
        return hit(Category::Sozlesme, 0.85, "name:contract");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_cover_obvious_cases() {
        assert_eq!(classify_by_rules("Setup.dmg", Some("dmg"), false).unwrap().category, Category::KurulumDosyasi);
        assert_eq!(classify_by_rules("Ekran Resmi 2026-09-01.png", Some("png"), false).unwrap().category, Category::EkranGoruntusu);
        assert_eq!(classify_by_rules("main.rs", Some("rs"), false).unwrap().category, Category::KaynakKod);
        assert_eq!(classify_by_rules("Kira_SÖZLEŞMESİ.pdf", Some("pdf"), false).unwrap().category, Category::Sozlesme);
        assert!(classify_by_rules("document (3).pdf", Some("pdf"), false).is_none());
        assert_eq!(classify_by_rules("ChatGPT Image 1.png", Some("png"), false).unwrap().category, Category::Gorsel);
        assert_eq!(classify_by_rules("IMG_0001.jpg", Some("jpg"), true).unwrap().category, Category::Fotograf);
    }

    #[test]
    fn serde_names_match_spec() {
        assert_eq!(serde_json::to_string(&Category::EkranGoruntusu).unwrap(), "\"ekran_görüntüsü\"");
        let c: Category = serde_json::from_str("\"fatura_dekont\"").unwrap();
        assert_eq!(c, Category::FaturaDekont);
    }
}
