//! İndeksleme ve AI pipeline'ı: CLI ve Tauri uygulamasının ortak katmanı (spec v0.2 §8).
//! `index`: tarama → upsert → çıkarma kuyruğu. `ai`: kural etiketleri, embedding ve LLM etiket kuyrukları, sidecar oturumu.

pub mod ai;
pub mod cancel;
pub mod dupes;
pub mod index;
pub mod organize;

pub use ai::{AiSession, SidecarInfo, discover_sidecar, remove_sidecar_info, write_sidecar_info, apply_rule_label, backfill_ai_jobs, drain_embed_queue, drain_label_queue, embed_query, parse_profile, profile_name, queue_line};
pub use cancel::{Cancel, Cancelled, was_cancelled};
pub use dupes::{DupGroup, find_exact, find_near_docs, jaro_winkler, name_stem};
pub use organize::{OrganizeParams, Proposal};
pub use index::{IndexReport, drain_extract_queue, kind_str, quick_hash, run_extract_job, scan_into_index, scan_into_index_with, upsert_path};
