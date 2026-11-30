//! Hibrit arama: FTS5 (BM25) + sqlite-vec KNN adaylarının ağırlıklı Reciprocal Rank Fusion ile birleşimi (spec v0.2 §9.1).
//! Skorlar değil sıralar birleştirilir (cosine ve BM25 farklı ölçeklerde). Filtreler füzyondan ÖNCE iki listeye de uygulanır.
//! Sorgu vektörünü üretmek bu katmanın işi değil (`dizin-ai`); `query_vec` None ise yalnızca FTS + yenilik.

use dizin_core::text::{fold_stem, truncate_chars};
use dizin_index::snippet::make_snippet;
use dizin_index::{FileRow, Index, SearchFilters, SearchOptions, now_ms};
use serde::Serialize;
use std::collections::HashMap;

/// FTS aday sayısı (spec §9.1: ilk 200).
pub const FTS_CANDIDATES: usize = 200;
/// KNN aday sayısı; filtre varken aday havuzu daralmasın diye iki katı alınır ve sonra filtrelenir.
pub const VEC_CANDIDATES: usize = 200;
pub const VEC_CANDIDATES_FILTERED: usize = 400;
/// Bu kadar veya daha az token'lı sorgu "kısa" sayılır (muhtemelen dosya adı) → BM25 ağırlığı baskın.
pub const SHORT_QUERY_TOKENS: usize = 2;

/// Ağırlıklı RRF parametreleri (spec §9.1). `kullanım` bonusu (son açılma) henüz yok.
#[derive(Debug, Clone, Copy)]
pub struct HybridWeights {
    pub w_vec: f64,
    pub w_bm25: f64,
    /// Kısa sorgu (≤ `SHORT_QUERY_TOKENS` token) ağırlıkları
    pub w_vec_short: f64,
    pub w_bm25_short: f64,
    /// RRF sabiti
    pub k: f64,
    /// Yenilik bonusu katsayısı; bonus = w_recency · recency / k
    pub w_recency: f64,
    /// Yenilik yarı ömrü (gün)
    pub half_life_days: f64,
}

impl Default for HybridWeights {
    fn default() -> Self {
        Self { w_vec: 0.65, w_bm25: 0.35, w_vec_short: 0.45, w_bm25_short: 0.55, k: 60.0, w_recency: 0.10, half_life_days: 90.0 }
    }
}

impl HybridWeights {
    /// Sorgu uzunluğuna göre etkin (w_vec, w_bm25) çifti.
    pub fn for_tokens(&self, token_count: usize) -> (f64, f64) {
        if token_count <= SHORT_QUERY_TOKENS { (self.w_vec_short, self.w_bm25_short) } else { (self.w_vec, self.w_bm25) }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HybridHit {
    pub file: FileRow,
    pub title: Option<String>,
    pub snippet: Option<String>,
    /// RRF skoru (büyük = iyi)
    pub score: f64,
    /// FTS listesindeki sıra (1 tabanlı); listede yoksa None. Yalnızca-filtre listelemesinde de None (BM25 anlamsız).
    pub rank_fts: Option<usize>,
    /// KNN listesindeki (filtre sonrası) sıra, 1 tabanlı
    pub rank_vec: Option<usize>,
    pub bm25: Option<f64>,
    /// KNN uzaklığı (L2; normalize vektörlerde cosine ile aynı sıra)
    pub distance: Option<f32>,
}

/// Yenilik: 0.5^(yaş_gün / yarı_ömür) ∈ (0, 1]; gelecek tarihli mtime 1 sayılır.
pub fn recency(mtime_ms: i64, now_ms: i64, half_life_days: f64) -> f64 {
    if half_life_days <= 0.0 {
        return 0.0;
    }
    let age_days = (now_ms - mtime_ms).max(0) as f64 / 86_400_000.0;
    0.5f64.powf(age_days / half_life_days)
}

fn has_filters(f: &SearchFilters) -> bool {
    !f.ext.is_empty()
        || !f.kinds.is_empty()
        || f.modified_after_ms.is_some()
        || f.modified_before_ms.is_some()
        || f.size_min.is_some()
        || f.size_max.is_some()
        || f.path_prefix_fold.is_some()
        || f.root_id.is_some()
        || !f.categories.is_empty()
}

struct Candidate {
    file: FileRow,
    title: Option<String>,
    snippet: Option<String>,
    rank_fts: Option<usize>,
    rank_vec: Option<usize>,
    bm25: Option<f64>,
    distance: Option<f32>,
}

/// FTS (200 aday) + KNN (filtre varsa 400, yoksa 200 aday; `get_files_filtered` ile elenir) → ağırlıklı RRF:
/// `skor = w_vec/(k+rank_vec) + w_bm25/(k+rank_fts) + w_recency·recency/k`. Yalnızca bir listede olan aday diğer
/// terimden 0 alır. `query_vec` None → yalnızca FTS + yenilik. `text` boşsa FTS tarafı filtre listelemesidir
/// (mtime sırası; BM25 terimi yok, adaylar yalnızca yenilikle sıralanır).
pub fn search_hybrid(
    idx: &Index,
    text: &str,
    query_vec: Option<&[f32]>,
    filters: &SearchFilters,
    limit: usize,
    weights: &HybridWeights,
    fts_opts: &SearchOptions,
) -> anyhow::Result<Vec<HybridHit>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let folded = fold_stem(text);
    let tokens: Vec<String> = folded.split(' ').filter(|t| !t.is_empty()).map(String::from).collect();
    let list_mode = tokens.is_empty();
    let (w_vec, w_bm25) = weights.for_tokens(tokens.len());

    let mut cands: HashMap<i64, Candidate> = HashMap::new();
    let mut order: Vec<i64> = Vec::new(); // deterministik gezinme için ilk görülme sırası

    // 1) FTS adayları (boş metinde liste modu: filtreye uyanlar mtime'a göre)
    for (i, h) in idx.search_fts_opts(text, filters, FTS_CANDIDATES, fts_opts)?.into_iter().enumerate() {
        let (rank_fts, bm25) = if list_mode { (None, None) } else { (Some(i + 1), Some(h.bm25)) };
        order.push(h.file.id);
        cands.insert(h.file.id, Candidate { file: h.file, title: h.title, snippet: h.snippet, rank_fts, rank_vec: None, bm25, distance: None });
    }

    // 2) KNN adayları; filtre füzyondan önce uygulanır, sıra filtre sonrası yeniden verilir
    if let Some(qv) = query_vec {
        let k = if has_filters(filters) { VEC_CANDIDATES_FILTERED } else { VEC_CANDIDATES };
        let knn = idx.knn(qv, k)?;
        let ids: Vec<i64> = knn.iter().map(|(id, _)| *id).collect();
        let mut rows: HashMap<i64, FileRow> = idx.get_files_filtered(&ids, filters)?.into_iter().map(|f| (f.id, f)).collect();
        let mut rank = 0usize;
        for (id, dist) in knn {
            let Some(file) = rows.remove(&id) else { continue };
            rank += 1;
            match cands.get_mut(&id) {
                Some(c) => {
                    c.rank_vec = Some(rank);
                    c.distance = Some(dist);
                }
                None => {
                    order.push(id);
                    cands.insert(id, Candidate { file, title: None, snippet: None, rank_fts: None, rank_vec: Some(rank), bm25: None, distance: Some(dist) });
                }
            }
        }
    }

    // 3) Füzyon
    let now = now_ms();
    let score_of = |c: &Candidate| {
        let vec_term = c.rank_vec.map(|r| w_vec / (weights.k + r as f64)).unwrap_or(0.0);
        let fts_term = c.rank_fts.map(|r| w_bm25 / (weights.k + r as f64)).unwrap_or(0.0);
        vec_term + fts_term + weights.w_recency * recency(c.file.mtime_ms, now, weights.half_life_days) / weights.k
    };
    let mut scored: Vec<(f64, i64)> = order.iter().map(|id| (score_of(&cands[id]), *id)).collect();
    scored.sort_by(|(sa, ia), (sb, ib)| {
        sb.partial_cmp(sa).unwrap_or(std::cmp::Ordering::Equal).then_with(|| cands[ib].file.mtime_ms.cmp(&cands[ia].file.mtime_ms)).then_with(|| ia.cmp(ib))
    });

    // 4) İlk `limit` için snippet/başlık (vektörden gelenler için içerikten üretilir)
    let mut out = Vec::with_capacity(limit.min(scored.len()));
    for (score, id) in scored.into_iter().take(limit) {
        let mut c = cands.remove(&id).expect("aday haritada");
        if (c.snippet.is_none() || c.title.is_none())
            && let Some((title, text_excerpt)) = idx.get_content(id)?
        {
            if c.title.is_none() {
                c.title = title;
            }
            if c.snippet.is_none()
                && let Some(t) = text_excerpt.as_deref()
            {
                // Sorgu kökleri metinde geçmiyorsa (yalnızca vektörle geldi) içeriğin başını göster.
                c.snippet = make_snippet(t, &tokens, 60).or_else(|| {
                    let collapsed = t.split_whitespace().collect::<Vec<_>>().join(" ");
                    Some(truncate_chars(&collapsed, 120).to_string()).filter(|s| !s.is_empty())
                });
            }
        }
        out.push(HybridHit { file: c.file, title: c.title, snippet: c.snippet, score, rank_fts: c.rank_fts, rank_vec: c.rank_vec, bm25: c.bm25, distance: c.distance });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dizin_index::{ContentInput, FileInput};
    use std::path::Path;

    const DAY_MS: i64 = 86_400_000;

    fn setup() -> (Index, i64) {
        let idx = Index::open_in_memory().unwrap();
        let root = idx.add_root(Path::new("/tmp/dizin-hybrid-test")).unwrap().id;
        idx.ensure_vec_table(4).unwrap();
        (idx, root)
    }

    fn add(idx: &Index, root: i64, rel: &str, ext: &str, mtime: i64, text: Option<&str>, vec: Option<[f32; 4]>) -> i64 {
        let name = rel.rsplit('/').next().unwrap();
        let kind = if ext == "jpg" { "image" } else { "document" };
        let id = idx.upsert_file(root, &FileInput { rel_path: rel, name, ext: Some(ext), size: 10, mtime_ms: mtime, ctime_ms: None, inode: None, kind }, 1).unwrap().id();
        if let Some(t) = text {
            idx.set_content(id, &ContentInput { text_excerpt: Some(t.into()), ..Default::default() }).unwrap();
        }
        if let Some(v) = vec {
            idx.set_embedding(id, &v).unwrap();
        }
        id
    }

    fn ids(hits: &[HybridHit]) -> Vec<i64> {
        hits.iter().map(|h| h.file.id).collect()
    }

    /// 4 dosya: A hem FTS hem vektör, B yalnızca FTS, C yalnızca vektör, D hiçbiri.
    fn corpus(idx: &Index, root: i64) -> (i64, i64, i64, i64) {
        let now = now_ms();
        let a = add(idx, root, "fatura_2026.pdf", "pdf", now, Some("e-Arşiv fatura toplam 1.250 TL"), Some([1.0, 0.0, 0.0, 0.0]));
        let b = add(idx, root, "notlar.txt", "txt", now, Some("fatura ödemesi için not"), None);
        let c = add(idx, root, "resim.jpg", "jpg", now, Some("tatil fotoğrafı"), Some([0.8, 0.6, 0.0, 0.0]));
        let d = add(idx, root, "rapor.docx", "docx", now, Some("yıllık rapor"), None);
        (a, b, c, d)
    }

    #[test]
    fn both_lists_rank_first_and_metadata_is_filled() {
        let (idx, root) = setup();
        let (a, b, c, d) = corpus(&idx, root);
        let q = [1.0f32, 0.0, 0.0, 0.0];
        let hits = search_hybrid(&idx, "fatura", Some(&q), &SearchFilters::default(), 10, &HybridWeights::default(), &SearchOptions::default()).unwrap();
        assert_eq!(hits.len(), 3, "{:?}", ids(&hits));
        assert_eq!(hits[0].file.id, a, "her iki listede olan ilk sırada");
        assert_eq!((hits[0].rank_fts, hits[0].rank_vec), (Some(1), Some(1)));
        assert!(hits[0].bm25.is_some() && hits[0].distance.is_some());
        assert!(ids(&hits).contains(&b) && ids(&hits).contains(&c) && !ids(&hits).contains(&d));
        let hc = hits.iter().find(|h| h.file.id == c).unwrap();
        assert_eq!((hc.rank_fts, hc.rank_vec), (None, Some(2)));
        assert_eq!(hc.snippet.as_deref(), Some("tatil fotoğrafı"), "vektör adayı için içerikten snippet");
        let hb = hits.iter().find(|h| h.file.id == b).unwrap();
        assert!(hb.snippet.as_deref().unwrap().contains("fatura"));
        assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
        // limit uygulanır
        assert_eq!(search_hybrid(&idx, "fatura", Some(&q), &SearchFilters::default(), 1, &HybridWeights::default(), &SearchOptions::default()).unwrap().len(), 1);
    }

    #[test]
    fn filters_drop_vector_candidates_before_fusion() {
        let (idx, root) = setup();
        let (a, _b, c, _d) = corpus(&idx, root);
        let q = [1.0f32, 0.0, 0.0, 0.0];
        let f = SearchFilters { ext: vec!["pdf".into()], ..Default::default() };
        let hits = search_hybrid(&idx, "fatura", Some(&q), &f, 10, &HybridWeights::default(), &SearchOptions::default()).unwrap();
        assert_eq!(ids(&hits), vec![a]);
        assert!(!ids(&hits).contains(&c));
        // Yalnızca filtre (boş metin) + vektör: pdf'ler; A vektörle önde, listedekiler yenilikle
        let hits = search_hybrid(&idx, "", Some(&q), &f, 10, &HybridWeights::default(), &SearchOptions::default()).unwrap();
        assert_eq!(hits[0].file.id, a);
        assert_eq!(hits[0].rank_fts, None);
        // Filtre + vektör, kind filtresi: yalnızca görsel → C tek başına
        let f = SearchFilters { kinds: vec!["image".into()], ..Default::default() };
        let hits = search_hybrid(&idx, "fatura", Some(&q), &f, 10, &HybridWeights::default(), &SearchOptions::default()).unwrap();
        assert_eq!(ids(&hits), vec![c]);
        assert_eq!(hits[0].rank_vec, Some(1), "sıra filtre sonrası yeniden verilir");
    }

    #[test]
    fn without_query_vec_only_fts() {
        let (idx, root) = setup();
        let (a, b, c, _d) = corpus(&idx, root);
        let hits = search_hybrid(&idx, "fatura", None, &SearchFilters::default(), 10, &HybridWeights::default(), &SearchOptions::default()).unwrap();
        assert_eq!(ids(&hits), vec![a, b]);
        assert!(hits.iter().all(|h| h.rank_vec.is_none() && h.distance.is_none()));
        assert!(!ids(&hits).contains(&c));
        // Hiç eşleşme yok → boş
        assert!(search_hybrid(&idx, "zümrüt", None, &SearchFilters::default(), 10, &HybridWeights::default(), &SearchOptions::default()).unwrap().is_empty());
    }

    #[test]
    fn short_query_favors_bm25_long_query_favors_vector() {
        let (idx, root) = setup();
        let now = now_ms();
        // X: FTS 1. (ad eşleşmesi), vektör 2. — Y: vektör 1., FTS 2.
        let x = add(&idx, root, "fatura.pdf", "pdf", now, Some("fatura toplam tutar 100"), Some([0.8, 0.6, 0.0, 0.0]));
        let y = add(&idx, root, "y.pdf", "pdf", now, Some("fatura toplam tutar 200 ekstra"), Some([1.0, 0.0, 0.0, 0.0]));
        let q = [1.0f32, 0.0, 0.0, 0.0];
        let w = HybridWeights::default();
        let hits = search_hybrid(&idx, "fatura", Some(&q), &SearchFilters::default(), 10, &w, &SearchOptions::default()).unwrap();
        assert_eq!((hits[0].rank_fts, hits[0].rank_vec), (Some(1), Some(2)), "kurgu: X FTS'te önde");
        assert_eq!(ids(&hits), vec![x, y], "kısa sorguda bm25 baskın");
        let hits = search_hybrid(&idx, "fatura toplam tutar", Some(&q), &SearchFilters::default(), 10, &w, &SearchOptions::default()).unwrap();
        assert_eq!(ids(&hits), vec![y, x], "uzun sorguda vektör baskın");
        // Kısa sorgu ağırlıkları çevrilirse sıra da çevrilir
        let w2 = HybridWeights { w_vec_short: 0.65, w_bm25_short: 0.35, ..w };
        let hits = search_hybrid(&idx, "fatura", Some(&q), &SearchFilters::default(), 10, &w2, &SearchOptions::default()).unwrap();
        assert_eq!(ids(&hits), vec![y, x]);
    }

    #[test]
    fn recency_bonus_breaks_ties_toward_newer_file() {
        let (idx, root) = setup();
        let now = now_ms();
        let old = add(&idx, root, "fatura_a.pdf", "pdf", now - 730 * DAY_MS, Some("fatura toplam"), None);
        let new = add(&idx, root, "fatura_b.pdf", "pdf", now, Some("fatura toplam"), None);
        let hits = search_hybrid(&idx, "fatura", None, &SearchFilters::default(), 10, &HybridWeights::default(), &SearchOptions::default()).unwrap();
        assert_eq!(ids(&hits), vec![new, old]);
        // Yenilik kapalıyken FTS sırası (eşit bm25) belirler; bonus yalnızca yeniyi öne alır
        let hits_fts = idx.search_fts("fatura", &SearchFilters::default(), 10).unwrap();
        assert!((hits_fts[0].bm25 - hits_fts[1].bm25).abs() < 1e-9, "kurgu: bm25 eşit");
        let w0 = HybridWeights { w_recency: 0.0, ..Default::default() };
        let hits = search_hybrid(&idx, "fatura", None, &SearchFilters::default(), 10, &w0, &SearchOptions::default()).unwrap();
        assert_eq!(ids(&hits), vec![hits_fts[0].file.id, hits_fts[1].file.id]);
        // recency fonksiyonu: yarı ömürde 0.5, gelecek 1.0
        assert!((recency(now - 90 * DAY_MS, now, 90.0) - 0.5).abs() < 1e-9);
        assert_eq!(recency(now + DAY_MS, now, 90.0), 1.0);
    }
}
