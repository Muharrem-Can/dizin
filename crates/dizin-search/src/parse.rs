//! Kural tabanlı sorgu ayrıştırıcı. Türkçe ve İngilizce ifadeler; çıktı UI çipleri + `dizin_index::SearchFilters`.
//! İlke: şüphede filtre koyma — ama zaman ifadeleri geniş tanınır (kullanıcı isteği, 3 Eyl 2026): çıplak ay adı
//! ("haziran faturaları" → en son haziran), çıplak yıl ("2025 fatura" → 2025), ek almış biçimler ("dünkü", "bu ayki",
//! "geçen haftanın", "haziranda", "2025 haziranındaki"). Yanlış yakalarsa kullanıcı çipi kaldırır; sözcük sorguya döner.

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use dizin_core::text::{tr_fold, tr_lowercase};
use dizin_index::SearchFilters;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChipKind {
    Ext,
    Kind,
    Date,
    Size,
    Path,
    /// Kategori ipucu: yalnızca etiket varsa sert filtreye dönüşür (Faz 2); metinde de kalır.
    Category,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chip {
    pub kind: ChipKind,
    /// UI'da gösterilen etiket ("pdf", "geçen ay", "> 10 MB", "Downloads")
    pub label: String,
    /// Sorgudan çıkarılan orijinal parça
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParsedQuery {
    /// Filtre ifadeleri çıkarılmış anlamsal metin (orijinal yazım)
    pub text: String,
    pub chips: Vec<Chip>,
    #[serde(skip)]
    pub filters: SearchFilters,
    /// Kategori ipuçları (uygulanıp uygulanmayacağına çağıran karar verir)
    pub category_hints: Vec<String>,
    /// Kök adı ipuçları ("Downloads"): çağıran roots ile eşleştirip root_id'ye çevirir
    pub root_hints: Vec<String>,
}

const EXT_GROUPS: &[(&str, &[&str])] = &[
    ("pdf", &["pdf"]),
    ("docx", &["docx"]),
    ("doc", &["doc"]),
    ("word", &["docx", "doc"]),
    ("xlsx", &["xlsx"]),
    ("xls", &["xls"]),
    ("csv", &["csv"]),
    ("excel", &["xlsx", "xls", "csv"]),
    ("pptx", &["pptx"]),
    ("ppt", &["ppt"]),
    ("powerpoint", &["pptx", "ppt"]),
    ("txt", &["txt"]),
    ("md", &["md"]),
    ("markdown", &["md"]),
    ("json", &["json"]),
    ("png", &["png"]),
    ("jpg", &["jpg", "jpeg"]),
    ("jpeg", &["jpg", "jpeg"]),
    ("heic", &["heic"]),
    ("webp", &["webp"]),
    ("gif", &["gif"]),
    ("svg", &["svg"]),
    ("zip", &["zip"]),
    ("rar", &["rar"]),
    ("7z", &["7z"]),
    ("mp4", &["mp4"]),
    ("mov", &["mov"]),
    ("mp3", &["mp3"]),
    ("wav", &["wav"]),
    ("dmg", &["dmg"]),
    ("exe", &["exe"]),
    ("epub", &["epub"]),
    ("udf", &["udf"]),
];

const KIND_WORDS: &[(&str, &str)] = &[
    ("gorsel", "image"), ("gorseller", "image"), ("resim", "image"), ("resimler", "image"), ("fotograf", "image"), ("fotograflar", "image"), ("foto", "image"), ("fotolar", "image"), ("image", "image"), ("images", "image"), ("photo", "image"), ("photos", "image"),
    ("video", "video"), ("videolar", "video"), ("videos", "video"), ("film", "video"),
    ("ses", "audio"), ("sesler", "audio"), ("muzik", "audio"), ("audio", "audio"),
    ("kod", "code"), ("kodlar", "code"), ("script", "code"), ("code", "code"),
    ("arsiv", "archive"), ("arsivler", "archive"), ("archive", "archive"),
    ("installer", "installer"),
];

/// Kategori ipucu sözcükleri → kategori adı (spec §6.4a taksonomisi)
const CATEGORY_WORDS: &[(&str, &str)] = &[
    ("sozlesme", "sözleşme"), ("sozlesmeler", "sözleşme"), ("kontrat", "sözleşme"), ("contract", "sözleşme"),
    ("fatura", "fatura_dekont"), ("faturalar", "fatura_dekont"), ("dekont", "fatura_dekont"), ("makbuz", "fatura_dekont"), ("invoice", "fatura_dekont"), ("receipt", "fatura_dekont"),
    ("rapor", "rapor"), ("raporlar", "rapor"), ("report", "rapor"),
    ("sunum", "sunum"), ("sunumlar", "sunum"), ("presentation", "sunum"),
    ("tablo", "tablo_veri"), ("tablolar", "tablo_veri"),
    ("tasarim", "tasarım"), ("logo", "tasarım"),
    ("screenshot", "ekran_görüntüsü"), ("screenshots", "ekran_görüntüsü"),
    ("dilekce", "dilekçe_yazışma"), ("dilekceler", "dilekçe_yazışma"), ("itiraz", "dilekçe_yazışma"),
    ("talimat", "mevzuat_talimat"), ("talimatlar", "mevzuat_talimat"), ("yonetmelik", "mevzuat_talimat"), ("mevzuat", "mevzuat_talimat"), ("tarife", "mevzuat_talimat"),
    ("rehber", "rehber_kılavuz"), ("kilavuz", "rehber_kılavuz"), ("guide", "rehber_kılavuz"),
    ("not", "not_taslak"), ("notlar", "not_taslak"), ("taslak", "not_taslak"),
    ("kimlik", "kimlik_resmi_belge"), ("pasaport", "kimlik_resmi_belge"), ("diploma", "kimlik_resmi_belge"),
    ("goruntusu", "ekran_görüntüsü"), ("goruntuleri", "ekran_görüntüsü"), ("kurulum", "kurulum_dosyası"), ("medya", "medya"), ("diger", "diğer"), ("arsiv", "arşiv"),
    ("gorsel", "görsel"), ("gorseller", "görsel"), ("fotograf", "fotoğraf"), ("fotograflar", "fotoğraf"), ("kaynak", "kaynak_kod"), ("regulation", "mevzuat_talimat"), ("petition", "dilekçe_yazışma"),
];

const MONTHS: &[(&str, u32)] = &[
    ("ocak", 1), ("subat", 2), ("mart", 3), ("nisan", 4), ("mayis", 5), ("haziran", 6), ("temmuz", 7), ("agustos", 8), ("eylul", 9), ("ekim", 10), ("kasim", 11), ("aralik", 12),
    ("january", 1), ("february", 2), ("march", 3), ("april", 4), ("may", 5), ("june", 6), ("july", 7), ("august", 8), ("september", 9), ("october", 10), ("november", 11), ("december", 12),
];

const NUMBER_WORDS: &[(&str, i64)] = &[("bir", 1), ("iki", 2), ("uc", 3), ("dort", 4), ("bes", 5), ("alti", 6), ("yedi", 7), ("sekiz", 8), ("dokuz", 9), ("on", 10), ("onbes", 15), ("yirmi", 20), ("otuz", 30), ("altmis", 60), ("doksan", 90)];

/// Türkçe çekim eklerinden arındırılmış kök (yalnızca bilinen küçük bir ek kümesi; sözlük eşleşmesi için).
const SUFFIXES: &[&str] = &["lerini", "larini", "lerin", "larin", "leri", "lari", "ler", "lar", "daki", "deki", "taki", "teki", "dan", "den", "tan", "ten", "da", "de", "ta", "te", "si", "si", "su", "su", "yi", "yi", "yu", "yu", "i", "i", "u", "u", "e", "a"];

#[derive(Debug, Clone)]
struct Tok {
    orig: String,
    /// katlanmış, apostrof sonrası atılmış, noktalama temizlenmiş
    fold: String,
    consumed: bool,
}

fn fold_token(t: &str) -> String {
    let base = t.split(['\'', '’']).next().unwrap_or(t);
    tr_fold(base).chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '<' || *c == '>' || *c == '.' || *c == ',').collect()
}

/// `tok` sözlükteki `word` ile eşleşir mi (ek toleranslı)?
fn matches_word(tok: &str, word: &str) -> bool {
    if tok == word {
        return true;
    }
    if let Some(rest) = tok.strip_prefix(word) {
        return SUFFIXES.contains(&rest) || rest.is_empty();
    }
    false
}

fn lookup<'a, T: Copy>(tok: &str, table: &'a [(&'a str, T)]) -> Option<T> {
    // Önce tam eşleşme, sonra ek toleranslı (uzun sözcük önce ki "on" "onbes"i yutmasın)
    if let Some((_, v)) = table.iter().find(|(w, _)| *w == tok) {
        return Some(*v);
    }
    let mut cands: Vec<&(&str, T)> = table.iter().filter(|(w, _)| matches_word(tok, w)).collect();
    cands.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
    cands.first().map(|(_, v)| *v)
}

/// Tarih sözcüklerinin kökleri (ay adları `MONTHS` ile birlikte). `date_base` yalnızca bunlar için ek soyar.
const DATE_STEMS: &[&str] = &["dun", "bugun", "hafta", "ay", "yil"];
/// Tarih sözcüklerinde soyulan ekler (katlanmış): -ki/-kü, -daki, iyelik/tamlayan, bulunma/ayrılma. Uzun ek önce.
const DATE_SUFFIXES: &[&str] = &["daki", "deki", "taki", "teki", "nin", "nun", "dan", "den", "tan", "ten", "ku", "ki", "in", "un", "da", "de", "ta", "te"];

/// "dunku" → "dun", "ayki" → "ay", "haziranda" → "haziran"; tarih kökü değilse olduğu gibi döner.
fn date_base(w: &str) -> &str {
    let is_stem = |s: &str| DATE_STEMS.contains(&s) || MONTHS.iter().any(|(n, _)| *n == s);
    if is_stem(w) {
        return w;
    }
    // En fazla iki ek: "haziran-ın-daki", "hafta-nın-ki"
    for suf in DATE_SUFFIXES {
        if let Some(stem) = w.strip_suffix(suf) {
            if is_stem(stem) {
                return stem;
            }
            for suf2 in DATE_SUFFIXES {
                if let Some(stem2) = stem.strip_suffix(suf2)
                    && is_stem(stem2)
                {
                    return stem2;
                }
            }
        }
    }
    w
}

/// Çip etiketi için ay adı (Türkçe yazımla).
fn month_label(m: u32) -> &'static str {
    ["ocak", "şubat", "mart", "nisan", "mayıs", "haziran", "temmuz", "ağustos", "eylül", "ekim", "kasım", "aralık"][(m.clamp(1, 12) - 1) as usize]
}

fn to_ms(d: NaiveDate) -> i64 {
    Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).single().map(|dt| dt.timestamp_millis()).unwrap_or(0)
}

fn month_start(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).unwrap()
}

fn next_month(y: i32, m: u32) -> NaiveDate {
    if m == 12 { month_start(y + 1, 1) } else { month_start(y, m + 1) }
}

fn parse_number(tok: &str) -> Option<i64> {
    tok.parse::<i64>().ok().or_else(|| NUMBER_WORDS.iter().find(|(w, _)| *w == tok).map(|(_, n)| *n))
}

fn parse_size_bytes(num: &str, unit: &str) -> Option<u64> {
    let n: f64 = num.replace(',', ".").parse().ok()?;
    let mult = match unit {
        "kb" => 1024f64,
        "mb" => 1024f64 * 1024.0,
        "gb" => 1024f64 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * mult) as u64)
}

fn split_size(tok: &str) -> Option<(String, String)> {
    // "10mb", "1.5gb", "100kb"
    let digits: String = tok.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    if digits.is_empty() {
        return None;
    }
    let unit = &tok[digits.len()..];
    matches!(unit, "kb" | "mb" | "gb").then(|| (digits, unit.to_string()))
}

/// Ana giriş. `today` yerel tarih.
pub fn parse_query(query: &str, today: NaiveDate) -> ParsedQuery {
    let mut toks: Vec<Tok> = query.split_whitespace().map(|t| Tok { orig: t.to_string(), fold: fold_token(t), consumed: false }).collect();
    let mut chips = Vec::new();
    let mut filters = SearchFilters::default();
    let mut category_hints = Vec::new();
    let mut root_hints = Vec::new();
    let n = toks.len();

    let mut date_range: Option<(NaiveDate, NaiveDate, String, Vec<usize>)> = None; // [after, before)
    macro_rules! set_date {
        ($after:expr, $before:expr, $label:expr, $idxs:expr) => {
            date_range = Some(($after, $before, ($label).to_string(), $idxs))
        };
    }

    let f: Vec<String> = toks.iter().map(|t| t.fold.clone()).collect();

    // ---- Tarih ifadeleri (çok kelimeli önce) ----
    // Ek toleransı: "dünkü", "bu ayki", "geçen haftanın", "haziranda", "2025 haziranındaki" → kök sözcük üzerinden.
    let b: Vec<String> = f.iter().map(|w| date_base(w).to_string()).collect();
    let (y, m) = (today.year(), today.month());
    let year_of = |s: &str| s.parse::<i32>().ok().filter(|yy| (1990..=2040).contains(yy));
    let month_of = |s: &str| MONTHS.iter().find(|(name, _)| *name == s).map(|(_, v)| *v);
    for i in 0..n {
        if date_range.is_some() {
            break;
        }
        let w = b[i].as_str();
        let w2 = b.get(i + 1).map(String::as_str).unwrap_or("");
        let w3 = f.get(i + 2).map(String::as_str).unwrap_or("");
        match (w, w2) {
            ("bugun", _) | ("today", _) => set_date!(today, today.succ_opt().unwrap(), "bugün", vec![i]),
            ("dun", _) | ("yesterday", _) => set_date!(today.pred_opt().unwrap(), today, "dün", vec![i]),
            ("bu", "hafta") | ("this", "week") => {
                let start = today - chrono::Days::new(today.weekday().num_days_from_monday() as u64);
                set_date!(start, today.succ_opt().unwrap(), "bu hafta", vec![i, i + 1]);
            }
            ("gecen", "hafta") | ("last", "week") => {
                let this_start = today - chrono::Days::new(today.weekday().num_days_from_monday() as u64);
                set_date!(this_start - chrono::Days::new(7), this_start, "geçen hafta", vec![i, i + 1]);
            }
            ("bu", "ay") | ("this", "month") => set_date!(month_start(y, m), next_month(y, m), "bu ay", vec![i, i + 1]),
            ("gecen", "ay") | ("last", "month") => {
                let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                set_date!(month_start(py, pm), month_start(y, m), "geçen ay", vec![i, i + 1]);
            }
            ("bu", "yil") | ("this", "year") => set_date!(month_start(y, 1), month_start(y + 1, 1), "bu yıl", vec![i, i + 1]),
            ("gecen", "yil") | ("last", "year") => set_date!(month_start(y - 1, 1), month_start(y, 1), "geçen yıl", vec![i, i + 1]),
            ("son", num) | ("last", num) if parse_number(num).is_some() => {
                let k = parse_number(num).unwrap();
                let unit = w3;
                let days = if unit.starts_with("gun") || unit.starts_with("day") {
                    Some(k)
                } else if unit.starts_with("hafta") || unit.starts_with("week") {
                    Some(k * 7)
                } else if unit.starts_with("ay") || unit.starts_with("month") {
                    Some(k * 30)
                } else if unit.starts_with("yil") || unit.starts_with("year") {
                    Some(k * 365)
                } else {
                    None
                };
                if let Some(d) = days {
                    set_date!(today - chrono::Days::new(d as u64), today.succ_opt().unwrap(), &format!("son {k} {}", unit_label(unit)), vec![i, i + 1, i + 2]);
                }
            }
            // "bu haziran" → bu yılın haziranı; "geçen haziran" → en son geçmiş haziran
            ("bu", mo) | ("this", mo) if month_of(mo).is_some() => {
                let mm = month_of(mo).unwrap();
                set_date!(month_start(y, mm), next_month(y, mm), &format!("{} {y}", month_label(mm)), vec![i, i + 1]);
            }
            ("gecen", mo) | ("last", mo) if month_of(mo).is_some() => {
                let mm = month_of(mo).unwrap();
                let yy = if mm < m { y } else { y - 1 };
                set_date!(month_start(yy, mm), next_month(yy, mm), &format!("{} {yy}", month_label(mm)), vec![i, i + 1]);
            }
            _ => {
                if let Some(mm) = month_of(w) {
                    if let Some(yy) = year_of(w2) {
                        // "mart 2026", "haziran 2025'teki"
                        set_date!(month_start(yy, mm), next_month(yy, mm), &format!("{} {yy}", month_label(mm)), vec![i, i + 1]);
                    } else {
                        // Çıplak ay adı: en son o ay (bu yıl geldiyse bu yıl, yoksa geçen yıl) — "haziran faturaları"
                        let yy = if mm <= m { y } else { y - 1 };
                        set_date!(month_start(yy, mm), next_month(yy, mm), &format!("{} {yy}", month_label(mm)), vec![i]);
                    }
                } else if let Some(yy) = year_of(w) {
                    if let Some(mm) = month_of(w2) {
                        // "2026 mart", "2025 haziranındaki"
                        set_date!(month_start(yy, mm), next_month(yy, mm), &format!("{} {yy}", month_label(mm)), vec![i, i + 1]);
                    } else if matches!(w2, "yil" | "yili" | "yilinda" | "yilindaki" | "yilinin" | "yilina" | "yilindan" | "tarihli") {
                        set_date!(month_start(yy, 1), month_start(yy + 1, 1), &format!("{yy}"), vec![i, i + 1]);
                    } else {
                        // Çıplak yıl da değiştirilme yılı ("2025 fatura", "2025'teki"); çip kaldırılınca sözcük sorguya döner
                        set_date!(month_start(yy, 1), month_start(yy + 1, 1), &format!("{yy}"), vec![i]);
                    }
                }
            }
        }
    }
    if let Some((after, before, label, idxs)) = date_range {
        filters.modified_after_ms = Some(to_ms(after));
        filters.modified_before_ms = Some(to_ms(before));
        let src = idxs.iter().filter_map(|i| toks.get(*i)).map(|t| t.orig.clone()).collect::<Vec<_>>().join(" ");
        for i in idxs {
            if let Some(t) = toks.get_mut(i) {
                t.consumed = true;
            }
        }
        chips.push(Chip { kind: ChipKind::Date, label, source: src });
    }

    // ---- Boyut: ">10mb", "<1gb", "10 mb'den büyük", "100 kb'den küçük" ----
    for i in 0..n {
        if toks[i].consumed {
            continue;
        }
        let w = f[i].as_str();
        let (op, body) = if let Some(b) = w.strip_prefix('>') { (Some(">"), b.to_string()) } else if let Some(b) = w.strip_prefix('<') { (Some("<"), b.to_string()) } else { (None, w.to_string()) };
        // "10mb" tek token veya "10 mb" iki token
        let (num_unit, extra) = if let Some(nu) = split_size(&body) {
            (Some(nu), 0)
        } else if body.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') && !body.is_empty() && matches!(f.get(i + 1).map(String::as_str), Some("kb" | "mb" | "gb")) {
            (Some((body.clone(), f[i + 1].clone())), 1)
        } else {
            (None, 0)
        };
        let Some((num, unit)) = num_unit else { continue };
        let Some(bytes) = parse_size_bytes(&num, &unit) else { continue };
        let after = f.get(i + 1 + extra).map(String::as_str).unwrap_or("");
        let (cmp, span) = match op {
            Some(o) => (o, i + extra),
            None if after.starts_with("buyuk") || after.starts_with("fazla") || after == "larger" || after == "bigger" => (">", i + extra + 1),
            None if after.starts_with("kucuk") || after == "az" || after == "smaller" => ("<", i + extra + 1),
            _ => continue,
        };
        if cmp == ">" { filters.size_min = Some(bytes); } else { filters.size_max = Some(bytes); }
        let src = toks[i..=span.min(n - 1)].iter().map(|t| t.orig.clone()).collect::<Vec<_>>().join(" ");
        for t in toks[i..=span.min(n - 1)].iter_mut() { t.consumed = true; }
        chips.push(Chip { kind: ChipKind::Size, label: format!("{cmp} {} {}", num, unit.to_uppercase()), source: src });
        break;
    }

    // ---- Yol/kök: "Downloads'ta", "Belgeler klasöründe", "in Downloads" ----
    for i in 0..n {
        if toks[i].consumed {
            continue;
        }
        let orig = toks[i].orig.clone();
        let has_apos = orig.contains(['\'', '’']);
        let suffix_fold = orig.split(['\'', '’']).nth(1).map(tr_fold).unwrap_or_default();
        let next = f.get(i + 1).map(String::as_str).unwrap_or("");
        let is_loc = (has_apos && matches!(suffix_fold.as_str(), "ta" | "te" | "da" | "de" | "taki" | "teki" | "daki" | "deki" | "tan" | "ten" | "dan" | "den"))
            || next.starts_with("klasor") || next.starts_with("dizin");
        let is_in = f[i] == "in" && !next.is_empty();
        if is_loc {
            let name = orig.split(['\'', '’']).next().unwrap_or(&orig).to_string();
            if name.chars().count() < 2 { continue; }
            root_hints.push(name.clone());
            filters.path_prefix_fold = Some(tr_fold(&name));
            toks[i].consumed = true;
            let mut src = orig.clone();
            if next.starts_with("klasor") || next.starts_with("dizin") { toks[i + 1].consumed = true; src.push(' '); src.push_str(&toks[i + 1].orig); }
            chips.push(Chip { kind: ChipKind::Path, label: name, source: src });
            break;
        }
        if is_in && i + 1 < n {
            let name = toks[i + 1].orig.clone();
            root_hints.push(name.clone());
            filters.path_prefix_fold = Some(tr_fold(&name));
            toks[i].consumed = true; toks[i + 1].consumed = true;
            chips.push(Chip { kind: ChipKind::Path, label: name.clone(), source: format!("in {name}") });
            break;
        }
    }

    // ---- Uzantı ve tür ----
    for i in 0..n {
        if toks[i].consumed {
            continue;
        }
        let w = f[i].as_str();
        if let Some(exts) = lookup(w, EXT_GROUPS) {
            for e in exts { if !filters.ext.contains(&e.to_string()) { filters.ext.push(e.to_string()); } }
            toks[i].consumed = true;
            let mut src = toks[i].orig.clone();
            // "pdf dosyaları", "excel tablosu" → takip eden "dosya*" da düşer
            if let Some(nx) = f.get(i + 1) && (nx.starts_with("dosya") || nx == "file" || nx == "files") { toks[i + 1].consumed = true; src.push(' '); src.push_str(&toks[i + 1].orig); }
            chips.push(Chip { kind: ChipKind::Ext, label: exts.join("/"), source: src });
            continue;
        }
        if let Some(kind) = lookup(w, KIND_WORDS) {
            if !filters.kinds.contains(&kind.to_string()) { filters.kinds.push(kind.to_string()); }
            toks[i].consumed = true;
            chips.push(Chip { kind: ChipKind::Kind, label: kind_label(kind).to_string(), source: toks[i].orig.clone() });
            continue;
        }
    }

    // ---- Kategori ipuçları (metinde kalır) ----
    for i in 0..n {
        if toks[i].consumed { continue; }
        if let Some(cat) = lookup(f[i].as_str(), CATEGORY_WORDS)
            && !category_hints.contains(&cat.to_string()) {
                category_hints.push(cat.to_string());
                chips.push(Chip { kind: ChipKind::Category, label: cat.to_string(), source: toks[i].orig.clone() });
            }
    }

    let text = toks.iter().filter(|t| !t.consumed).map(|t| t.orig.as_str()).collect::<Vec<_>>().join(" ");
    let text = tr_lowercase(&text).trim().to_string();
    // Orijinal yazımı korumak için tekrar birleştir (lowercase yalnızca kontrol içindi)
    let text = if text.is_empty() { String::new() } else { toks.iter().filter(|t| !t.consumed).map(|t| t.orig.as_str()).collect::<Vec<_>>().join(" ") };
    ParsedQuery { text, chips, filters, category_hints, root_hints }
}

fn unit_label(unit: &str) -> &'static str {
    if unit.starts_with("gun") || unit.starts_with("day") { "gün" } else if unit.starts_with("hafta") || unit.starts_with("week") { "hafta" } else if unit.starts_with("ay") || unit.starts_with("month") { "ay" } else { "yıl" }
}

fn kind_label(kind: &str) -> &'static str {
    match kind { "image" => "görsel", "video" => "video", "audio" => "ses", "code" => "kod", "archive" => "arşiv", "installer" => "kurulum", _ => "belge" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, day).unwrap() }
    const TODAY: (i32, u32, u32) = (2026, 9, 2);
    fn today() -> NaiveDate { d(TODAY.0, TODAY.1, TODAY.2) }
    fn ms(y: i32, m: u32, day: u32) -> i64 { to_ms(d(y, m, day)) }

    #[test]
    fn last_month_invoice_pdf() {
        let p = parse_query("geçen ay muhasebeye gönderdiğim fatura pdf", today());
        assert_eq!(p.text, "muhasebeye gönderdiğim fatura");
        assert_eq!(p.filters.ext, vec!["pdf"]);
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 8, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 9, 1)));
        assert_eq!(p.category_hints, vec!["fatura_dekont"]);
        assert!(p.chips.iter().any(|c| c.kind == ChipKind::Date && c.label == "geçen ay"));
    }

    #[test]
    fn bare_year_filters_modified_year() {
        // Kullanıcı isteği: "2025 fatura" zaman filtresi; yanlışsa çip kaldırılır, yıl sözcük olarak döner
        let p = parse_query("2026 yılı bilirkişilik asgari ücret tarifesi", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 1, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2027, 1, 1)));
        assert_eq!(p.text, "bilirkişilik asgari ücret tarifesi");
        let p = parse_query("2025 fatura", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2025, 1, 1)));
        assert_eq!(p.text, "fatura");
        assert!(p.chips.iter().any(|c| c.kind == ChipKind::Date && c.label == "2025"));
        let p = parse_query("2025 yılında değiştirdiğim sözleşmeler", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2025, 1, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 1, 1)));
        assert_eq!(p.text, "değiştirdiğim sözleşmeler");
        let p = parse_query("2025'teki faturalar", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2025, 1, 1)));
        // Yıl aralığı dışı sayılar dokunulmaz
        let p = parse_query("1500 tl fatura", today());
        assert!(p.filters.modified_after_ms.is_none());
    }

    #[test]
    fn bare_months_and_inflected_relatives() {
        // Bugün 2 Eyl 2026: haziran geçti → 2026; aralık gelmedi → 2025
        let p = parse_query("haziran faturaları", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 6, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 7, 1)));
        assert_eq!(p.text, "faturaları");
        assert!(p.chips.iter().any(|c| c.kind == ChipKind::Date && c.label == "haziran 2026"));
        let p = parse_query("aralık raporu", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2025, 12, 1)));
        let p = parse_query("haziranda değiştirdiğim", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 6, 1)));
        assert_eq!(p.text, "değiştirdiğim");
        let p = parse_query("2025 haziranındaki dekontlar", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2025, 6, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2025, 7, 1)));
        assert_eq!(p.text, "dekontlar");
        let p = parse_query("geçen kasım", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2025, 11, 1)));
        let p = parse_query("bu mayıs", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 5, 1)));
        // Ek almış göreli ifadeler
        let p = parse_query("dünkü belgeler", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 9, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 9, 2)));
        assert_eq!(p.text, "belgeler");
        let p = parse_query("bugünkü indirmeler", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 9, 2)));
        let p = parse_query("geçen haftaki toplantı notları", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 8, 24)));
        assert_eq!(p.text, "toplantı notları");
        let p = parse_query("bu ayki faturalar", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 9, 1)));
        let p = parse_query("geçen yılın sözleşmeleri", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2025, 1, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 1, 1)));
        // Yanlış pozitif olmamalı: "dünya", "ayak"
        let p = parse_query("dünya haritası", today());
        assert!(p.filters.modified_after_ms.is_none());
        assert_eq!(p.text, "dünya haritası");
    }

    #[test]
    fn month_year_and_relative() {
        let p = parse_query("mart 2026 tarihli sözleşme", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 3, 1)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 4, 1)));
        assert_eq!(p.text, "tarihli sözleşme");
        let p = parse_query("son 3 ay excel", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 6, 4)));
        assert_eq!(p.filters.ext, vec!["xlsx", "xls", "csv"]);
        assert_eq!(p.text, "");
        let p = parse_query("son üç hafta", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 8, 12)));
        let p = parse_query("bugün indirdiğim", today());
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 9, 2)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 9, 3)));
        let p = parse_query("geçen hafta", today()); // 2 Eyl 2026 Çarşamba → bu hafta 31 Ağu; geçen hafta 24-31 Ağu
        assert_eq!(p.filters.modified_after_ms, Some(ms(2026, 8, 24)));
        assert_eq!(p.filters.modified_before_ms, Some(ms(2026, 8, 31)));
    }

    #[test]
    fn size_and_kind() {
        let p = parse_query("10 mb'den büyük videolar", today());
        assert_eq!(p.filters.size_min, Some(10 * 1024 * 1024));
        assert_eq!(p.filters.kinds, vec!["video"]);
        assert_eq!(p.text, "");
        let p = parse_query(">1gb arşiv", today());
        assert_eq!(p.filters.size_min, Some(1024 * 1024 * 1024));
        assert_eq!(p.filters.kinds, vec!["archive"]);
        let p = parse_query("100 kb'den küçük png'ler", today());
        assert_eq!(p.filters.size_max, Some(100 * 1024));
        assert_eq!(p.filters.ext, vec!["png"]);
    }

    #[test]
    fn path_hint_and_photos() {
        let p = parse_query("Downloads'taki ekran görüntüleri", today());
        assert_eq!(p.root_hints, vec!["Downloads"]);
        assert_eq!(p.filters.path_prefix_fold.as_deref(), Some("downloads"));
        assert_eq!(p.text, "ekran görüntüleri");
        let p = parse_query("Belgeler klasöründe kira sözleşmesi", today());
        assert_eq!(p.root_hints, vec!["Belgeler"]);
        assert_eq!(p.text, "kira sözleşmesi");
        assert_eq!(p.category_hints, vec!["sözleşme"]);
        let p = parse_query("İstanbul ofis fotoğrafları", today());
        assert_eq!(p.filters.kinds, vec!["image"]);
        assert_eq!(p.text, "İstanbul ofis");
    }

    #[test]
    fn plain_query_untouched() {
        let p = parse_query("kredi faizini hesaplayan tablo", today());
        assert_eq!(p.text, "kredi faizini hesaplayan tablo");
        assert!(p.filters.ext.is_empty() && p.filters.modified_after_ms.is_none());
        assert_eq!(p.category_hints, vec!["tablo_veri"]);
        let p = parse_query("pdf dosyaları", today());
        assert_eq!(p.text, "");
        assert_eq!(p.filters.ext, vec!["pdf"]);
    }
}

