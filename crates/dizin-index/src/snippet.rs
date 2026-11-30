//! Orijinal metinden (diakritikli) snippet üretimi. FTS katlanmış sütunları indekslediği için
//! `snippet()`'in çıktısı katlanmış olurdu; burada eşleşme katlanmış kopyada bulunur, aralık orijinale eşlenir.

use dizin_core::text::tr_fold;

/// Her karakteri tek tek katlar; `map[i]` = katlanmış i. karakterin orijinaldeki karakter indeksi.
fn fold_with_map(original: &str) -> (String, Vec<usize>) {
    let mut folded = String::with_capacity(original.len());
    let mut map = Vec::with_capacity(original.len());
    let mut buf = [0u8; 4];
    for (i, ch) in original.chars().enumerate() {
        let f = tr_fold(ch.encode_utf8(&mut buf));
        for fc in f.chars() {
            folded.push(fc);
            map.push(i);
        }
    }
    (folded, map)
}

/// Katlanmış sorgu token'larından ilkinin geçtiği yerin çevresinden `radius` karakterlik pencere.
/// Eşleşme yoksa `None`.
pub fn make_snippet(original: &str, folded_tokens: &[String], radius: usize) -> Option<String> {
    if original.is_empty() || folded_tokens.is_empty() {
        return None;
    }
    let (folded, map) = fold_with_map(original);
    let folded_chars: Vec<char> = folded.chars().collect();
    // En erken eşleşme (karakter indeksi)
    let mut best: Option<(usize, usize)> = None; // (folded start, token len)
    for tok in folded_tokens {
        if tok.is_empty() {
            continue;
        }
        if let Some(byte_pos) = folded.find(tok.as_str()) {
            let start = folded[..byte_pos].chars().count();
            let len = tok.chars().count();
            if best.map(|(s, _)| start < s).unwrap_or(true) {
                best = Some((start, len));
            }
        }
    }
    let (start, len) = best?;
    let end = (start + len).min(folded_chars.len());
    let win_start = start.saturating_sub(radius);
    let win_end = (end + radius).min(folded_chars.len());
    let orig: Vec<char> = original.chars().collect();
    let o_start = map.get(win_start).copied().unwrap_or(0);
    let o_end = map.get(win_end.saturating_sub(1)).map(|i| i + 1).unwrap_or(orig.len()).min(orig.len());
    let mut out = String::new();
    if o_start > 0 {
        out.push('…');
    }
    let piece: String = orig[o_start..o_end].iter().collect();
    out.push_str(&piece.split_whitespace().collect::<Vec<_>>().join(" "));
    if o_end < orig.len() {
        out.push('…');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_keeps_original_diacritics() {
        let text = "Bu belge bir KİRA SÖZLEŞMESİ örneğidir ve aylık kira bedeli 25.000 TL olarak belirlenmiştir.";
        let s = make_snippet(text, &["sozlesme".into()], 12).unwrap();
        assert!(s.contains("SÖZLEŞMESİ"), "{s}");
        assert!(s.starts_with('…') && s.ends_with('…'));
    }

    #[test]
    fn snippet_handles_dotless_i_and_nfd() {
        let text = "Ilık su ile yıkayın"; // "Ilık" → ilik
        assert!(make_snippet(text, &["ilik".into()], 5).unwrap().contains("Ilık"));
        let nfd = "Bilirkis\u{327}ilik u\u{308}creti"; // NFD ş, ü
        assert!(make_snippet(nfd, &["ucreti".into()], 3).unwrap().contains("creti"));
    }

    #[test]
    fn no_match_returns_none() {
        assert!(make_snippet("merhaba dünya", &["fatura".into()], 5).is_none());
    }
}
