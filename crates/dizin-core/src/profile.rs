//! Çalışma profilleri (spec §6.2).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    /// Model yok: metadata + FTS5.
    Klasik,
    /// < 8 GB RAM veya çok yavaş CPU: EmbeddingGemma 256-dim + Qwen3.5-0.8B; küme adı şablonla.
    Ultralite,
    /// ≥ 8 GB RAM: EmbeddingGemma 256-dim + Qwen3.5-2B (Faz 0 kararı, ADR-0002).
    Lite,
    /// ≥ 16 GB RAM: EmbeddingGemma 768-dim + Qwen3.5-2B.
    Plus,
}

impl Profile {
    pub fn detect(total_ram_bytes: u64) -> Profile {
        const GB: u64 = 1 << 30;
        if total_ram_bytes >= 16 * GB {
            Profile::Plus
        } else if total_ram_bytes >= 8 * GB {
            Profile::Lite
        } else if total_ram_bytes >= 6 * GB {
            Profile::Ultralite
        } else {
            Profile::Klasik
        }
    }

    pub fn embed_dim(self) -> usize {
        match self {
            Profile::Plus => 768,
            _ => 256,
        }
    }

    pub fn chat_model(self) -> Option<&'static str> {
        match self {
            Profile::Klasik => None,
            Profile::Ultralite => Some("qwen3.5-0.8b"),
            Profile::Lite | Profile::Plus => Some("qwen3.5-2b"),
        }
    }

    pub fn embed_model(self) -> Option<&'static str> {
        match self {
            Profile::Klasik => None,
            _ => Some("embeddinggemma-300m"),
        }
    }
}
