# Faz 0 — Doğrulama notları

Spec §16 Faz 0: Tauri v2 iskeleti · llama-server sidecar (embeddings + chat) · 200 dosyalık gerçek Downloads klasöründe Türkçe kalite testi · karar: Lite profil 0.8B mi 2B mi?

## Nasıl çalıştırılır

```bash
# Rust rustup ile --no-modify-path kuruldu; PATH'e ekleyin
export PATH="$HOME/.cargo/bin:$PATH"
export DIZIN_MODELS_DIR="$PWD/models/cache"
export DIZIN_LLAMA_SERVER="$PWD/apps/desktop/src-tauri/binaries/llama-server-aarch64-apple-darwin"

cargo run -p dizin-cli -- doctor                       # binary, modeller, sidecar, embed + chat dumanı testi
cargo run -p dizin-cli -- sample ~/Downloads             # örneklemi listele
cargo run -p dizin-cli -- bench ~/Downloads --queries fixtures/faz0-queries.json --log .tmp/llama-server.log
cargo run -p dizin-cli -- bench ~/Downloads --queries fixtures/faz0-queries.json --chat-model qwen3.5-2b
```

Raporlar `docs/faz0/report-<model>.md` ve `.json` olarak yazılır (kişisel dosya adları içerdiği için git'te yok).

## Ölçüm yöntemi

- **Örneklem:** uzantıya göre orantılı, belgeler 2× ağırlıklı, seed sabit; sorgu fixture'ındaki hedef dosyalar kesin dahil.
- **Kural motoru:** uzantı/ad kalıbı/EXIF ile; güven ≥ 0.8 olanlar LLM'e gitmez.
- **LLM etiket:** kural yok veya güven < 0.8 olan dosyalar; JSON şema kısıtlı; `parallel = 2`.
- **Embedding:** `title: {ad} | text: {klasör} | {başlık} | {ilk 1.500 karakter}`, 256-dim MRL + L2; 16'lık batch.
- **Arama:** 44 Türkçe sorgu (26 dosya adına yakın, 18 paraphrase); yalnızca cosine (BM25 ve RRF Faz 2'de). Ölçüt hit@1 / hit@5, hedef H2 ≥ %85.
- **Kümeleme:** k-means++ (cosine), k = sqrt(n/2); küme başına centroid'e en yakın 10 dosya LLM'e verilir, Türkçe ad + klasör önerisi alınır. Mantıklılık insan değerlendirmesi.
- **Kaynak:** llama-server süreç ağacının RSS toplamı aşamalar arasında.

## Sonuçlar (2 Eylül 2026, M4 Pro 24 GB, macOS 15.7, llama.cpp b10763, Metal)

Örneklem: `~/Downloads` üst düzey, 200 dosya (53 pdf, 34 png, 15 webp, 11 md, 11 zip, 9 docx, 8 xlsx, 7 jpeg, 7 json, 6 csv…), 44 sorgu hedef dosyası dahil. Dört koşu: ham ve düzeltilmiş (tuned: `görsel` kuralı, presence-penalty 1.5, sıkı şema sınırları, örnekli ayrıştırma prompt'u, NFC).

### Sayılar

| | 0.8B ham | 2B ham | **0.8B tuned** | **2B tuned** |
|---|---|---|---|---|
| Kural motoru LLM'siz çözdü | 46/200 (%23) | 46/200 | **110/200 (%55)** | 110/200 |
| LLM etiket çağrısı · şema hatası | 154 · 0 | 154 · 0 | 90 · 0 | 90 · 0 |
| Etiket gecikmesi p50 / p95 (ms) | 571 / 833 | 963 / 1410 | 695 / 966 | 1203 / 1522 |
| Etiketleme toplam | 45 sn | 75 sn | 32 sn | 54 sn |
| Embedding (200 belge) | 42 belge/sn | 42 | 43 | 47 |
| Arama hit@1 / hit@5 (44 sorgu) | 39 / 42 | 39 / 42 | **42 / 44** | **43 / 44** |
| Sorgu ayrıştırma şema hatası · uydurma tarih | 3 · 2 | 0 · 41 | 0 · 0 | 0 · 0 |
| Küme adı şema hatası (10 küme) | 1 | 0 | 0 | 0 |
| Küme adı "mantıklı" (insan değerlendirmesi) | 4/10 | 8/10 | 4-5/10 | **8/10** |
| Belge etiketi kabul edilebilir (≈65 belge, insan değ.) | ≈%60 | ≈%60-65 | ≈%55-60 | ≈%60-65 |
| Toplam süre | 106 sn | 146 sn | 87 sn | 122 sn |

Model yükleme (sıcak disk): embedding 0,5 sn, 0.8B 0,9-1,2 sn, 2B 1,6-1,7 sn. İlk açılışta (soğuk) 13-14 sn (Metal shader derleme + sayfa önbelleği).

### Fiziksel bellek (`footprint`, anonim bellek; GGUF ağırlıkları mmap ile dosya destekli, ayrıca sayılmaz)

| Örnek | Ayak izi |
|---|---|
| Router (boş) | 121 MB |
| EmbeddingGemma, ubatch 512, 16 belgelik batch sonrası | 629 MB |
| EmbeddingGemma, ubatch 1024 | 1.085 MB |
| EmbeddingGemma, ubatch 2048 (spec'teki varsayılan) | **2.026 MB** |
| Qwen3.5-0.8B (ctx 8192, parallel 2) | 353 MB (+533 MB mmap ağırlık) |
| Qwen3.5-2B (ctx 8192, parallel 2) | 362 MB (+1,28 GB mmap ağırlık) |

`ps rss` Metal süreçlerinde yanıltıcıdır (anlık 8 GB gibi değerler gördük); ölçüm için `footprint`/Activity Monitor kullanılmalı.

### Bulgular

1. **Arama (H2) sağlanıyor.** Yalnızca cosine ile hit@5 = 44/44, hit@1 = 42-43/44; paraphrase sorgular dahil. BM25 + RRF henüz yok. Sorgu embed'i 7 ms.
2. **Sorgu ayrıştırmada LLM zararlı.** İki model de `semantic` alanını bozuyor ("kredi faizini hesaplayan tablo" → "fiziği hesaplama"; "yapay zeka modellerinin fiyat karşılaştırması" → "yaşam boyu öğrenme"), `category` gürültülü. Ham sorgu 44/44 bulurken LLM yeniden yazımı isabeti düşürür. **Karar: v1'de anlamsal arama ham sorguyla yapılır; filtreler (uzantı, tarih, boyut, klasör) yalnızca kural tabanlı ayrıştırıcıdan gelir. LLM ayrıştırma (spec §6.4c) v1 kapsamından çıkarılır**, ileride yalnızca kural yakalayamadığında ve yalnızca `ext/date/category` için, `semantic` asla LLM'den alınmaz.
3. **Kategori taksonomisi darboğaz, model değil.** Talimat/yönetmelik/rehber → `sözleşme`; dilekçe/itiraz/haciz → `fatura_dekont`/`kimlik_resmi_belge`; CV → `kimlik_resmi_belge`; makale/ek → `kaynak_kod`. Eklenmesi önerilen sınıflar: `mevzuat_talimat`, `dilekçe_hukuki` (veya genel `resmi_yazışma`), `rehber_kılavuz`, `görsel` (eklendi). Güven değeri her iki modelde de bilgi taşımıyor (hep 0.95-0.99).
4. **Görseller LLM'e gitmemeli.** İçeriksiz png/webp/jpg için 0.8B hepsine "medya" dedi. `görsel` kuralı ile LLM yükü 154 → 90 çağrıya düştü (%23 → %55 kural kapsamı). Spec'in %60-70 tahmini OCR ve daha iyi ad kalıplarıyla ulaşılabilir.
5. **Küme adlandırmada 2B açık ara.** 0.8B: "Bilgi Günü", "Kasacık Bilim", "İşletme Gönderileri"; 2B: "Haciz ve Vergi Dairesi Belgeleri", "Kira ve Gayrimenkul Belgeleri", "Hukuk Teknolojileri", "ChatGPT Resimler". 0.8B'nin uydurduğu "Kira Sözleşmesi" başlıkları (sistem prompt'undaki örnekten) 2B'de yok.
6. **Bellek bütçesini embedding ubatch'i belirliyor.** Spec'teki "embedding ~250 MB" varsayımı ubatch 512 ve tek belge için doğru; 16'lık batch + ubatch 2048 ile 2 GB. **Karar: ubatch 512, alıntı ≤ ~600 karakter (≈ 450 token) veya §6.5'teki iki parçalı ortalama; istek başına ≤ 8 belge.** İstemci "input too large" hatasında alıntıyı yarılayıp yeniden dener (uygulandı).
7. **NFD dosya adları gerçek.** Downloads'taki 3.029 dosyanın 118'i NFD; "Bilirkişilik" eşleşmedi. `dizin_core::text` artık her karşılaştırmada NFC + birleşik işaret temizliği yapıyor.
8. **pdf-extract yetersiz.** 5/53 PDF hata (cross-reference table, panik), stdout'a gürültü basıyor, Türkçe glyph adlarında sorun. Spec'teki PDFium kararı doğru; Faz 1'de `pdfium-render`.
9. **Sidecar mimarisi çalışıyor.** Router modu, preset, JSON şema grammar'ı (474 çağrıda 3 hata, hepsi ham 0.8B'de token limiti), temiz kapanış. Bkz. ADR-0002.

### Karar: Lite profil = EmbeddingGemma-300M + **Qwen3.5-2B**

Gerekçe: kalite farkının olduğu iş (küme adlandırma, başlık) düşük frekanslı ama kullanıcının doğrudan gördüğü iş; 0.8B'nin uydurduğu adlar ürün güvenini bozar. 2B'nin anonim bellek maliyeti 0.8B ile aynı (~360 MB), fark 750 MB mmap ağırlık; asıl bellek tasarrufu embedding ubatch'inden geliyor. GPU'da etiket gecikmesi 1,2 sn/dosya arka plan işi için kabul edilebilir. Bedel: model indirmesi 0,87 GB → 1,6 GB (spec §18 madde 2'de öngörülmüştü). 0.8B "Ultra-lite" profilde (< 8 GB RAM veya çok yavaş CPU) kalır; orada küme adı yerine şablon ("Faturalar (84)") kullanılır.

**Doğrulama koşusu (`report-final`, 2B, ubatch 512, alıntı 600 karakter):** hit@1 42 · hit@5 **44/44**, embedding **90 belge/sn** (2,2 sn / 200 belge), 90 LLM çağrısı 0 hata, 10 küme 0 hata. Kısa alıntı arama kalitesini düşürmedi. Tauri uygulaması `DIZIN_AUTODOCTOR=1` ile aynı yolu koştu: sidecar 205 ms, embed 549/8 ms, etiket 1,25 sn, temiz kapanış.

Doğrulanmamış: Windows/Linux CPU gecikmesi (2B CPU'da tahmini 3-4 sn/etiket) — Faz 5'te ölçülecek.
