//! Tam HDBSCAN çekirdeği (Campello et al. 2013; McInnes & Healy'nin `hdbscan`
//! kütüphanesiyle aynı adımlar):
//!
//! 1. core distance — `min_samples`. en yakın komşuya uzaklık (nokta kendini sayar),
//! 2. mutual reachability — `max(core_a, core_b, d(a, b))`,
//! 3. MST — Prim, O(n²) zaman, O(n) bellek (uzaklık matrisi saklanmaz, anında hesaplanır),
//! 4. tek bağlantı hiyerarşisi — kenarlar ağırlığa göre sıralı, union-find ile dendrogram,
//! 5. yoğunlaştırılmış ağaç — `min_cluster_size` altına düşen dallar "düşen nokta" olur,
//!    λ = 1/uzaklık,
//! 6. kararlılık (Excess of Mass) ile küme seçimi — çocukların toplamı ebeveyni aşarsa
//!    çocuklar; kök hiçbir zaman küme sayılmaz (`allow_single_cluster = false`),
//! 7. etiket ve olasılık — nokta λ'sı / kümenin en büyük nokta λ'sı.

use std::collections::VecDeque;

use crate::points::{Points, cosine_distance};

/// λ = 1/uzaklık için uzaklık tabanı. f32 cosine hassasiyeti ~1e-6 olduğundan bunun
/// altındaki farklar anlamsız; ayrıca birebir kopya vektörlerde (uzaklık 0) sonsuz λ ve
/// `inf − inf = NaN` kararlılık oluşmasını engeller. Kopya grupları böylece "çok yoğun"
/// ama sonlu kalır.
const MIN_DISTANCE: f64 = 1e-4;

/// Bu sayının üzerinde nokta varsa core distance hesabı iş parçacıklarına bölünür
/// (küçük girdilerde thread maliyeti hesaptan pahalı).
const PARALLEL_MIN_POINTS: usize = 1024;

const NONE: usize = usize::MAX;

pub(crate) struct ExactResult {
    /// -1 gürültü; 0..k-1 küme (henüz boyuta göre numaralanmamış).
    pub labels: Vec<i32>,
    pub probabilities: Vec<f32>,
    pub n_clusters: usize,
}

/// MST kenarı.
struct Edge {
    u: usize,
    v: usize,
    w: f32,
}

/// Tek bağlantı hiyerarşisinde bir birleşme; düğüm kimliği `n + indeks`.
struct Merge {
    left: usize,
    right: usize,
    dist: f32,
    size: usize,
}

/// Yoğunlaştırılmış ağaç satırı: `child < n` ise nokta, değilse alt küme.
struct CRow {
    parent: usize,
    child: usize,
    lambda: f64,
    size: usize,
}

/// Küme kimlikleri `n..n+num_clusters`; kök `n`. Diziler `id − n` ile indekslenir.
struct CondensedTree {
    rows: Vec<CRow>,
    num_clusters: usize,
}

pub(crate) fn run(points: &Points, min_cluster_size: usize, min_samples: usize) -> ExactResult {
    let n = points.n;
    let mcs = min_cluster_size.max(2);
    if n < 2 || n < mcs {
        return ExactResult { labels: vec![-1; n], probabilities: vec![0.0; n], n_clusters: 0 };
    }
    let k = min_samples.clamp(1, n);
    let core = core_distances(points, k);
    let mut edges = mst_prim(points, &core);
    let merges = single_linkage(n, &mut edges);
    let tree = condense_tree(n, &merges, mcs);
    let mut stability = compute_stability(&tree, n);
    let selected = select_clusters(&tree, n, &mut stability);
    label_points(&tree, n, &selected)
}

/// Her noktanın `k`. en yakın komşusuna uzaklığı; nokta kendini sayar (`k = 1` → 0).
/// Satırlar iş parçacıklarına bölünür; her parçacık tek bir n'lik tampon kullanır.
fn core_distances(points: &Points, k: usize) -> Vec<f32> {
    let n = points.n;
    let mut core = vec![0f32; n];
    let threads = if n >= PARALLEL_MIN_POINTS {
        std::thread::available_parallelism().map_or(1, |t| t.get()).clamp(1, 16)
    } else {
        1
    };
    let chunk = n.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (t, out) in core.chunks_mut(chunk).enumerate() {
            scope.spawn(move || {
                let mut buf = vec![0f32; n];
                for (r, o) in out.iter_mut().enumerate() {
                    let i = t * chunk + r;
                    let vi = points.row(i);
                    for (j, b) in buf.iter_mut().enumerate() {
                        *b = cosine_distance(vi, points.row(j));
                    }
                    buf[i] = 0.0;
                    let (_, kth, _) = buf.select_nth_unstable_by(k - 1, f32::total_cmp);
                    *o = *kth;
                }
            });
        }
    });
    core
}

/// Mutual reachability grafiği üzerinde Prim MST'si. Her adımda ağaç dışındaki her noktaya
/// yeni eklenen noktadan uzaklık hesaplanır: toplam n²/2 nokta çarpımı, O(n) bellek.
fn mst_prim(points: &Points, core: &[f32]) -> Vec<Edge> {
    let n = points.n;
    if n < 2 {
        return Vec::new();
    }
    let mut in_tree = vec![false; n];
    let mut best = vec![f32::INFINITY; n];
    let mut parent = vec![0usize; n];
    let mut edges = Vec::with_capacity(n - 1);
    let mut cur = 0;
    in_tree[0] = true;
    for _ in 1..n {
        let vc = points.row(cur);
        let cc = core[cur];
        let mut next = NONE;
        let mut next_w = f32::INFINITY;
        for j in 0..n {
            if in_tree[j] {
                continue;
            }
            let mr = cosine_distance(vc, points.row(j)).max(cc).max(core[j]);
            if mr < best[j] {
                best[j] = mr;
                parent[j] = cur;
            }
            if best[j] < next_w {
                next_w = best[j];
                next = j;
            }
        }
        if next == NONE {
            // Yalnızca sonlu olmayan ağırlıklarda (girdi temizlendiği için beklenmez);
            // ağaç dışındaki ilk noktayı sonsuz ağırlıkla bağla ki hiyerarşi tam kalsın.
            next = in_tree.iter().position(|&t| !t).expect("ağaç dışında nokta kalmalı");
            parent[next] = cur;
        }
        edges.push(Edge { u: parent[next], v: next, w: next_w });
        in_tree[next] = true;
        cur = next;
    }
    edges
}

/// Union-find, yol yarılama.
fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

/// Kenarları ağırlığa göre sıralayıp union-find ile dendrogram üretir (scipy `linkage`
/// biçimi: sol, sağ, uzaklık, boyut). `i`. birleşmenin düğüm kimliği `n + i`.
fn single_linkage(n: usize, edges: &mut [Edge]) -> Vec<Merge> {
    edges.sort_by(|a, b| a.w.total_cmp(&b.w));
    let mut uf_parent: Vec<usize> = (0..n).collect();
    let mut uf_size = vec![1usize; n];
    let mut uf_label: Vec<usize> = (0..n).collect();
    let mut merges = Vec::with_capacity(n.saturating_sub(1));
    for e in edges.iter() {
        let ru = find(&mut uf_parent, e.u);
        let rv = find(&mut uf_parent, e.v);
        if ru == rv {
            continue;
        }
        let id = n + merges.len();
        merges.push(Merge {
            left: uf_label[ru],
            right: uf_label[rv],
            dist: e.w,
            size: uf_size[ru] + uf_size[rv],
        });
        let (big, small) = if uf_size[ru] >= uf_size[rv] { (ru, rv) } else { (rv, ru) };
        uf_parent[small] = big;
        uf_size[big] += uf_size[small];
        uf_label[big] = id;
    }
    merges
}

fn lambda_of(dist: f32) -> f64 {
    1.0 / f64::from(dist).max(MIN_DISTANCE)
}

/// Hiyerarşi düğümünün altındaki tüm noktaları `out`'a toplar.
fn collect_points(n: usize, merges: &[Merge], start: usize, out: &mut Vec<usize>) {
    let mut stack = vec![start];
    while let Some(x) = stack.pop() {
        if x < n {
            out.push(x);
        } else {
            let m = &merges[x - n];
            stack.push(m.left);
            stack.push(m.right);
        }
    }
}

/// Yoğunlaştırılmış ağaç: kökten aşağı BFS. Bir bölünmede iki taraf da `mcs` ve üzerindeyse
/// gerçek bölünme (iki yeni küme); tek taraf küçükse küçük tarafın noktaları düşer ve büyük
/// taraf aynı küme kimliğiyle devam eder; ikisi de küçükse hepsi düşer. Ebeveyn kimliği her
/// zaman çocuğunkinden küçüktür (BFS + artan sayaç).
fn condense_tree(n: usize, merges: &[Merge], mcs: usize) -> CondensedTree {
    if merges.is_empty() {
        return CondensedTree { rows: Vec::new(), num_clusters: 0 };
    }
    let root = n + merges.len() - 1;
    let size_of = |node: usize| if node < n { 1 } else { merges[node - n].size };
    let mut relabel = vec![NONE; root + 1];
    relabel[root] = n;
    let mut next_label = n + 1;
    let mut rows: Vec<CRow> = Vec::with_capacity(n + merges.len());
    let mut queue = VecDeque::from([root]);
    let mut dropped = Vec::new();

    while let Some(node) = queue.pop_front() {
        let m = &merges[node - n];
        let cur = relabel[node];
        let lambda = lambda_of(m.dist);
        let (lc, rc) = (size_of(m.left), size_of(m.right));
        let mut drop = |sub: usize, rows: &mut Vec<CRow>| {
            dropped.clear();
            collect_points(n, merges, sub, &mut dropped);
            for &p in &dropped {
                rows.push(CRow { parent: cur, child: p, lambda, size: 1 });
            }
        };
        if lc >= mcs && rc >= mcs {
            for (child, count) in [(m.left, lc), (m.right, rc)] {
                relabel[child] = next_label;
                rows.push(CRow { parent: cur, child: next_label, lambda, size: count });
                next_label += 1;
                queue.push_back(child);
            }
        } else if lc < mcs && rc < mcs {
            drop(m.left, &mut rows);
            drop(m.right, &mut rows);
        } else if lc < mcs {
            drop(m.left, &mut rows);
            relabel[m.right] = cur;
            queue.push_back(m.right);
        } else {
            drop(m.right, &mut rows);
            relabel[m.left] = cur;
            queue.push_back(m.left);
        }
    }
    CondensedTree { rows, num_clusters: next_label - n }
}

/// Excess of Mass: `Σ (λ_satır − λ_doğum(küme)) × boyut`, alt kümeler dahil.
fn compute_stability(tree: &CondensedTree, n: usize) -> Vec<f64> {
    let m = tree.num_clusters;
    let mut births = vec![0f64; m]; // kök 0'da doğar
    for r in &tree.rows {
        if r.child >= n {
            births[r.child - n] = r.lambda;
        }
    }
    let mut stability = vec![0f64; m];
    for r in &tree.rows {
        stability[r.parent - n] += (r.lambda - births[r.parent - n]) * r.size as f64;
    }
    stability
}

/// Yapraklardan köke doğru (azalan kimlik = çocuklar önce): çocukların toplam kararlılığı
/// ebeveyni aşarsa ebeveyn elenir ve toplam yukarı taşınır; aksi halde ebeveyn seçilir, tüm
/// alt ağaç elenir. Kök aday değildir.
fn select_clusters(tree: &CondensedTree, n: usize, stability: &mut [f64]) -> Vec<bool> {
    let m = tree.num_clusters;
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); m];
    for r in &tree.rows {
        if r.child >= n {
            children[r.parent - n].push(r.child - n);
        }
    }
    let mut selected = vec![true; m];
    if m > 0 {
        selected[0] = false;
    }
    for c in (1..m).rev() {
        let subtree: f64 = children[c].iter().map(|&k| stability[k]).sum();
        if subtree > stability[c] {
            selected[c] = false;
            stability[c] = subtree;
        } else {
            let mut stack = children[c].clone();
            while let Some(k) = stack.pop() {
                selected[k] = false;
                stack.extend_from_slice(&children[k]);
            }
        }
    }
    selected
}

/// Her noktayı düştüğü kümenin seçili en yakın atasına bağlar; kök altında kalanlar
/// gürültü. Olasılık: nokta λ'sı / etiketin en büyük nokta λ'sı (gürültüde 0).
fn label_points(tree: &CondensedTree, n: usize, selected: &[bool]) -> ExactResult {
    let m = tree.num_clusters;
    let mut parent_of = vec![NONE; m];
    for r in &tree.rows {
        if r.child >= n {
            parent_of[r.child - n] = r.parent - n;
        }
    }
    // Ebeveyn kimliği çocuktan küçük: artan sırada gezince atanın sahibi hazırdır.
    let mut owner = vec![NONE; m];
    let mut label_of = vec![-1i32; m];
    let mut k = 0i32;
    for c in 0..m {
        if selected[c] {
            owner[c] = c;
            label_of[c] = k;
            k += 1;
        } else if parent_of[c] != NONE {
            owner[c] = owner[parent_of[c]];
        }
    }
    let mut labels = vec![-1i32; n];
    let mut lambda = vec![0f64; n];
    for r in &tree.rows {
        if r.child < n {
            let o = owner[r.parent - n];
            if o != NONE {
                labels[r.child] = label_of[o];
                lambda[r.child] = r.lambda;
            }
        }
    }
    let mut max_lambda = vec![0f64; k as usize];
    for (&l, &lam) in labels.iter().zip(&lambda) {
        if l >= 0 {
            let i = l as usize;
            max_lambda[i] = max_lambda[i].max(lam);
        }
    }
    let probabilities = labels
        .iter()
        .zip(&lambda)
        .map(|(&l, &lam)| {
            if l < 0 {
                return 0.0;
            }
            let mx = max_lambda[l as usize];
            if mx > 0.0 { (lam / mx).min(1.0) as f32 } else { 1.0 }
        })
        .collect();
    ExactResult { labels, probabilities, n_clusters: k as usize }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{Rng, SeedableRng, rngs::StdRng};

    fn random_points(n: usize, dim: usize, seed: u64) -> Points {
        let mut rng = StdRng::seed_from_u64(seed);
        let vecs: Vec<Vec<f32>> = (0..n)
            .map(|_| {
                let mut v: Vec<f32> = (0..dim).map(|_| rng.gen_range(-1.0f32..1.0)).collect();
                crate::points::normalize(&mut v);
                v
            })
            .collect();
        Points::from_vecs(&vecs)
    }

    /// Prim MST toplam ağırlığı, kaba kuvvet Kruskal ile aynı olmalı.
    #[test]
    fn prim_matches_kruskal() {
        let p = random_points(60, 8, 7);
        let core = core_distances(&p, 4);
        let prim: f64 = mst_prim(&p, &core).iter().map(|e| f64::from(e.w)).sum();

        let n = p.n;
        let mut all: Vec<(f32, usize, usize)> = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                let w = cosine_distance(p.row(i), p.row(j)).max(core[i]).max(core[j]);
                all.push((w, i, j));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut uf: Vec<usize> = (0..n).collect();
        let mut kruskal = 0f64;
        for (w, i, j) in all {
            let (ri, rj) = (find(&mut uf, i), find(&mut uf, j));
            if ri != rj {
                uf[ri] = rj;
                kruskal += f64::from(w);
            }
        }
        assert!((prim - kruskal).abs() < 1e-4, "prim={prim} kruskal={kruskal}");
    }

    /// Core distance: k=1 → 0; k=n → en uzak nokta; k. en yakın tanımı (kendisi dahil).
    #[test]
    fn core_distance_definition() {
        let p = random_points(20, 6, 3);
        assert!(core_distances(&p, 1).iter().all(|&c| c == 0.0));
        let c3 = core_distances(&p, 3);
        for i in 0..p.n {
            let mut d: Vec<f32> = (0..p.n).map(|j| cosine_distance(p.row(i), p.row(j))).collect();
            d[i] = 0.0;
            d.sort_by(f32::total_cmp);
            assert_eq!(c3[i], d[2]);
        }
    }

    /// Yoğunlaştırılmış ağaçta her nokta tam bir kez düşer.
    #[test]
    fn condensed_tree_covers_every_point_once() {
        let p = random_points(50, 5, 11);
        let core = core_distances(&p, 3);
        let mut edges = mst_prim(&p, &core);
        let merges = single_linkage(p.n, &mut edges);
        assert_eq!(merges.len(), p.n - 1);
        let tree = condense_tree(p.n, &merges, 5);
        let mut seen = vec![0usize; p.n];
        for r in &tree.rows {
            if r.child < p.n {
                seen[r.child] += 1;
            }
            assert!(r.parent < r.child || r.child < p.n);
        }
        assert!(seen.iter().all(|&s| s == 1));
    }
}
