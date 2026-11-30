//! Bir klasörden temsili, tekrarlanabilir örneklem. Belge uzantıları 2× ağırlıklı (kalite testi belge odaklı).

use anyhow::{Result, bail};
use dizin_core::text::tr_fold;
use rand::seq::SliceRandom;
use rand::{SeedableRng, rngs::StdRng};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct SampleFile {
    pub path: PathBuf,
    pub rel: String,
    pub name: String,
    pub ext: Option<String>,
    pub size: u64,
    pub mtime: i64,
}

const SKIP_DIRS: &[&str] = &["node_modules", ".git", "target", "__MACOSX", ".venv", "Library", "dist", "build"];
const DOC_EXT: &[&str] = &["pdf", "docx", "doc", "pptx", "xlsx", "csv", "txt", "md", "json", "sql", "udf", "rtf", "odt", "xml", "html"];
const MAX_BYTES: u64 = 200 * 1024 * 1024;

pub fn list_files(root: &Path, max_depth: usize) -> Vec<SampleFile> {
    walkdir::WalkDir::new(root)
        .max_depth(max_depth)
        .into_iter()
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            !(n.starts_with('.') || (e.file_type().is_dir() && SKIP_DIRS.contains(&n.as_ref())))
        })
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if meta.len() == 0 || meta.len() > MAX_BYTES {
                return None;
            }
            let path = e.path().to_path_buf();
            let name = path.file_name()?.to_string_lossy().to_string();
            let ext = path.extension().map(|x| x.to_string_lossy().to_ascii_lowercase());
            let rel = path.strip_prefix(root).ok()?.to_string_lossy().to_string();
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            Some(SampleFile { path, rel, name, ext, size: meta.len(), mtime })
        })
        .collect()
}

/// `must_include`: katlanmış (tr_fold) alt dizeler; eşleşen dosyalar (kalıp başına en fazla 3) örnekleme kesin dahil edilir.
pub fn sample_folder(root: &Path, limit: usize, seed: u64, must_include: &[String], max_depth: usize) -> Result<Vec<SampleFile>> {
    let all = list_files(root, max_depth.max(1));
    if all.is_empty() {
        bail!("klasörde dosya yok: {}", root.display());
    }
    let mut forced: Vec<SampleFile> = Vec::new();
    let mut rest: Vec<SampleFile> = Vec::new();
    let mut per_pat: HashMap<&str, usize> = HashMap::new();
    for f in all {
        let folded = tr_fold(&f.rel);
        if let Some(p) = must_include.iter().find(|p| folded.contains(p.as_str())) {
            let c = per_pat.entry(p.as_str()).or_insert(0);
            if *c < 3 {
                *c += 1;
                forced.push(f);
                continue;
            }
        }
        rest.push(f);
    }
    let remaining = limit.saturating_sub(forced.len());
    let mut rng = StdRng::seed_from_u64(seed);
    let mut out = forced;
    out.extend(stratified(rest, remaining, &mut rng));
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

/// Uzantıya göre orantılı (belgeler 2× ağırlıklı) tekrarlanabilir örneklem.
fn stratified(all: Vec<SampleFile>, limit: usize, rng: &mut StdRng) -> Vec<SampleFile> {
    if all.len() <= limit {
        return all;
    }
    let mut groups: BTreeMap<String, Vec<SampleFile>> = BTreeMap::new();
    for f in all {
        groups.entry(f.ext.clone().unwrap_or_else(|| "(yok)".into())).or_default().push(f);
    }
    let weight = |ext: &str| if DOC_EXT.contains(&ext) { 2.0 } else { 1.0 };
    let total_w: f64 = groups.iter().map(|(k, v)| weight(k) * v.len() as f64).sum();
    let mut quotas: Vec<(String, usize)> = groups
        .iter()
        .map(|(k, v)| (k.clone(), ((limit as f64) * weight(k) * v.len() as f64 / total_w).round() as usize))
        .collect();
    quotas.sort_by_key(|(k, _)| std::cmp::Reverse(groups[k].len()));
    for _ in 0..1000 {
        let sum: usize = quotas.iter().map(|q| q.1).sum();
        if sum == limit {
            break;
        }
        if sum < limit {
            if let Some(q) = quotas.iter_mut().find(|q| groups[&q.0].len() > q.1) {
                q.1 += 1;
            } else {
                break;
            }
        } else if let Some(q) = quotas.iter_mut().rev().find(|q| q.1 > 0) {
            q.1 -= 1;
        }
    }
    let mut out = Vec::with_capacity(limit);
    for (k, n) in quotas {
        let v = groups.get_mut(&k).unwrap();
        v.shuffle(rng);
        let n = n.min(v.len());
        out.extend(v.drain(..n));
    }
    out
}
