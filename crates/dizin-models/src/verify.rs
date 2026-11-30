//! Model dosyası doğrulama: varlık, boyut, SHA-256.

use crate::manifest::ModelSpec;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelStatus {
    Missing,
    SizeMismatch { expected: u64, actual: u64 },
    HashMismatch { expected: String, actual: String },
    Ok,
}

impl ModelStatus {
    pub fn is_ok(&self) -> bool {
        matches!(self, ModelStatus::Ok)
    }
}

pub fn sha256_file(path: &Path) -> anyhow::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// `check_hash=false` yalnızca boyut kontrolü yapar (hızlı yol); `true` tam SHA-256 hesaplar.
pub fn verify(models_dir: &Path, spec: &ModelSpec, check_hash: bool) -> anyhow::Result<ModelStatus> {
    let path = models_dir.join(&spec.file);
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(_) => return Ok(ModelStatus::Missing),
    };
    if meta.len() != spec.size {
        return Ok(ModelStatus::SizeMismatch { expected: spec.size, actual: meta.len() });
    }
    if check_hash {
        let actual = sha256_file(&path)?;
        if actual != spec.sha256 {
            return Ok(ModelStatus::HashMismatch { expected: spec.sha256.clone(), actual });
        }
    }
    Ok(ModelStatus::Ok)
}
