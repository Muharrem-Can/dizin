//! AI katmanı: sidecar istemcisi (embedding + JSON şemalı chat) ve dar görevler (etiket, küme adı, sorgu ayrıştırma).
//! LLM burada yalnızca JSON üretir; hiçbir çıktı doğrudan eylem üretmez (spec §4 ilke 2, §14).

pub mod client;
pub mod tasks;

pub use client::{AiClient, ChatStats, DocChunks, DocInput, average_normalize, cosine, split_chunks, truncate_normalize, ChatMessage};
pub use tasks::{ClusterName, FileCtx, LabelOut, QueryFilters, RepFile, label_file, name_cluster, parse_query, template_cluster_name, InvoiceFacts, extract_invoice};
