//! Ardışık bellekte tutulan nokta matrisi ve cosine uzaklığı.

/// n × dim, satır-major tek `Vec<f32>`; her satır bir vektör. Ayrı `Vec`'ler yerine tek
/// blok: O(n²) uzaklık taramasında önbellek dostu.
pub(crate) struct Points {
    pub n: usize,
    pub dim: usize,
    data: Vec<f32>,
}

impl Points {
    /// `idx` ile seçilen satırları kopyalar. Boyut ilk vektörün boyutudur; kısa vektörler
    /// sıfırla doldurulur, uzunlar kesilir; sonlu olmayan değerler 0 olur (NaN uzaklık
    /// hiyerarşiyi bozar).
    pub fn from_indices(vecs: &[Vec<f32>], idx: &[usize]) -> Self {
        let dim = vecs.first().map_or(0, Vec::len);
        let mut data = vec![0f32; idx.len() * dim];
        for (r, &i) in idx.iter().enumerate() {
            let row = &mut data[r * dim..(r + 1) * dim];
            for (dst, &x) in row.iter_mut().zip(&vecs[i]) {
                *dst = if x.is_finite() { x } else { 0.0 };
            }
        }
        Self { n: idx.len(), dim, data }
    }

    pub fn from_vecs(vecs: &[Vec<f32>]) -> Self {
        let idx: Vec<usize> = (0..vecs.len()).collect();
        Self::from_indices(vecs, &idx)
    }

    #[inline]
    pub fn row(&self, i: usize) -> &[f32] {
        &self.data[i * self.dim..(i + 1) * self.dim]
    }
}

/// Nokta çarpımı; 8 bağımsız toplayıcı ile (tek zincirli `sum` FP bağımlılığı yüzünden
/// vektörleşmez, bu biçim NEON/AVX'e çıkar). Boyutlar farklıysa kısa olan kadar.
#[inline]
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let len = a.len().min(b.len());
    let (a, b) = (&a[..len], &b[..len]);
    let mut acc = [0f32; 8];
    let (ca, ra) = a.as_chunks::<8>();
    let (cb, rb) = b.as_chunks::<8>();
    for (x, y) in ca.iter().zip(cb) {
        for k in 0..8 {
            acc[k] += x[k] * y[k];
        }
    }
    let mut s: f32 = acc.iter().sum();
    for (x, y) in ra.iter().zip(rb) {
        s += x * y;
    }
    s
}

/// Cosine uzaklığı `1 − dot`. Girdiler L2-normalize kabul edilir; yuvarlama kaynaklı
/// negatif değerler 0'a kırpılır (negatif uzaklık λ = 1/d'yi bozar).
pub fn cosine_distance(a: &[f32], b: &[f32]) -> f32 {
    (1.0 - dot(a, b)).max(0.0)
}

/// Yerinde L2 normalize; sıfır vektör olduğu gibi kalır.
pub(crate) fn normalize(v: &mut [f32]) {
    let norm = dot(v, v).sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}
