//! LLM'in dört dar görevi (spec §6.4). Hepsi şema kısıtlı JSON; çıktılar beyaz listeden geçer.

use crate::client::{AiClient, ChatStats};
use anyhow::Result;
use dizin_core::Category;
use dizin_core::text::{sanitize_label, tr_fold, truncate_chars};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// ---------- a) Kategori etiketleme ----------

pub struct FileCtx<'a> {
    pub name: &'a str,
    pub folder: &'a str,
    pub excerpt: &'a str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabelOut {
    pub category: Category,
    pub confidence: f32,
    pub title: String,
}

fn label_system() -> String {
    "Sen bir dosya sınıflandırıcısın. Verilen dosya bilgisine bak ve yalnızca JSON döndür.\n\
Kategoriler:\n\
- sözleşme: kira, iş, hizmet sözleşmesi, protokol, taahhütname\n\
- mevzuat_talimat: talimat, yönetmelik, tebliğ, kural kitabı, tarife\n\
- dilekçe_yazışma: dilekçe, itiraz, ihbarname, resmi yazışma, e-posta metni\n\
- fatura_dekont: fatura, dekont, makbuz, ödeme/sipariş belgesi\n\
- kimlik_resmi_belge: kimlik, pasaport, diploma, ikametgâh, sertifika, form\n\
- rapor: analiz, rapor, tez, makale, araştırma\n\
- rehber_kılavuz: kurulum/kullanım rehberi, kılavuz, nasıl yapılır\n\
- sunum: sunum dosyası\n\
- tablo_veri: tablo, liste, veri dökümü\n\
- kaynak_kod: kod, script, yapılandırma dosyası\n\
- tasarım: logo, vektör, arayüz tasarımı\n\
- fotoğraf: kamerayla çekilmiş fotoğraf\n\
- görsel: kamera fotoğrafı olmayan resim (AI üretimi, web görseli, logo)\n\
- ekran_görüntüsü: ekran görüntüsü\n\
- kurulum_dosyası: uygulama kurulum paketi\n\
- arşiv: zip, rar gibi arşiv\n\
- medya: video, ses\n\
- not_taslak: kişisel not, taslak, kısa metin\n\
- diğer: hiçbirine uymuyor\n\
Alanlar: category (yukarıdakilerden biri), confidence (0-1 arası), title (dosya için kısa ve anlamlı Türkçe başlık, en fazla 60 karakter, dosya adını kopyalama).".to_string()
}

fn label_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "category": { "type": "string", "enum": Category::names() },
            "confidence": { "type": "number", "minimum": 0, "maximum": 1 },
            "title": { "type": "string", "maxLength": 80 }
        },
        "required": ["category", "confidence", "title"],
        "additionalProperties": false
    })
}

pub async fn label_file(c: &AiClient, f: &FileCtx<'_>) -> Result<(LabelOut, ChatStats)> {
    let excerpt = truncate_chars(f.excerpt, 1200).replace('\n', " ");
    let user = format!("Dosya adı: {}\nKlasör: {}\nİçerik: \"{}\"", f.name, f.folder, excerpt);
    let (mut out, stats): (LabelOut, ChatStats) = c.chat_json(&label_system(), &user, label_schema(), 120, 0.1).await?;
    out.title = sanitize_label(&out.title, 60);
    if title_copies_name(&out.title, f.name) {
        out.title = fallback_title(f.name);
    }
    out.confidence = out.confidence.clamp(0.0, 1.0);
    Ok((out, stats))
}

/// 0.8B model bazen başlık olarak dosya adını aynen döndürür; bunu yakalar.
fn title_copies_name(title: &str, name: &str) -> bool {
    let t = tr_fold(title);
    let n = tr_fold(name);
    let stem = n.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_else(|| n.clone());
    t.is_empty() || t == n || t == stem
}

/// Uzantısız, `_`/`-` yerine boşluk konmuş dosya adı.
fn fallback_title(name: &str) -> String {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    sanitize_label(&stem.replace(['_', '-'], " "), 60)
}

// ---------- a2) Fatura / dekont olguları (sohbet işlem modu) ----------

/// Tek belgeden yapılandırılmış fatura bilgisi. `is_invoice` false ise diğer alanlar boş olabilir.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceFacts {
    pub is_invoice: bool,
    pub vendor: Option<String>,
    /// YYYY-MM-DD (bilinmiyorsa null)
    pub date: Option<String>,
    /// Ödenecek toplam tutar (KDV dahil), sayı; bilinmiyorsa null
    pub total: Option<f64>,
    pub currency: Option<String>,
    /// Belgenin ne olduğu (ör. "doğalgaz faturası", "havale dekontu")
    pub kind: Option<String>,
}

fn invoice_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "is_invoice": { "type": "boolean" },
            "vendor": { "type": ["string", "null"] },
            "date": { "type": ["string", "null"] },
            "total": { "type": ["number", "null"] },
            "currency": { "type": ["string", "null"] },
            "kind": { "type": ["string", "null"] }
        },
        "required": ["is_invoice", "vendor", "date", "total", "currency", "kind"]
    })
}

const INVOICE_SYSTEM: &str = "Sen bir muhasebe asistanısın. Sana bir belgenin metni verilecek. Belge fatura, dekont, makbuz ya da ödeme bildirimi ise \
is_invoice=true ver ve şunları çıkar: vendor (satıcı/kurum adı), date (belge tarihi, YYYY-MM-DD), total (ÖDENECEK TOPLAM tutar, KDV dahil, \
sayı olarak; '1.180,50 TL' → 1180.5), currency (TL/USD/EUR), kind (kısa tür). Birden çok tutar varsa 'genel toplam' / 'ödenecek tutar' olanı seç. \
Emin değilsen alanı null bırak; uydurma. Fatura değilse is_invoice=false.";

/// Türkçe tutar ayrıştırma: "1.180,50 TL" → 1180.5, "184,75" → 184.75, "45.000 TL" → 45000, "296.20 TL" → 296.2.
fn parse_tr_amount(tok: &str) -> Option<f64> {
    let t: String = tok.chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    if t.is_empty() || !t.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let (int_part, frac) = if let Some((a, b)) = t.rsplit_once(',') {
        (a.replace('.', ""), Some(b.to_string()))
    } else if let Some((a, b)) = t.rsplit_once('.') {
        // "296.20" (ondalık nokta) mı "45.000" (binlik) mı?
        if b.len() == 2 && !a.contains('.') { (a.to_string(), Some(b.to_string())) } else { (t.replace('.', ""), None) }
    } else {
        (t.clone(), None)
    };
    let mut v: f64 = int_part.parse().ok()?;
    if let Some(f) = frac {
        let f2: String = f.chars().take(2).collect();
        if !f2.is_empty() {
            v += f2.parse::<f64>().ok()? / if f2.len() == 1 { 10.0 } else { 100.0 };
        }
    }
    Some(v)
}

/// Metindeki ödenecek toplamı belirleyici bulur: "TL/₺/TRY" ile biten tutarlar; "ödenecek", "genel toplam", "toplam",
/// "tutar" sözcüklerine yakın olan öncelikli, yoksa en büyük tutar. Model sayıyı yanlış okuyabildiği için (0.3.0:
/// "184,75" → 18.475) tutar buradan gelir, model yalnızca yedek.
pub fn find_total_tr(text: &str) -> Option<f64> {
    let folded = tr_fold(text);
    let bytes: Vec<char> = folded.chars().collect();
    let mut best: Option<(i32, f64, usize)> = None; // (öncelik, tutar, konum)
    let mut i = 0;
    while i < bytes.len() {
        // Para birimi işareti ara
        let rest: String = bytes[i..bytes.len().min(i + 4)].iter().collect();
        let is_cur = rest.starts_with("tl") && !rest.starts_with("tla") || rest.starts_with("try") || bytes[i] == '₺';
        if is_cur && i > 0 {
            // Geriye doğru sayı token'ı: boşlukları atla, sonra [0-9.,]
            let mut j = i;
            while j > 0 && bytes[j - 1] == ' ' {
                j -= 1;
            }
            let end = j;
            while j > 0 && (bytes[j - 1].is_ascii_digit() || bytes[j - 1] == '.' || bytes[j - 1] == ',') {
                j -= 1;
            }
            let tok: String = bytes[j..end].iter().collect();
            if let Some(v) = parse_tr_amount(&tok)
                && v > 0.0
            {
                let ctx: String = bytes[j.saturating_sub(48)..j].iter().collect();
                let prio = if ctx.contains("odenecek") || ctx.contains("genel toplam") || ctx.contains("odeme tutari") { 3 } else if ctx.contains("toplam") { 2 } else if ctx.contains("tutar") { 1 } else { 0 };
                let better = match best {
                    None => true,
                    Some((bp, bv, _)) => prio > bp || (prio == bp && v > bv),
                };
                if better {
                    best = Some((prio, v, j));
                }
            }
        }
        i += 1;
    }
    best.map(|(_, v, _)| v)
}

/// Fatura olgularını çıkarır (JSON şema kısıtlı). Metin ilk ~3.000 karakter; e-Fatura'da toplam çoğunlukla ilk sayfadadır.
/// Toplam tutar önce metinden belirleyici ayrıştırılır; model değeri yalnızca metinde bulunamazsa kullanılır.
pub async fn extract_invoice(c: &AiClient, name: &str, text: &str) -> Result<(InvoiceFacts, ChatStats)> {
    let body = truncate_chars(text, 3000).replace('\n', " ");
    let user = format!("Dosya adı: {name}\nMetin: \"{body}\"");
    let (mut out, stats): (InvoiceFacts, ChatStats) = c.chat_json(INVOICE_SYSTEM, &user, invoice_schema(), 160, 0.0).await?;
    if let Some(t) = out.total
        && (!t.is_finite() || t < 0.0 || t > 1.0e12)
    {
        out.total = None;
    }
    if let Some(v) = find_total_tr(&body) {
        out.total = Some(v);
        if out.currency.is_none() {
            out.currency = Some("TL".into());
        }
    }
    out.vendor = out.vendor.map(|v| sanitize_label(&v, 60)).filter(|v| !v.is_empty());
    Ok((out, stats))
}

// ---------- b) Küme isimlendirme ----------

pub struct RepFile {
    pub name: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterName {
    pub name: String,
    pub suggested_folder: String,
    pub reason: String,
}

const NAME_SYSTEM: &str = "Sen bir dosya kütüphanecisisin. Sana aynı gruba düşen dosyaların adları ve başlıkları verilecek.\n\
Bu grup için: name (2-5 kelimelik, kısa ve açıklayıcı Türkçe küme adı; ortak konuyu, projeyi veya belge türünü söyle),\n\
suggested_folder (kapsam klasörü altında önerilen alt klasör yolu, örn. \"Belgeler/Faturalar/2025\"),\n\
reason (tek cümlelik gerekçe) üret. Yalnızca JSON döndür.";

fn name_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "maxLength": 60 },
            "suggested_folder": { "type": "string", "maxLength": 120 },
            "reason": { "type": "string", "maxLength": 160 }
        },
        "required": ["name", "suggested_folder", "reason"],
        "additionalProperties": false
    })
}

pub async fn name_cluster(c: &AiClient, reps: &[RepFile], scope_folder: &str) -> Result<(ClusterName, ChatStats)> {
    let mut user = format!("Kapsam klasörü: {scope_folder}\nÖrnek dosyalar:\n");
    for r in reps.iter().take(12) {
        match &r.title {
            Some(t) if !t.is_empty() => user.push_str(&format!("- {} — {}\n", r.name, t)),
            _ => user.push_str(&format!("- {}\n", r.name)),
        }
    }
    let (mut out, stats): (ClusterName, ChatStats) = c.chat_json(NAME_SYSTEM, &user, name_schema(), 220, 0.7).await?;
    out.name = sanitize_label(&out.name, 60);
    out.reason = sanitize_label(&out.reason, 200);
    // Klasör yolu: yalnızca güvenli parçalar, kök dışına çıkış yok.
    out.suggested_folder = out
        .suggested_folder
        .split(['/', '\\'])
        .map(|seg| sanitize_label(seg, 60))
        .filter(|seg| !seg.is_empty() && seg != "." && seg != "..")
        .collect::<Vec<_>>()
        .join("/");
    Ok((out, stats))
}

/// Ultralite profili (LLM yok) için şablon küme adı (spec v0.2 §6.4b): `{Kategori} · {yıl aralığı} ({n})`.
pub fn template_cluster_name(dominant: Option<Category>, dominant_share: f32, year_min: Option<i32>, year_max: Option<i32>, n: usize, scope_folder: &str) -> ClusterName {
    let cat = dominant.unwrap_or(Category::Diger);
    let years = match (year_min, year_max) {
        (Some(a), Some(b)) if a == b => format!(" · {a}"),
        (Some(a), Some(b)) => format!(" · {a}–{b}"),
        _ => String::new(),
    };
    let name = format!("{}{} ({n})", cat.display_name(), years);
    let folder_year = year_max.map(|y| format!("/{y}")).unwrap_or_default();
    let suggested_folder = format!("{}/{}{}", scope_folder.trim_matches('/'), cat.display_name(), folder_year).trim_start_matches('/').to_string();
    let reason = format!("Kural tabanlı: dosyaların %{:.0}'i {} kategorisinde{}", (dominant_share * 100.0).round(), cat.display_name(), if year_min.is_some() { ", tarihler yıla göre" } else { "" });
    ClusterName { name, suggested_folder, reason }
}

// ---------- c) Doğal dil sorgu ayrıştırma ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryFilters {
    pub semantic: String,
    #[serde(default)]
    pub ext: Vec<String>,
    #[serde(default)]
    pub modified_after: Option<String>,
    #[serde(default)]
    pub modified_before: Option<String>,
    #[serde(default)]
    pub category: Option<Category>,
}

/// "YYYY-MM-DD" → önceki takvim ayının (ilk gün, son gün) çifti; örnekler için.
fn prev_month_range(today: &str) -> (String, String) {
    let parts: Vec<u32> = today.split('-').filter_map(|x| x.parse().ok()).collect();
    let (y, m) = match parts.as_slice() {
        [y, m, _] => (*y, *m),
        _ => return ("2026-08-01".into(), "2026-08-31".into()),
    };
    let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    let leap = (py % 4 == 0 && py % 100 != 0) || py % 400 == 0;
    let days = match pm {
        2 => if leap { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (format!("{py:04}-{pm:02}-01"), format!("{py:04}-{pm:02}-{days:02}"))
}

fn parse_system(today: &str) -> String {
    let (pa, pb) = prev_month_range(today);
    format!(
        "Sen bir arama sorgusu ayrıştırıcısısın. Bugünün tarihi: {today}.\n\
Kullanıcının Türkçe veya İngilizce doğal dil sorgusunu yapısal filtrelere çevir:\n\
- semantic: anlamsal arama için 2-6 kelimelik sadeleştirilmiş ifade; tekrar etme, tarih ve dosya türü sözcüklerini çıkar\n\
- ext: istenen dosya uzantıları, küçük harf ve noktasız (\"pdf\", \"xlsx\"); yoksa boş liste\n\
- modified_after / modified_before: YYYY-MM-DD; sorguda zaman ifadesi yoksa null. \"geçen ay\" = önceki takvim ayı, \"son 3 ay\" = bugünden 90 gün öncesi\n\
- category: sözleşme, mevzuat_talimat, dilekçe_yazışma, fatura_dekont, kimlik_resmi_belge, rapor, rehber_kılavuz, sunum, tablo_veri, kaynak_kod, tasarım, fotoğraf, görsel, ekran_görüntüsü, kurulum_dosyası, arşiv, medya, not_taslak, diğer; belirsizse null\n\
Örnekler:\n\
\"geçen ay muhasebeye gönderdiğim fatura pdf\" → {{\"semantic\":\"fatura muhasebe\",\"ext\":[\"pdf\"],\"modified_after\":\"{pa}\",\"modified_before\":\"{pb}\",\"category\":\"fatura_dekont\"}}\n\
\"kira sözleşmesi\" → {{\"semantic\":\"kira sözleşmesi\",\"ext\":[],\"modified_after\":null,\"modified_before\":null,\"category\":\"sözleşme\"}}\n\
\"istanbul ofis fotoğrafları\" → {{\"semantic\":\"istanbul ofis\",\"ext\":[],\"modified_after\":null,\"modified_before\":null,\"category\":\"fotoğraf\"}}\n\
Yalnızca JSON döndür."
    )
}

fn parse_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "semantic": { "type": "string", "maxLength": 100 },
            "ext": { "type": "array", "items": { "type": "string", "maxLength": 8 }, "maxItems": 4 },
            "modified_after": { "anyOf": [ { "type": "string", "maxLength": 10 }, { "type": "null" } ] },
            "modified_before": { "anyOf": [ { "type": "string", "maxLength": 10 }, { "type": "null" } ] },
            "category": { "anyOf": [ { "type": "string", "enum": Category::names() }, { "type": "null" } ] }
        },
        "required": ["semantic", "ext", "modified_after", "modified_before", "category"],
        "additionalProperties": false
    })
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit())
}

pub async fn parse_query(c: &AiClient, query: &str, today: &str) -> Result<(QueryFilters, ChatStats)> {
    let (mut out, stats): (QueryFilters, ChatStats) = c.chat_json(&parse_system(today), query, parse_schema(), 150, 0.1).await?;
    out.semantic = sanitize_label(&out.semantic, 200);
    out.ext = out.ext.iter().map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase()).filter(|e| !e.is_empty()).collect();
    out.modified_after = out.modified_after.filter(|d| valid_date(d));
    out.modified_before = out.modified_before.filter(|d| valid_date(d));
    Ok((out, stats))
}

#[cfg(test)]
mod invoice_amount_tests {
    use super::*;

    #[test]
    fn parses_turkish_amounts() {
        assert_eq!(parse_tr_amount("1.180,50"), Some(1180.5));
        assert_eq!(parse_tr_amount("184,75"), Some(184.75));
        assert_eq!(parse_tr_amount("45.000"), Some(45000.0));
        assert_eq!(parse_tr_amount("296.20"), Some(296.2));
        assert_eq!(parse_tr_amount("12"), Some(12.0));
        assert_eq!(parse_tr_amount("abc"), None);
    }

    #[test]
    fn finds_payable_total_over_other_amounts() {
        let t = "İSKİ su faturası, 9 m3 tüketim, birim fiyat 18,50 TL, KDV 28,25 TL, KDV dahil genel toplam 184,75 TL. Son ödeme 30.06.2026";
        assert_eq!(find_total_tr(t), Some(184.75));
        let t2 = "Elektrik faturası: enerji bedeli 900,00 TL, dağıtım 250,50 TL, ödenecek tutar 1.180,50 TL";
        assert_eq!(find_total_tr(t2), Some(1180.5));
        let t3 = "Havale dekontu: 45.000 TL gönderildi";
        assert_eq!(find_total_tr(t3), Some(45000.0));
        assert_eq!(find_total_tr("bu metinde tutar yok"), None);
    }
}
