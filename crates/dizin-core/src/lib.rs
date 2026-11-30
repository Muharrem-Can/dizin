//! Dizin çekirdek tipleri: kategori, kural motoru, profil, yollar, Türkçe metin yardımcıları.

pub mod category;
pub mod paths;
pub mod power;
pub mod profile;
pub mod text;

pub use category::{Category, RuleMatch, classify_by_rules};
pub use profile::Profile;
