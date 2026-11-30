//! Arama katmanı. Faz 1: kural tabanlı doğal dil filtre ayrıştırıcı (spec v0.2 §9.2).
//! Faz 2: hibrit sıralama — FTS5 + sqlite-vec KNN, ağırlıklı RRF (§9.1). Sorgu embedding'i dışarıdan gelir (`dizin-ai`).
//! LLM bu katmanda kullanılmaz; anlamsal metin asla yeniden yazılmaz, yalnızca yakalanan ifadeler çıkarılır.

pub mod hybrid;
pub mod parse;

pub use hybrid::{HybridHit, HybridWeights, recency, search_hybrid};
pub use parse::{Chip, ChipKind, ParsedQuery, parse_query};
