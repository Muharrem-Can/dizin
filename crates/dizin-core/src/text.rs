//! Türkçe'ye duyarlı metin yardımcıları.
//! `str::to_lowercase` `I` → `i` yapar; Türkçe'de `I` → `ı`, `İ` → `i` olmalı.
//! macOS (APFS/HFS+) dosya adlarını NFD döndürebilir ("ş" = "s" + U+0327); tüm karşılaştırmalar NFC üzerinden yapılır (spec §7, §12).

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// NFC normalize eder (dosya adları ve sorgular için tek giriş noktası).
pub fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// Türkçe locale ile küçük harfe çevirir (önce NFC).
pub fn tr_lowercase(s: &str) -> String {
    let s = nfc(s);
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'I' => out.push('ı'),
            'İ' => out.push('i'),
            _ => out.extend(ch.to_lowercase()),
        }
    }
    out
}

/// Küçük harfe çevirip Türkçe harfleri ASCII'ye katlar (ı→i, ş→s, ğ→g, ü→u, ö→o, ç→c), kalan birleşik işaretleri atar.
/// FTS5 `remove_diacritics 2` noktasız ı'yı katlamaz; bu fonksiyon o boşluğu kapatır.
pub fn tr_fold(s: &str) -> String {
    tr_lowercase(s)
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .map(|c| match c {
            'ı' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            'â' => 'a',
            'î' => 'i',
            'û' => 'u',
            _ => c,
        })
        .collect()
}

/// Hafif Türkçe ek kırpma (spec §9.3). Yalnızca FTS tarafında, indeks ve sorguya simetrik uygulanır;
/// "beyannamesi" → "beyannam", "velayetin" → "velayet", "davası" → "dava". Kök en az 4 karakter kalır; girdi katlanmış olmalı.
pub fn tr_stem(token: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "lerinden", "larindan", "lerinin", "larinin", "lerine", "larina", "lerini", "larini", "lerde", "larda", "lerden", "lardan",
        "leri", "lari", "lere", "lara", "ler", "lar", "nden", "ndan", "nde", "nda", "nin", "nun", "sine", "sina", "sini",
        "yle", "yla", "yi", "yu", "ye", "ya", "den", "dan", "ten", "tan", "de", "da", "te", "ta", "le", "la", "si", "su",
        "in", "un", "im", "um", "e", "a", "i", "u",
    ];
    if token.chars().any(|c| c.is_ascii_digit()) {
        return token.to_string();
    }
    let mut t = token.to_string();
    loop {
        let mut stripped = false;
        for suf in SUFFIXES {
            if t.len() > suf.len() && t.ends_with(suf) && t.chars().count() - suf.chars().count() >= 4 {
                t.truncate(t.len() - suf.len());
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    t
}

/// Metni FTS için hazırlar: NFC + katlama + token'lara ayırma (alfanümerik olmayan her şey ayırıcı) + kök kırpma.
/// Sonuç boşlukla ayrılmış kökler; indeks (name/title/text/path) ve sorgu aynı fonksiyondan geçer.
pub fn fold_stem(s: &str) -> String {
    tr_fold(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(tr_stem)
        .collect::<Vec<_>>()
        .join(" ")
}

/// En fazla `max` karakter (byte değil) döndürür; karakter sınırında keser.
pub fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// LLM çıktısı için beyaz liste: kontrol karakterleri ve yol ayırıcıları temizler, boşlukları sadeleştirir, uzunluğu sınırlar.
pub fn sanitize_label(s: &str, max: usize) -> String {
    let cleaned: String = s
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&joined, max).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_lowercase() {
        assert_eq!(tr_lowercase("ISPARTA İSTANBUL"), "ısparta istanbul");
        assert_eq!(tr_fold("Sözleşme ILIK"), "sozlesme ilik");
    }

    #[test]
    fn nfd_filenames_fold_like_nfc() {
        // "Bilirkişilik" NFD: s + U+0327, i + U+0307
        let nfd = "Bilirkis\u{327}ilik As\u{327}gari I\u{307}";
        assert_eq!(tr_fold(nfd), "bilirkisilik asgari i");
        assert_eq!(tr_fold("Bilirkişilik Aşgari İ"), "bilirkisilik asgari i");
        assert_eq!(nfc("s\u{327}"), "ş");
    }

    #[test]
    fn stemming_is_symmetric_and_conservative() {
        assert!("beyanname".starts_with(&tr_stem("beyannamesi")));
        assert_eq!(tr_stem("beyannamesi"), tr_stem("beyanname"));
        assert_eq!(tr_stem("velayetin"), "velayet");
        assert_eq!(tr_stem("davasi"), "dava");
        assert_eq!(tr_stem("kira"), "kira");
        assert_eq!(tr_stem("evraki"), "evrak");
        assert_eq!(tr_stem("2026"), "2026");
        assert_eq!(fold_stem("Kira Sözleşmesi_v3 (2025).pdf"), fold_stem("kira sözleşme v3 2025 pdf"));
    }

    #[test]
    fn truncation_respects_char_boundary() {
        assert_eq!(truncate_chars("şğü", 2), "şğ");
        assert_eq!(truncate_chars("ab", 5), "ab");
    }

    #[test]
    fn sanitize_removes_paths() {
        assert_eq!(sanitize_label("  Kira / Sözleşme:  2025 \n", 60), "Kira Sözleşme 2025");
    }
}
