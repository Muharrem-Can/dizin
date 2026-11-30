//! "Düzenle" akışı (spec v0.2 §10.1): kapsam → HDBSCAN → temsilciler → ad (2B LLM veya Ultralite şablon)
//! → `clusters` (proposed) → kullanıcı onayı → `dizin-actions` plan/uygula → `applied`.

use anyhow::{Result, bail};
use dizin_actions::{ApplyReport, Plan};
use dizin_ai::{AiClient, RepFile, name_cluster, template_cluster_name};
use dizin_cluster::{HdbscanParams, centroid, cosine_distance, hdbscan, representatives};
use dizin_core::Category;
use dizin_index::{FileRow, Index, NewCluster};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct OrganizeParams {
    /// None → max(5, n/200)
    pub min_cluster_size: Option<usize>,
    /// Kapsamdaki en fazla dosya (üstü örneklem + atama; dizin-cluster max_exact)
    pub max_exact: usize,
    pub reps: usize,
    pub seed: u64,
}

impl Default for OrganizeParams {
    fn default() -> Self {
        Self { min_cluster_size: None, max_exact: 4000, reps: 10, seed: 42 }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Proposal {
    pub cluster_id: i64,
    pub name: String,
    pub suggested_folder: String,
    pub reason: String,
    pub size: usize,
    pub reps: Vec<FileRow>,
    pub dominant_category: Option<String>,
    pub dominant_share: f32,
    pub year_min: Option<i32>,
    pub year_max: Option<i32>,
    /// Gürültü kümesi ("Diğer"): taşıma önerilmez
    pub noise: bool,
    /// LLM mi şablon mu
    pub named_by: String,
}

fn year_of(ms: i64) -> i32 {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.format("%Y").to_string().parse().unwrap_or(1970)).unwrap_or(1970)
}

/// Kapsamdaki (kök + yol öneki) embedding'li, korumalı dizinlerde olmayan dosyalar.
fn scope_files(idx: &Index, root_id: i64, prefix: &str) -> Result<Vec<(FileRow, Vec<f32>)>> {
    let root = idx.roots()?.into_iter().find(|r| r.id == root_id).ok_or_else(|| anyhow::anyhow!("kök yok"))?;
    let root_path = Path::new(&root.path);
    let prefix = prefix.trim_matches('/');
    let mut out = Vec::new();
    for id in idx.ids_with_embedding(None, Some(root_id))? {
        let Some(f) = idx.get_file(id)? else { continue };
        if !prefix.is_empty() && !(f.rel_path.starts_with(&format!("{prefix}/"))) {
            continue;
        }
        if dizin_actions::is_protected(root_path, &f.abs_path()) {
            continue;
        }
        if let Some(v) = idx.get_embedding(id)? {
            out.push((f, v));
        }
    }
    Ok(out)
}

/// Kümeleme + isimlendirme; sonuç `clusters` tablosuna `proposed` olarak yazılır. `client` None ise şablon ad (Ultralite/Klasik).
pub async fn propose(idx: &Index, client: Option<&AiClient>, root_id: i64, prefix: &str, params: &OrganizeParams, mut progress: impl FnMut(&str, usize, usize)) -> Result<Vec<Proposal>> {
    let files = scope_files(idx, root_id, prefix)?;
    let n = files.len();
    if n < 5 {
        bail!("kapsamda kümelenecek yeterli embedding'li dosya yok ({n})");
    }
    progress("cluster", 0, n);
    let vecs: Vec<Vec<f32>> = files.iter().map(|(_, v)| v.clone()).collect();
    let mcs = params.min_cluster_size.unwrap_or_else(|| (n / 200).max(5));
    let hp = HdbscanParams { min_cluster_size: mcs, min_samples: None, max_exact: params.max_exact, seed: params.seed };
    let cl = hdbscan(&vecs, &hp);
    progress("cluster", n, n);
    let mut labels = cl.labels.clone();
    // İkinci geçiş: gürültü noktası, bir kümenin 90. yüzdelik yarıçapı içindeyse o kümeye katılır (Downloads'ta gürültü %65 → düşer).
    if cl.n_clusters > 0 {
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); cl.n_clusters];
        for (i, l) in labels.iter().enumerate() {
            if *l >= 0 {
                members[*l as usize].push(i);
            }
        }
        let cents: Vec<Vec<f32>> = members.iter().map(|m| centroid(&vecs, m)).collect();
        let radii: Vec<f32> = members
            .iter()
            .zip(&cents)
            .map(|(m, c)| {
                let mut d: Vec<f32> = m.iter().map(|&i| cosine_distance(&vecs[i], c)).collect();
                d.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                // 95. yüzdelik × 1.25, 0.05 tabanı, 0.35 tavanı: yakın ama küme çekirdeğinde olmayan dosyalar katılır
                (d.get(((d.len() as f32) * 0.95) as usize).copied().unwrap_or(0.0) * 1.25).clamp(0.05, 0.35)
            })
            .collect();
        for i in 0..n {
            if labels[i] >= 0 {
                continue;
            }
            let mut best: Option<(usize, f32)> = None;
            for (k, c) in cents.iter().enumerate() {
                let d = cosine_distance(&vecs[i], c);
                if d <= radii[k] && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best = Some((k, d));
                }
            }
            if let Some((k, _)) = best {
                labels[i] = k as i32;
            }
        }
    }
    let mut groups: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, l) in labels.iter().enumerate() {
        groups.entry(*l).or_default().push(i);
    }
    let mut keys: Vec<i32> = groups.keys().copied().collect();
    keys.sort_by_key(|k| (*k < 0, std::cmp::Reverse(groups[k].len())));
    let scope_label = Path::new(&files[0].0.root_path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let scope_folder = if prefix.is_empty() { scope_label.clone() } else { format!("{scope_label}/{prefix}") };
    idx.clear_proposed_clusters(root_id, prefix)?;
    let mut proposals = Vec::new();
    let total = keys.len();
    for (ki, label) in keys.iter().enumerate() {
        progress("name", ki, total);
        let members = &groups[label];
        let noise = *label < 0;
        let c = centroid(&vecs, members);
        let mut ordered: Vec<(usize, f32)> = members.iter().map(|&i| (i, cosine_distance(&vecs[i], &c))).collect();
        ordered.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let rep_idx = representatives(&vecs, members, params.reps);
        let reps: Vec<FileRow> = rep_idx.iter().map(|&i| files[i].0.clone()).collect();
        // Baskın kategori ve yıllar
        let mut cat_counts: HashMap<String, usize> = HashMap::new();
        let (mut ymin, mut ymax) = (i32::MAX, i32::MIN);
        for &i in members {
            if let Ok(Some(l)) = idx.effective_label(files[i].0.id) {
                *cat_counts.entry(l.category).or_default() += 1;
            }
            let y = year_of(files[i].0.mtime_ms);
            ymin = ymin.min(y);
            ymax = ymax.max(y);
        }
        let (dominant, share) = cat_counts.iter().max_by_key(|(_, n)| **n).map(|(c, n)| (Some(c.clone()), *n as f32 / members.len() as f32)).unwrap_or((None, 0.0));
        let (year_min, year_max) = if ymin <= ymax { (Some(ymin), Some(ymax)) } else { (None, None) };
        let (name, folder, reason, named_by) = if noise {
            ("Diğer".to_string(), String::new(), format!("Belirgin bir kümeye girmeyen {} dosya", members.len()), "rule".to_string())
        } else {
            let mut named = None;
            if let Some(cl) = client {
                let rep_files: Vec<RepFile> = reps.iter().map(|f| RepFile { name: f.name.clone(), title: idx.get_content(f.id).ok().flatten().and_then(|(t, _)| t) }).collect();
                match name_cluster(cl, &rep_files, &scope_folder).await {
                    Ok((nm, _)) => named = Some((nm.name, nm.suggested_folder, nm.reason, "llm".to_string())),
                    Err(e) => tracing::warn!("küme adı LLM hatası: {e:#}"),
                }
            }
            named.unwrap_or_else(|| {
                let t = template_cluster_name(dominant.as_deref().and_then(Category::parse), share, year_min, year_max, members.len(), &scope_folder);
                (t.name, t.suggested_folder, t.reason, "template".to_string())
            })
        };
        // Hedef klasör LLM'den alınmaz (Faz 4 bulgusu: tutarsız/İngilizce/prompt yankısı). Şablon:
        // baskın kategori ≥ %60 ise "{Kategori}/{küme adı}", değilse "{küme adı}"; kapsam öneki altında, güvenli bileşenler.
        let _ = folder;
        let folder = if noise {
            String::new()
        } else {
            let leaf = dizin_core::text::sanitize_label(&name, 60);
            let cat_dir = dominant.as_deref().and_then(Category::parse).filter(|_| share >= 0.6).map(|c| c.display_name().to_string());
            let mut parts: Vec<String> = Vec::new();
            if !prefix.is_empty() {
                parts.push(prefix.trim_matches('/').to_string());
            }
            if let Some(cd) = cat_dir.filter(|cd| dizin_core::text::tr_fold(cd) != dizin_core::text::tr_fold(&leaf)) {
                parts.push(cd);
            }
            parts.push(leaf);
            parts.join("/")
        };
        let member_rows: Vec<(i64, f32)> = ordered.iter().map(|(i, d)| (files[*i].0.id, *d)).collect();
        let cluster_id = idx.insert_cluster(&NewCluster { scope_root_id: root_id, scope_path: prefix, name: &name, suggested_folder: &folder, reason: &reason, centroid: if noise { None } else { Some(&c) } }, &member_rows)?;
        proposals.push(Proposal { cluster_id, name, suggested_folder: folder, reason, size: members.len(), reps, dominant_category: dominant, dominant_share: share, year_min, year_max, noise, named_by });
    }
    progress("name", total, total);
    Ok(proposals)
}

/// Seçilen kümeler için taşıma planı (önizleme). `target_folder` köke göre; boşsa kümenin önerisi.
pub fn plan(idx: &Index, selections: &[(i64, Option<String>)]) -> Result<Plan> {
    let mut moves: Vec<(std::path::PathBuf, String)> = Vec::new();
    let mut root_path: Option<std::path::PathBuf> = None;
    for (cid, target) in selections {
        let cl = idx.clusters(None, None)?.into_iter().find(|c| c.id == *cid).ok_or_else(|| anyhow::anyhow!("küme yok: {cid}"))?;
        let folder = target.clone().or(cl.suggested_folder.clone()).unwrap_or_default();
        if folder.trim().is_empty() {
            bail!("küme {cid} için hedef klasör boş");
        }
        for (f, _) in idx.cluster_members(*cid)? {
            root_path.get_or_insert_with(|| std::path::PathBuf::from(&f.root_path));
            moves.push((f.abs_path(), folder.clone()));
        }
    }
    let root = root_path.ok_or_else(|| anyhow::anyhow!("seçilen kümelerde dosya yok"))?;
    Ok(dizin_actions::plan_moves(&root, &moves))
}

/// Planı uygular ve kümeleri `applied` yapar.
pub fn apply(idx: &Index, plan: &Plan, cluster_ids: &[i64]) -> Result<ApplyReport> {
    let rep = dizin_actions::apply(idx, plan)?;
    for cid in cluster_ids {
        idx.set_cluster_state(*cid, "applied")?;
    }
    Ok(rep)
}
