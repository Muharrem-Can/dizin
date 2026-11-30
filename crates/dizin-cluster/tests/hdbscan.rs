//! Sentetik veriyle (tohumlu, dim 16-32) HDBSCAN, örneklem yolu, temsilci ve k-means testleri.

use std::ops::Range;

use dizin_cluster::{Clustering, HdbscanParams, centroid, cosine_distance, hdbscan, kmeans, representatives};
use rand::{Rng, SeedableRng, rngs::StdRng};

/// Box–Muller standart normal.
fn normal(rng: &mut StdRng) -> f32 {
    let u1: f32 = rng.gen_range(1e-7f32..1.0);
    let u2: f32 = rng.r#gen();
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f32::consts::PI * u2).cos()
}

fn normalize(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}

fn basis(dim: usize, axis: usize) -> Vec<f32> {
    let mut v = vec![0f32; dim];
    v[axis] = 1.0;
    v
}

/// Merkezi `center`, sapması `sigma` olan `count` noktalı L2-normalize blob.
fn blob(rng: &mut StdRng, center: &[f32], sigma: f32, count: usize) -> Vec<Vec<f32>> {
    (0..count)
        .map(|_| {
            let mut v: Vec<f32> = center.iter().map(|c| c + sigma * normal(rng)).collect();
            normalize(&mut v);
            v
        })
        .collect()
}

fn random_unit(rng: &mut StdRng, dim: usize) -> Vec<f32> {
    let mut v: Vec<f32> = (0..dim).map(|_| normal(rng)).collect();
    normalize(&mut v);
    v
}

/// Aralıktaki noktaların çoğunluk etiketi ve o etiketi taşıyan oran.
fn majority(labels: &[i32], range: Range<usize>) -> (i32, f32) {
    let slice = &labels[range];
    let mut best = (-1, 0usize);
    for &l in slice {
        let c = slice.iter().filter(|&&x| x == l).count();
        if c > best.1 {
            best = (l, c);
        }
    }
    (best.0, best.1 as f32 / slice.len() as f32)
}

/// Her blob'un ≥ `min_frac`'ı aynı (gürültü olmayan) kümede ve blob'lar farklı kümelerde.
fn assert_blobs_separated(labels: &[i32], sizes: &[usize], min_frac: f32) {
    let mut start = 0;
    let mut seen = Vec::new();
    for &s in sizes {
        let (l, frac) = majority(labels, start..start + s);
        assert!(l >= 0, "blob {start}.. çoğunluğu gürültü");
        assert!(frac >= min_frac, "blob {start}.. saflık {frac} < {min_frac}");
        assert!(!seen.contains(&l), "blob {start}.. başka blob ile aynı küme {l}");
        seen.push(l);
        start += s;
    }
}

fn assert_well_formed(c: &Clustering, n: usize) {
    assert_eq!(c.labels.len(), n);
    assert_eq!(c.probabilities.len(), n);
    for (&l, &p) in c.labels.iter().zip(&c.probabilities) {
        assert!(l >= -1 && (l as i64) < c.n_clusters as i64, "etiket {l} aralık dışı");
        assert!((0.0..=1.0).contains(&p), "olasılık {p} aralık dışı");
        if l == -1 {
            assert_eq!(p, 0.0);
        } else {
            assert!(p > 0.0);
        }
    }
    // Kümeler boyuta göre büyükten küçüğe numaralı.
    let mut sizes = vec![0usize; c.n_clusters];
    for &l in &c.labels {
        if l >= 0 {
            sizes[l as usize] += 1;
        }
    }
    assert!(sizes.windows(2).all(|w| w[0] >= w[1]), "boyut sırası bozuk: {sizes:?}");
    assert!(sizes.iter().all(|&s| s > 0));
}

/// 1. 3 iyi ayrılmış blob (60'ar) + 15 uniform gürültü → tam 3 küme, gürültünün ≥ %60'ı -1.
#[test]
fn three_blobs_with_uniform_noise() {
    let dim = 32;
    let mut rng = StdRng::seed_from_u64(1);
    // Merkezler ikişer ikişer cosine 0.5 uzaklıkta: blob'lar birbirine, uniform gürültünün
    // blob'lara olduğundan daha yakın; böylece gürültü kök altında düşer.
    let centers: Vec<Vec<f32>> = (0..3)
        .map(|k| {
            let mut c = basis(dim, 3);
            c[k] = 1.0;
            normalize(&mut c);
            c
        })
        .collect();
    let mut vecs = Vec::new();
    for c in &centers {
        vecs.extend(blob(&mut rng, c, 0.05, 60));
    }
    let noise_start = vecs.len();
    vecs.extend((0..15).map(|_| random_unit(&mut rng, dim)));

    let params = HdbscanParams { min_cluster_size: 8, min_samples: Some(5), ..Default::default() };
    let c = hdbscan(&vecs, &params);
    assert_well_formed(&c, vecs.len());
    assert!(!c.sampled);
    assert_eq!(c.n_clusters, 3, "labels={:?}", c.labels);
    assert_blobs_separated(&c.labels, &[60, 60, 60], 0.9);
    let noise_as_noise = c.labels[noise_start..].iter().filter(|&&l| l == -1).count();
    assert!(noise_as_noise * 10 >= 15 * 6, "gürültünün yalnızca {noise_as_noise}/15'i -1");
}

/// 2. Farklı yoğunlukta 2 blob (biri sıkı, biri geniş) → 2 küme.
#[test]
fn two_blobs_different_density() {
    let dim = 32;
    let mut rng = StdRng::seed_from_u64(2);
    let mut vecs = blob(&mut rng, &basis(dim, 0), 0.03, 80);
    vecs.extend(blob(&mut rng, &basis(dim, 1), 0.10, 80));
    let params = HdbscanParams { min_cluster_size: 10, min_samples: Some(5), ..Default::default() };
    let c = hdbscan(&vecs, &params);
    assert_well_formed(&c, vecs.len());
    assert_eq!(c.n_clusters, 2, "labels={:?}", c.labels);
    assert_blobs_separated(&c.labels, &[80, 80], 0.9);
}

/// 3. min_cluster_size blob boyutundan büyükse → 0 küme, hepsi gürültü, panik yok.
#[test]
fn min_cluster_size_larger_than_blobs_gives_noise() {
    let dim = 16;
    let mut rng = StdRng::seed_from_u64(3);
    let mut vecs = Vec::new();
    for k in 0..3 {
        vecs.extend(blob(&mut rng, &basis(dim, k), 0.05, 30));
    }
    let params = HdbscanParams { min_cluster_size: 40, ..Default::default() };
    let c = hdbscan(&vecs, &params);
    assert_well_formed(&c, vecs.len());
    assert_eq!(c.n_clusters, 0);
    assert!(c.labels.iter().all(|&l| l == -1));
    assert!(c.probabilities.iter().all(|&p| p == 0.0));
}

/// 4. n = 0 / 1 / 2 ve n < min_cluster_size → boş veya gürültü, panik yok.
#[test]
fn degenerate_inputs_do_not_panic() {
    let params = HdbscanParams::default();
    let c = hdbscan(&[], &params);
    assert!(c.labels.is_empty() && c.probabilities.is_empty());
    assert_eq!(c.n_clusters, 0);
    assert!(!c.sampled);

    let one = vec![basis(8, 0)];
    let c = hdbscan(&one, &params);
    assert_eq!(c.labels, vec![-1]);
    assert_eq!(c.probabilities, vec![0.0]);

    let two = vec![basis(8, 0), basis(8, 1)];
    let c = hdbscan(&two, &HdbscanParams { min_cluster_size: 2, ..Default::default() });
    assert_well_formed(&c, 2);
    assert_eq!(c.n_clusters, 0);

    let mut rng = StdRng::seed_from_u64(4);
    let few = blob(&mut rng, &basis(8, 0), 0.05, 4);
    let c = hdbscan(&few, &params); // n=4 < min_cluster_size=5
    assert_well_formed(&c, 4);
    assert!(c.labels.iter().all(|&l| l == -1));

    // Sonlu olmayan değer ve boyut uyumsuzluğu da panik yapmamalı.
    let mut odd = blob(&mut rng, &basis(8, 0), 0.05, 12);
    odd[0][0] = f32::NAN;
    odd[1].truncate(3);
    odd[2].push(0.5);
    let c = hdbscan(&odd, &params);
    assert_well_formed(&c, odd.len());
}

/// 5. max_exact = 100, n = 300 (3 blob) → sampled, yine 3 küme, atananların ≥ %90'ı doğru blob'da.
#[test]
fn sampling_path_assigns_rest_to_nearest_cluster() {
    let dim = 16;
    let mut rng = StdRng::seed_from_u64(5);
    let mut vecs = Vec::new();
    for k in 0..3 {
        vecs.extend(blob(&mut rng, &basis(dim, k), 0.05, 100));
    }
    let params = HdbscanParams { min_cluster_size: 5, max_exact: 100, ..Default::default() };
    let c = hdbscan(&vecs, &params);
    assert_well_formed(&c, vecs.len());
    assert!(c.sampled);
    assert_eq!(c.n_clusters, 3, "labels={:?}", c.labels);

    // Her blob'un çoğunluk kümesi farklı; atanan (gürültü olmayan) noktaların ≥ %90'ı
    // kendi blob'unun kümesinde.
    let mut cluster_of_blob = Vec::new();
    for b in 0..3 {
        let (l, _) = majority(&c.labels, b * 100..(b + 1) * 100);
        assert!(l >= 0 && !cluster_of_blob.contains(&l));
        cluster_of_blob.push(l);
    }
    let assigned: Vec<(usize, i32)> =
        c.labels.iter().enumerate().filter(|&(_, &l)| l >= 0).map(|(i, &l)| (i, l)).collect();
    let correct = assigned.iter().filter(|&&(i, l)| cluster_of_blob[i / 100] == l).count();
    assert!(correct as f32 >= 0.9 * assigned.len() as f32, "{correct}/{}", assigned.len());
    // Örneklem dışı noktaların büyük çoğunluğu atanmış olmalı (eşik 90. yüzdelik).
    assert!(assigned.len() >= 240, "yalnızca {} nokta atandı", assigned.len());

    // Aynı tohum → aynı sonuç.
    let again = hdbscan(&vecs, &params);
    assert_eq!(again.labels, c.labels);
}

/// 6. `representatives` centroid'e yakından uzağa; `centroid` normalize.
#[test]
fn representatives_and_centroid() {
    let dim = 16;
    let mut rng = StdRng::seed_from_u64(6);
    let mut vecs = blob(&mut rng, &basis(dim, 0), 0.1, 40);
    vecs.extend(blob(&mut rng, &basis(dim, 1), 0.1, 10)); // üye olmayan noktalar
    let members: Vec<usize> = (0..40).collect();

    let c = centroid(&vecs, &members);
    assert_eq!(c.len(), dim);
    let norm = c.iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-5, "norm={norm}");
    assert!(c[0] > 0.9, "centroid e0 yönünde olmalı: {c:?}");

    let reps = representatives(&vecs, &members, 5);
    assert_eq!(reps.len(), 5);
    let dists: Vec<f32> = reps.iter().map(|&i| cosine_distance(&vecs[i], &c)).collect();
    assert!(dists.windows(2).all(|w| w[0] <= w[1]), "sıralı değil: {dists:?}");
    assert!(reps.iter().all(|&i| members.contains(&i)));
    let best = members.iter().copied().min_by(|&a, &b| {
        cosine_distance(&vecs[a], &c).total_cmp(&cosine_distance(&vecs[b], &c))
    });
    assert_eq!(reps[0], best.unwrap());

    assert_eq!(representatives(&vecs, &members, 100).len(), 40);
    assert!(representatives(&vecs, &[], 3).is_empty());
    assert!(centroid(&vecs, &[]).iter().all(|&x| x == 0.0));
    assert!(centroid(&[], &[0, 1]).is_empty());
}

/// Küme numaraları boyuta göre: en büyük blob → 0.
#[test]
fn clusters_numbered_by_size_descending() {
    let dim = 16;
    let mut rng = StdRng::seed_from_u64(8);
    let sizes = [30usize, 80, 50];
    let mut vecs = Vec::new();
    for (k, &s) in sizes.iter().enumerate() {
        vecs.extend(blob(&mut rng, &basis(dim, k), 0.05, s));
    }
    let c = hdbscan(&vecs, &HdbscanParams { min_cluster_size: 10, ..Default::default() });
    assert_well_formed(&c, vecs.len());
    assert_eq!(c.n_clusters, 3);
    assert_eq!(majority(&c.labels, 30..110).0, 0);
    assert_eq!(majority(&c.labels, 110..160).0, 1);
    assert_eq!(majority(&c.labels, 0..30).0, 2);
}

/// 7. Performans: n=4000, dim=256, 8 blob. `cargo test -p dizin-cluster --release -- --ignored --nocapture`
#[test]
#[ignore]
fn perf_4000_points_256_dim() {
    let (n, dim, blobs) = (4000usize, 256usize, 8usize);
    let mut rng = StdRng::seed_from_u64(7);
    let mut vecs = Vec::with_capacity(n);
    for k in 0..blobs {
        vecs.extend(blob(&mut rng, &basis(dim, k), 0.03, n / blobs));
    }
    let params = HdbscanParams { min_cluster_size: (n / 200).max(5), ..Default::default() };
    let t = std::time::Instant::now();
    let c = hdbscan(&vecs, &params);
    let elapsed = t.elapsed();
    println!("hdbscan n={n} dim={dim}: {elapsed:.2?}, {} küme, sampled={}", c.n_clusters, c.sampled);
    assert_well_formed(&c, n);
    assert!(!c.sampled);
    assert_eq!(c.n_clusters, blobs);
    assert_blobs_separated(&c.labels, &vec![n / blobs; blobs], 0.9);
}

/// 8. kmeans modülü: 3 blob, k=3 doğru ayrım.
#[test]
fn kmeans_three_blobs() {
    let dim = 16;
    let mut rng = StdRng::seed_from_u64(9);
    let mut vecs = Vec::new();
    for k in 0..3 {
        vecs.extend(blob(&mut rng, &basis(dim, k), 0.05, 50));
    }
    let km = kmeans::kmeans(&vecs, 3, 20, 42);
    assert_eq!(km.assignments.len(), vecs.len());
    assert_eq!(km.centroids.len(), 3);
    let labels: Vec<i32> = km.assignments.iter().map(|&a| a as i32).collect();
    assert_blobs_separated(&labels, &[50, 50, 50], 1.0);
    for c in &km.centroids {
        let norm = c.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4);
    }
    assert!(kmeans::distance(&vecs[0], &vecs[0]).abs() < 1e-5);
    assert!(kmeans::kmeans(&[], 3, 5, 1).assignments.is_empty());
}
