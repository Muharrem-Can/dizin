//! Basit k-means++ (cosine). Faz 0 için `dizin-cli` içinde yazıldı, aynı API ile buraya
//! taşındı; HDBSCAN (spec §8 [4]) yanında hızlı/yedek yol.

use rand::{Rng, SeedableRng, rngs::StdRng};

pub struct KMeans {
    pub assignments: Vec<usize>,
    pub centroids: Vec<Vec<f32>>,
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn normalize(v: &mut [f32]) {
    let n = dot(v, v).sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

pub fn kmeans(vecs: &[Vec<f32>], k: usize, iters: usize, seed: u64) -> KMeans {
    let n = vecs.len();
    if n == 0 {
        return KMeans { assignments: vec![], centroids: vec![] };
    }
    let d = vecs[0].len();
    let k = k.clamp(1, n);
    let mut rng = StdRng::seed_from_u64(seed);

    // k-means++ başlangıç
    let mut centroids: Vec<Vec<f32>> = vec![vecs[rng.gen_range(0..n)].clone()];
    while centroids.len() < k {
        let dists: Vec<f32> = vecs
            .iter()
            .map(|v| centroids.iter().map(|c| (1.0 - dot(v, c)).max(0.0)).fold(f32::MAX, f32::min))
            .collect();
        let total: f32 = dists.iter().sum();
        if total <= 1e-9 {
            break;
        }
        let mut r: f32 = rng.gen_range(0.0..total);
        let mut idx = n - 1;
        for (i, dd) in dists.iter().enumerate() {
            if r <= *dd {
                idx = i;
                break;
            }
            r -= dd;
        }
        centroids.push(vecs[idx].clone());
    }
    let k = centroids.len();
    let mut assignments = vec![0usize; n];

    for _ in 0..iters {
        let mut changed = false;
        for (i, v) in vecs.iter().enumerate() {
            let mut best = 0;
            let mut best_s = f32::MIN;
            for (j, c) in centroids.iter().enumerate() {
                let s = dot(v, c);
                if s > best_s {
                    best_s = s;
                    best = j;
                }
            }
            if assignments[i] != best {
                assignments[i] = best;
                changed = true;
            }
        }
        let mut sums = vec![vec![0f32; d]; k];
        let mut counts = vec![0usize; k];
        for (i, v) in vecs.iter().enumerate() {
            let j = assignments[i];
            counts[j] += 1;
            for (s, x) in sums[j].iter_mut().zip(v) {
                *s += x;
            }
        }
        for j in 0..k {
            if counts[j] > 0 {
                normalize(&mut sums[j]);
                centroids[j] = sums[j].clone();
            }
        }
        if !changed {
            break;
        }
    }
    KMeans { assignments, centroids }
}

pub fn distance(a: &[f32], b: &[f32]) -> f32 {
    1.0 - dot(a, b)
}
