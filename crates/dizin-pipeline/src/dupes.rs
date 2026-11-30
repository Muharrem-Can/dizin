//! Yinelenen dosyalar (spec v0.2 §10.3): (1) boyut eşleşenler → tam blake3 → birebir kopyalar;
//! (3) belgelerde cosine ≥ 0,96 ve ad benzerliği (Jaro-Winkler ≥ 0,8) → sürüm aileleri. (2) görsel pHash: v1.1 (extract'te pHash yok).

use anyhow::Result;
use dizin_core::text::tr_fold;
use dizin_index::{FileRow, Index};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::Read;

#[derive(Debug, Clone, Serialize)]
pub struct DupGroup {
    /// exact | near_doc
    pub kind: String,
    pub files: Vec<FileRow>,
    pub reason: String,
    /// Bir kopya tutulursa kazanılacak alan
    pub wasted_bytes: u64,
}

pub fn full_hash(path: &std::path::Path) -> Option<[u8; 32]> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(*h.finalize().as_bytes())
}

/// Birebir kopyalar: aynı boyut → tam hash eşitliği. Gruplar mtime'a göre (en eski önce) sıralı.
pub fn find_exact(idx: &Index, root_id: Option<i64>, mut progress: impl FnMut(usize, usize)) -> Result<Vec<DupGroup>> {
    let groups = idx.size_groups(root_id)?;
    let total: usize = groups.iter().map(|g| g.len()).sum();
    let mut done = 0usize;
    let mut out = Vec::new();
    for g in groups {
        let mut by_hash: HashMap<[u8; 32], Vec<FileRow>> = HashMap::new();
        for f in g {
            if let Some(h) = full_hash(&f.abs_path()) {
                by_hash.entry(h).or_default().push(f);
            }
            done += 1;
            progress(done, total);
        }
        for (_, files) in by_hash {
            if files.len() > 1 {
                let size = files[0].size;
                out.push(DupGroup { kind: "exact".into(), reason: format!("{} birebir kopya", files.len()), wasted_bytes: size * (files.len() as u64 - 1), files });
            }
        }
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.wasted_bytes));
    Ok(out)
}

/// Jaro-Winkler benzerliği (0..1).
pub fn jaro_winkler(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let window = (a.len().max(b.len()) / 2).saturating_sub(1);
    let mut a_m = vec![false; a.len()];
    let mut b_m = vec![false; b.len()];
    let mut matches = 0usize;
    for (i, ca) in a.iter().enumerate() {
        let lo = i.saturating_sub(window);
        let hi = (i + window + 1).min(b.len());
        for j in lo..hi {
            if !b_m[j] && b[j] == *ca {
                a_m[i] = true;
                b_m[j] = true;
                matches += 1;
                break;
            }
        }
    }
    if matches == 0 {
        return 0.0;
    }
    let mut t = 0usize;
    let mut k = 0usize;
    for (i, &m) in a_m.iter().enumerate() {
        if !m {
            continue;
        }
        while !b_m[k] {
            k += 1;
        }
        if a[i] != b[k] {
            t += 1;
        }
        k += 1;
    }
    let m = matches as f64;
    let jaro = (m / a.len() as f64 + m / b.len() as f64 + (m - t as f64 / 2.0) / m) / 3.0;
    let prefix = a.iter().zip(&b).take(4).take_while(|(x, y)| x == y).count() as f64;
    jaro + prefix * 0.1 * (1.0 - jaro)
}

/// Dosya adı gövdesi (uzantısız, "(1)", "kopyası", "final", "v2" gibi ekler atılmış, katlanmış).
pub fn name_stem(name: &str) -> String {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let f = tr_fold(stem);
    let mut s = f.as_str().trim().to_string();
    for suf in [" kopyasi", " copy", "-final", " final", "_final", " son", "-son"] {
        if let Some(x) = s.strip_suffix(suf) {
            s = x.to_string();
        }
    }
    // "(1)", "(2)" ekleri ve "v2/_v3" sürüm ekleri
    while let Some(i) = s.rfind(" (") {
        if s.ends_with(')') && s[i + 2..s.len() - 1].chars().all(|c| c.is_ascii_digit()) {
            s.truncate(i);
        } else {
            break;
        }
    }
    s.trim().to_string()
}

/// Sürüm aileleri: belge türü, cosine ≥ `cos_min`, ad benzerliği ≥ `name_min`. Gruplar birleşik bileşenlerdir.
pub fn find_near_docs(idx: &Index, root_id: Option<i64>, cos_min: f32, name_min: f64, mut progress: impl FnMut(usize, usize)) -> Result<Vec<DupGroup>> {
    let ids = idx.ids_with_embedding(Some("document"), root_id)?;
    let total = ids.len();
    let mut parent: HashMap<i64, i64> = ids.iter().map(|&i| (i, i)).collect();
    fn find(p: &mut HashMap<i64, i64>, x: i64) -> i64 {
        let mut r = x;
        while p[&r] != r {
            r = p[&r];
        }
        let mut c = x;
        while p[&c] != r {
            let n = p[&c];
            p.insert(c, r);
            c = n;
        }
        r
    }
    let mut names: HashMap<i64, String> = HashMap::new();
    let mut rows: HashMap<i64, FileRow> = HashMap::new();
    let mut reasons: HashMap<(i64, i64), f32> = HashMap::new();
    for (n, &id) in ids.iter().enumerate() {
        progress(n + 1, total);
        let Some(v) = idx.get_embedding(id)? else { continue };
        let row = match rows.get(&id) {
            Some(r) => r.clone(),
            None => match idx.get_file(id)? {
                Some(r) => { rows.insert(id, r.clone()); r }
                None => continue,
            },
        };
        let stem_a = names.entry(id).or_insert_with(|| name_stem(&row.name)).clone();
        for (other, dist) in idx.knn(&v, 6)? {
            if other == id || dist > 1.0 - cos_min {
                continue;
            }
            let orow = match rows.get(&other) {
                Some(r) => r.clone(),
                None => match idx.get_file(other)? {
                    Some(r) => { rows.insert(other, r.clone()); r }
                    None => continue,
                },
            };
            if orow.kind != "document" {
                continue;
            }
            let stem_b = names.entry(other).or_insert_with(|| name_stem(&orow.name)).clone();
            if jaro_winkler(&stem_a, &stem_b) < name_min {
                continue;
            }
            let (ra, rb) = (find(&mut parent, id), find(&mut parent, other));
            if ra != rb {
                parent.insert(ra, rb);
            }
            reasons.insert((id.min(other), id.max(other)), 1.0 - dist);
        }
    }
    let mut comps: HashMap<i64, Vec<i64>> = HashMap::new();
    for &id in &ids {
        let r = find(&mut parent, id);
        comps.entry(r).or_default().push(id);
    }
    let mut out = Vec::new();
    for (_, members) in comps {
        if members.len() < 2 {
            continue;
        }
        let mut files: Vec<FileRow> = members.iter().filter_map(|i| rows.get(i).cloned()).collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.mtime_ms));
        let seen: HashSet<i64> = members.iter().copied().collect();
        let best = reasons.iter().filter(|((a, b), _)| seen.contains(a) && seen.contains(b)).map(|(_, c)| *c).fold(0f32, f32::max);
        let wasted = files.iter().skip(1).map(|f| f.size).sum();
        out.push(DupGroup { kind: "near_doc".into(), reason: format!("{} sürüm · benzerlik ≥ {:.2}", files.len(), best), wasted_bytes: wasted, files });
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.files.len()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dizin_index::FileInput;
    use std::path::Path;

    #[test]
    fn jaro_winkler_and_stems() {
        assert!(jaro_winkler("sozlesme", "sozlesme") > 0.99);
        assert!(jaro_winkler("kira sozlesmesi v1", "kira sozlesmesi v2") > 0.9);
        assert!(jaro_winkler("fatura", "pasaport") < 0.6);
        assert_eq!(name_stem("Kira Sözleşmesi (2).pdf"), "kira sozlesmesi");
        assert_eq!(name_stem("rapor kopyası.docx"), "rapor");
        assert_eq!(name_stem("Belge_final.pdf"), "belge");
    }

    #[test]
    fn exact_duplicates_by_full_hash() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        for (n, body) in [("a.txt", "aynı içerik!"), ("b.txt", "aynı içerik!"), ("c.txt", "farklı içerk"), ("d.txt", "kısa")] {
            std::fs::write(root.join(n), body).unwrap();
        }
        let idx = Index::open_in_memory().unwrap();
        let rid = idx.add_root(&root).unwrap().id;
        for n in ["a.txt", "b.txt", "c.txt", "d.txt"] {
            let size = std::fs::metadata(root.join(n)).unwrap().len();
            idx.upsert_file(rid, &FileInput { rel_path: n, name: n, ext: Some("txt"), size, mtime_ms: 1, ctime_ms: None, inode: None, kind: "document" }, 1).unwrap();
        }
        let groups = find_exact(&idx, None, |_, _| {}).unwrap();
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].wasted_bytes, "aynı içerik!".len() as u64);
        let _ = Path::new("");
    }

    #[test]
    fn near_docs_by_embedding_and_name() {
        let idx = Index::open_in_memory().unwrap();
        let rid = idx.add_root(Path::new("/tmp/dizin-dupes")).unwrap().id;
        idx.ensure_vec_table(4).unwrap();
        let mk = |n: &str, v: [f32; 4], kind: &str| {
            let id = idx.upsert_file(rid, &FileInput { rel_path: n, name: n, ext: Some("pdf"), size: 10, mtime_ms: 1, ctime_ms: None, inode: None, kind }, 1).unwrap().id();
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            let nv: Vec<f32> = v.iter().map(|x| x / norm).collect();
            idx.set_embedding(id, &nv).unwrap();
            id
        };
        mk("Kira Sözleşmesi v1.pdf", [1.0, 0.02, 0.0, 0.0], "document");
        mk("Kira Sözleşmesi v2.pdf", [1.0, 0.03, 0.0, 0.0], "document");
        mk("Kira Sözleşmesi final.pdf", [1.0, 0.01, 0.01, 0.0], "document");
        mk("Fatura 2026.pdf", [1.0, 0.02, 0.0, 0.0], "document"); // içerik benzer ama ad farklı → ayrı
        mk("Uzak belge.pdf", [0.0, 1.0, 0.0, 0.0], "document");
        let groups = find_near_docs(&idx, None, 0.96, 0.8, |_, _| {}).unwrap();
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].files.len(), 3);
        assert!(groups[0].files.iter().all(|f| f.name.starts_with("Kira")));
    }
}
