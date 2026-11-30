//! `dizin-cluster` — saf Rust HDBSCAN (Campello / McInnes) ve Faz 0'dan taşınan k-means++.
//!
//! Girdi vektörleri L2-normalize kabul edilir; uzaklık `1 − dot` (cosine). Normalize
//! vektörlerde bu, öklid uzaklığıyla aynı sıralamayı verdiğinden yoğunluk hiyerarşisi
//! değişmez. Spec §8 [4]: `min_cluster_size = max(5, n/200)`; gürültü (-1) "Diğer" olur.
//!
//! `hdbscan`: n ≤ `max_exact` ise tam HDBSCAN (O(n²) zaman, O(n) bellek); aksi halde sabit
//! tohumlu rastgele örneklem üzerinde HDBSCAN, kalan noktalar en yakın küme centroid'ine
//! atanır — centroid'e uzaklık, kümenin kendi üyelerinin uzaklık dağılımının 90. yüzdeliğini
//! aşarsa gürültü.

mod exact;
pub mod kmeans;
mod points;

use rand::{SeedableRng, rngs::StdRng};

use crate::points::{Points, normalize};
pub use crate::points::cosine_distance;

/// HDBSCAN parametreleri.
#[derive(Debug, Clone)]
pub struct HdbscanParams {
    /// Bir kümenin en az üye sayısı (spec: `max(5, n/200)`); 2'nin altı 2'ye çekilir.
    pub min_cluster_size: usize,
    /// Core distance için komşu sayısı (nokta kendini sayar). `None` → `min_cluster_size`.
    pub min_samples: Option<usize>,
    /// Bu sayının üzerinde nokta varsa: rastgele `max_exact` örneklemde HDBSCAN, kalanlar
    /// en yakın küme centroid'ine atanır (uzaklık, kümenin kendi noktalarının centroid'e
    /// uzaklık dağılımının 90. yüzdeliğinden büyükse gürültü). Varsayılan 4000.
    /// `min_cluster_size`'ın altındaysa örneklem `min_cluster_size` kadar alınır.
    pub max_exact: usize,
    /// Örneklem seçimi için tohum (tam yolda kullanılmaz; sonuç deterministiktir).
    pub seed: u64,
}

impl Default for HdbscanParams {
    fn default() -> Self {
        Self { min_cluster_size: 5, min_samples: None, max_exact: 4000, seed: 42 }
    }
}

/// Kümeleme sonucu.
#[derive(Debug, Clone)]
pub struct Clustering {
    /// -1 gürültü, 0..k-1 küme; kümeler boyuta göre büyükten küçüğe numaralı.
    pub labels: Vec<i32>,
    /// Üyelik gücü 0..1 (gürültüde 0). Tam yolda nokta λ'sı / küme max λ'sı; örneklem
    /// yolunda atanan noktalar için kümenin centroid'e kendisinden daha uzak üye oranı.
    pub probabilities: Vec<f32>,
    pub n_clusters: usize,
    /// `max_exact` aşıldı, örneklem + atama yolu kullanıldı.
    pub sampled: bool,
}

/// HDBSCAN. Boş girdi, tek nokta veya `n < min_cluster_size` panik yapmaz: her şey gürültü.
pub fn hdbscan(vecs: &[Vec<f32>], params: &HdbscanParams) -> Clustering {
    let n = vecs.len();
    let mcs = params.min_cluster_size.max(2);
    let min_samples = params.min_samples.unwrap_or(mcs).max(1);
    let sample_size = params.max_exact.max(mcs);
    if n <= sample_size {
        let points = Points::from_vecs(vecs);
        let exact = exact::run(&points, mcs, min_samples);
        return finish(exact.labels, exact.probabilities, false);
    }
    sampled_hdbscan(vecs, params.seed, mcs, min_samples, sample_size)
}

/// Örneklem yolu: `sample_size` nokta üzerinde tam HDBSCAN; her küme için centroid ve
/// üye-centroid uzaklık dağılımı; örneklem dışı noktalar en yakın centroid'e, 90. yüzdelik
/// eşiğini aşanlar gürültüye.
fn sampled_hdbscan(vecs: &[Vec<f32>], seed: u64, mcs: usize, min_samples: usize, sample_size: usize) -> Clustering {
    let n = vecs.len();
    let mut rng = StdRng::seed_from_u64(seed);
    let mut sample = rand::seq::index::sample(&mut rng, n, sample_size).into_vec();
    sample.sort_unstable(); // küme kimlikleri örneklem sırasına bağlı; deterministik olsun
    let points = Points::from_indices(vecs, &sample);
    let exact = exact::run(&points, mcs, min_samples);

    let mut labels = vec![-1i32; n];
    let mut probabilities = vec![0f32; n];
    let mut in_sample = vec![false; n];
    for (pos, &i) in sample.iter().enumerate() {
        in_sample[i] = true;
        labels[i] = exact.labels[pos];
        probabilities[i] = exact.probabilities[pos];
    }
    if exact.n_clusters == 0 {
        return finish(labels, probabilities, true);
    }

    let mut members: Vec<Vec<usize>> = vec![Vec::new(); exact.n_clusters];
    for (pos, &i) in sample.iter().enumerate() {
        if exact.labels[pos] >= 0 {
            members[exact.labels[pos] as usize].push(i);
        }
    }
    let profiles: Vec<ClusterProfile> = members.iter().map(|m| ClusterProfile::new(vecs, m)).collect();

    for i in 0..n {
        if in_sample[i] {
            continue;
        }
        let (best, best_d) = profiles
            .iter()
            .enumerate()
            .map(|(c, p)| (c, cosine_distance(&vecs[i], &p.centroid)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("en az bir küme var");
        let p = &profiles[best];
        if best_d <= p.threshold {
            labels[i] = best as i32;
            probabilities[i] = p.membership(best_d);
        }
    }
    finish(labels, probabilities, true)
}

/// Örneklem kümesinin atama profili.
struct ClusterProfile {
    centroid: Vec<f32>,
    /// Üyelerin centroid'e uzaklıkları, artan.
    dists: Vec<f32>,
    /// 90. yüzdelik; bunun üstü gürültü.
    threshold: f32,
}

impl ClusterProfile {
    fn new(vecs: &[Vec<f32>], members: &[usize]) -> Self {
        let centroid = centroid(vecs, members);
        let mut dists: Vec<f32> = members.iter().map(|&i| cosine_distance(&vecs[i], &centroid)).collect();
        dists.sort_by(f32::total_cmp);
        let threshold = percentile_sorted(&dists, 0.9);
        Self { centroid, dists, threshold }
    }

    /// Centroid'e `d`'den daha uzak üye oranı: merkezde 1, eşikte ~0.1.
    fn membership(&self, d: f32) -> f32 {
        let closer = self.dists.partition_point(|&x| x <= d);
        (self.dists.len() - closer) as f32 / self.dists.len() as f32
    }
}

/// En yakın sıra yöntemiyle yüzdelik (`sorted` artan).
fn percentile_sorted(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((q * sorted.len() as f32).ceil() as usize).clamp(1, sorted.len());
    sorted[rank - 1]
}

/// Etiketleri boyuta göre (büyükten küçüğe, eşitlikte eski kimlik) yeniden numaralar ve
/// boş kümeleri sıkıştırır; küme sayısını döndürür.
fn renumber_by_size(labels: &mut [i32]) -> usize {
    let k = labels.iter().copied().filter(|&l| l >= 0).max().map_or(0, |m| m as usize + 1);
    let mut sizes = vec![0usize; k];
    for &l in labels.iter() {
        if l >= 0 {
            sizes[l as usize] += 1;
        }
    }
    let mut order: Vec<usize> = (0..k).filter(|&c| sizes[c] > 0).collect();
    order.sort_by(|&a, &b| sizes[b].cmp(&sizes[a]).then(a.cmp(&b)));
    let mut map = vec![-1i32; k];
    for (new, &old) in order.iter().enumerate() {
        map[old] = new as i32;
    }
    for l in labels.iter_mut() {
        if *l >= 0 {
            *l = map[*l as usize];
        }
    }
    order.len()
}

fn finish(mut labels: Vec<i32>, probabilities: Vec<f32>, sampled: bool) -> Clustering {
    let n_clusters = renumber_by_size(&mut labels);
    Clustering { labels, probabilities, n_clusters, sampled }
}

/// Üyelerin ortalaması, L2 normalize. Boş üye listesi → sıfır vektör; aralık dışı
/// indeksler yok sayılır.
pub fn centroid(vecs: &[Vec<f32>], members: &[usize]) -> Vec<f32> {
    let dim = vecs.first().map_or(0, Vec::len);
    let mut acc = vec![0f64; dim];
    for &i in members {
        if let Some(v) = vecs.get(i) {
            for (a, &x) in acc.iter_mut().zip(v) {
                *a += f64::from(x);
            }
        }
    }
    let mut c: Vec<f32> = acc.into_iter().map(|a| a as f32).collect();
    normalize(&mut c);
    c
}

/// Centroid'e en yakın `k` üye, yakından uzağa (eşitlikte küçük indeks önce). `k` üye
/// sayısını aşarsa hepsi; aralık dışı indeksler yok sayılır.
pub fn representatives(vecs: &[Vec<f32>], members: &[usize], k: usize) -> Vec<usize> {
    let c = centroid(vecs, members);
    let mut scored: Vec<(f32, usize)> = members
        .iter()
        .filter(|&&i| i < vecs.len())
        .map(|&i| (cosine_distance(&vecs[i], &c), i))
        .collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(k).map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renumber_orders_by_size_and_compacts() {
        let mut labels = vec![2, 2, 2, 0, -1, 5, 5, 0, 2];
        assert_eq!(renumber_by_size(&mut labels), 3);
        assert_eq!(labels, vec![0, 0, 0, 1, -1, 2, 2, 1, 0]);
    }

    #[test]
    fn percentile_nearest_rank() {
        let v: Vec<f32> = (1..=10).map(|x| x as f32).collect();
        assert_eq!(percentile_sorted(&v, 0.9), 9.0);
        assert_eq!(percentile_sorted(&v, 1.0), 10.0);
        assert_eq!(percentile_sorted(&[3.0], 0.9), 3.0);
        assert_eq!(percentile_sorted(&[], 0.9), 0.0);
    }
}
