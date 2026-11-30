# Faz 2 — AI katmanı (3 Eylül 2026)

Spec v0.2 §16 Faz 2: Model Manager (indirme, profil, PDFium yerleşimi), iki parçalı embedding + Ultralite şablon adı, embedding kuyruğu (ubatch 512, ≤ 16 girdi/istek) → sqlite-vec, ağırlıklı RRF hibrit arama + kural tabanlı NL filtre, kural motoru + LLM etiketleme (19 sınıf). Çıktı hedefi: `dizin search "geçen ay fatura pdf"` doğru sonuç veriyor; etiketler DB'de. **Sağlandı.**

## Yapılanlar

| Bileşen | Durum |
|---|---|
| `dizin-models` | `download_file` (akışlı, `.part` + Range ile devam, kilit dosyası, SHA-256, atomik rename, 3 deneme), `ModelManager` (profil tespiti: `DIZIN_PROFILE` veya RAM; `ensure_models` tek akış; `ensure_pdfium` tgz/zip çıkarma + ad-hoc imza; `sidecar_path`/`sidecar_config`); manifest `pdfium` bölümü; mock HTTP sunucuyla 16 test |
| `dizin-index` | sqlite-vec: `set_embedding` (DELETE+INSERT; `INSERT OR REPLACE` vec0 gölge tablosunda UNIQUE hatası veriyor), `knn` (`MATCH ?1 AND k = ?2`), `get_files_filtered`; etiketler (`set_label`, `effective_label`: user > llm > rule, `clear_auto_labels`); `docs_for_embedding`; dosya değişince/silinince vektör ve otomatik etiketler düşer; 16 test |
| `dizin-search` | `search_hybrid`: FTS (AND, 200 aday) + KNN (200; filtre varsa 400 → filtreden geçir) → ağırlıklı RRF (k=60, w_vec 0.65 / w_bm25 0.35, kısa sorguda 0.45/0.55, yenilik bonusu yarı ömür 90 gün); 11 test |
| `dizin-ai` | `embed_docs_chunked` (baş + orta parça ortalaması, tek istek), `split_chunks`, `template_cluster_name` (Ultralite), `Category::display_name` |
| `dizin-cli` | `models status|download|pdfium`; `index --ai [--profile] [--max-labels] [--skip-embed/--skip-label] [--max-depth]`; `search` hibrit (`--fts`, `--w-vec`); `watch --ai` (sidecar oturum boyunca açık); `eval` (fixture, FTS/vec/RRF ağırlık taraması); kural etiketleme + kuyruk testleri |

Toplam 94 test, sıfır clippy uyarısı.

## Ölçümler (M4 Pro, Metal, `--profile lite`, `~/Downloads` üst düzey — Faz 0 fixture'ının hedef dosyaları dahil; Docker arka planda)

### Pipeline: 2.871 dosya (1.562 görsel, 822 belge, 268 arşiv, 65 kod…)

| Aşama | Sonuç |
|---|---|
| Tarama | 92 ms |
| Çıkarma (PDFium dahil) | 3,4 sn (851 dosya/sn) |
| Kural etiketi (LLM'siz) | **2.323 / 2.857 (%81)** — görsel 1.090, fotoğraf 420, arşiv 268, diğer (içeriksiz) 195, tablo 138, kod 65… |
| LLM'e giden | 534 (%19); 60'ı bu koşuda etiketlendi (`--max-labels 60`): **757 ms/dosya** (2B, 2 paralel) |
| Embedding (iki parçalı) | **2.857 belge 30,3 sn = 94 belge/sn**, 0 hata |
| Sidecar hazır | 307 ms (soğuk), 102 ms (ikinci) |
| DB | 11 MB (2.871 dosya + 256-dim vektörler) |

### Arama kalitesi: `dizin eval` (44 Faz 0 sorgusu, 26 literal + 18 paraphrase, hit@k ilk 5)

| Mod | literal @1 | literal @5 | paraphrase @1 | paraphrase @5 | **toplam @1** | **toplam @5** | ms/sorgu |
|---|---|---|---|---|---|---|---|
| Yalnızca FTS (AND) | 21/26 | 21/26 | 2/18 | 2/18 | 23/44 | 23/44 | 0,2 |
| Yalnızca vektör | 24/26 | 25/26 | 16/18 | 18/18 | 40/44 | 43/44 | 2,6 |
| RRF w_vec 0.5 | 25/26 | 26/26 | 16/18 | 18/18 | 41/44 | 44/44 | 2,5 |
| **RRF w_vec 0.65 (varsayılan)** | 25/26 | 26/26 | 17/18 | 18/18 | **42/44** | **44/44** | 2,5 |
| RRF w_vec 0.8 | 25/26 | 26/26 | 17/18 | 18/18 | 42/44 | 44/44 | 2,8 |

H2 (ilk 5'te ≥ %85) → **%100**; ilk sırada %95. Faz 0'daki 200 dosyalık örneklem yerine 2.871 dosyalık gerçek klasör. Sorgu embedding'i 44 sorguda 962 ms (22 ms/sorgu); CLI'da sidecar başlatma dahil ~530 ms (uygulama sıcak tutar).

### LLM etiket örnekleri (2B, 19 sınıf)
"ADLÎ SİCİL KANUNU" → `mevzuat_talimat` · "Haksız işgal tazminatı talebi dilekçesi" → `dilekçe_yazışma` · "Satış faturası" → `fatura_dekont` · "İhtarname Gizli Ayıp İhbarı" → `dilekçe_yazışma` · "Web Sitesi Tasarım Kılavuzu" → `rehber_kılavuz`. 30 örnekte ≈24 kabul edilebilir (%80; Faz 0'da %60): yeni sınıflar boşluğu kapattı. Kalan hatalar: mahkeme metinleri → `sözleşme`, CV → `kimlik_resmi_belge`, teknik spec → `kaynak_kod`.

## Bulgular

1. **RRF beklendiği gibi çalışıyor.** Vektör tek başına 43/44, FTS 23/44; birleşim 44/44 ve ilk sırada 42/44 — FTS tam ad/terim isabetini, vektör paraphrase'i getiriyor. w_vec 0.65 spec varsayılanı doğrulandı; 0.5-0.8 aralığında fark yok.
2. **Kural motoru gerçek klasörde %81.** Görsel ağırlıklı Downloads'ta içeriksiz dosyalar (görsel/fotoğraf/arşiv) kuralla kapanıyor; LLM yalnızca 534 belgeye bakıyor. Spec'in %60-70 tahmini belge ağırlıklı klasörler için; görsel ağırlıklıda daha yüksek.
3. **İki parçalı embedding hız kaybı yok:** 94 belge/sn (Faz 0'da tek parça 90). 2.871 dosya 30 sn; 128k dosya için ~23 dk arka plan işi.
4. **Otomatik profil 24 GB'da Plus (768-dim).** Karşılaştırmalar için `--profile lite`. `file_vec` boyutu ilk `ensure_vec_table` ile sabitlenir; profil değişimi yeniden indeksleme ister (spec §6.2) — CLI açık hata veriyor.
5. **`INSERT OR REPLACE` vec0'da çalışmıyor** (gölge tablo UNIQUE); DELETE+INSERT. KNN `k = ?` zorunlu.
6. **`files.status` embedding/etiket ile değişmiyor.** Spec'teki `embedded|labeled` durumları yerine `file_vec`/`labels` tablolarının varlığı ve `jobs` kuyruğu izleniyor (embed ve etiket birbirinden bağımsız ilerliyor; doğrusal durum makinesi uymadı) — v0.3'e işlenecek.
7. **İçeriksiz belge LLM'e gitmiyor:** çıkarma boş dönen (taranmış PDF, boş docx) dosyalar kuralla `diğer` (0.3) olur; OCR (v1.1) gelince yeniden kuyruğa girer.
8. **CLI'da sorgu başına sidecar başlatma ~0,5 sn.** Uygulamada Model Manager sidecar'ı sıcak tutar (5 dk boşta durdurma); `watch --ai` bu modeli uyguluyor (oturum boyunca açık).
9. **`watch --ai` canlı:** yeni dosya → çıkarma → embedding → LLM etiketi 2 sn içinde; paraphrase sorgu ("kahve alışverişi ödeme belgesi") yeni faturayı vektörle buldu. **Uyarı:** izleyicinin sidecar'ı açıkken ikinci bir `search` kendi router'ını başlatınca model yükleme 29 sn sürdü (iki süreç Metal'de aynı modelleri yüklüyor). Uygulamada tek Model Manager / tek sidecar zorunlu; CLI için `DIZIN_SIDECAR_URL` ile mevcut sidecar'a bağlanma seçeneği Faz 3'te.
10. **Kalan LLM etiket kuyruğu 474.** `dizin index --ai` tekrar çalıştırılınca devam eder (crash-safe kuyruk).

## Spec v0.3'e işlenecekler
- §7: `status` alanı yalnızca çıkarma durumunu tutar; embedding/etiket varlığı tablolardan.
- §8 [3]: iki parçalı embedding tek istekte (baş + orta), 8 belge/istek; ölçüm 94 belge/sn.
- §8 [4]: kural kapsamı görsel ağırlıklı klasörde %81; içeriksiz belgeler LLM'e gitmez.
- §9.1: RRF ağırlıkları doğrulandı (0.65/0.35); eval aracı `dizin eval`.
- §6.3: ModelManager API'si (`ensure_models`, `ensure_pdfium`, `sidecar_config`), `DIZIN_PROFILE`/`DIZIN_BIN_DIR`.
