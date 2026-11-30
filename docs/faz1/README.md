# Faz 1 — Çekirdek indeks + CLI (3 Eylül 2026)

Spec v0.2 §16 Faz 1: `dizin-index` (WAL, migration, FTS5 external content + fold sütunları, sqlite-vec), `dizin-scan` (paralel tarama, `.dizinignore`, notify), `dizin-extract`'te PDFium, `dizin index` / `dizin search` / `dizin watch`, fixture'lar ve testler. Hedef: 10k dosyada metadata < 5 sn, FTS arama ı katlamasıyla çalışıyor, AI yok. Tasarım kararları: `docs/adr/0003-index-ve-fts-tasarimi.md`.

## Yapılanlar

| Bileşen | Durum |
|---|---|
| `dizin-index` | SQLite WAL + `user_version` migration; şema v1 (roots, files, content, fts_source view, content_fts, labels, clusters, actions, jobs, meta); sqlite-vec auto-extension kaydı (`vec_version()` çalışıyor, `file_vec` tablosu Faz 2'de boyutla oluşturulur); FTS senkronu Rust'ta; crash-safe iş kuyruğu (kira + geri alma + 3 deneme); BM25 ağırlıklı arama + filtreler; orijinal metinden snippet; 12 test |
| `dizin-scan` | `ignore` crate ile paralel yürüyüş, `.dizinignore`, varsayılan hariç tutmalar, `NEVER_INDEX_FILES` (.env, anahtarlar — hiçbir kuralla açılamaz), NFC rel_path, `max_file_size`; notify + debouncer ile `watch` (rescan sinyali = kök yolu); 20 test |
| `dizin-extract` | PDF: PDFium (chromium/8035, `scripts/fetch-pdfium.sh`, 3,5 MB); pdf-extract kaldırıldı; şifreli/bozuk PDF temiz hata; 10 test |
| `dizin-search` | Kural tabanlı ayrıştırıcı: uzantı/tür (ek toleranslı), tarih (bugün, dün, bu/geçen hafta/ay/yıl, son N gün/hafta/ay, ay+yıl, "2025'te"), boyut, kök/yol, kategori ipucu; çipler; 6 test |
| `dizin-cli` | `index` (tarama tek transaction + paralel çıkarma kuyruğu + blake3 hızlı hash + dil tespiti), `search` (`--json`), `watch` (canlı; oluştur/değiştir/sil), `stats`; uçtan uca test (assert_cmd) |

Toplam 59 test, clippy'de yalnızca stil uyarıları.

## Ölçümler (M4 Pro; Docker VM ~3 çekirdek + Spotlight arka planda çalışırken — rakamlar kötümser)

### H7 / §13: 10.000 dosyalık üretilmiş ağaç (`scripts/make-perf-tree.py`, 40 klasör, NFD adlar, node_modules tuzağı)

| Ölçüm | debug | **release** | Hedef |
|---|---|---|---|
| İlk tarama + 10k upsert (tek transaction) | 966 ms | **292 ms** (34k dosya/sn) | < 5 sn ✓ |
| Yeniden tarama, değişiklik yok | 263 ms | **74 ms** (135k dosya/sn) | — |
| İçerik çıkarma (10k, 13 paralel) | 4,2 sn | **3,0 sn** (2.9k dosya/sn) | arka plan |
| Arama (FTS, 3 sorgu) | 7 ms | **4-5 ms** | p95 < 300 ms ✓ |
| DB boyutu | 13,9 MB | 13,9 MB | — |

Çıkarma "hata"ları (1.457): üretilmiş sıfır baytlık .pdf/.docx dosyaları — PDFium/zip doğru şekilde reddediyor.

### Gerçek dünya: `~/Downloads` (alt klasörlerle **128.003 dosya**, 19,7 GB; 91k kod, 28,6k belge, 5,2k görsel)

| Ölçüm | Sonuç |
|---|---|
| İlk tarama + 128k upsert | **5,0 sn** (25k dosya/sn) — release; debug 20 sn |
| İçerik çıkarma (128k, 13 paralel, PDFium) | **91 sn** (1.400 dosya/sn); PDF'ler ayrıca 448 dosya 3,2 sn; 17 gerçek bozuk dosya |
| DB boyutu | **892 MB** (~7 KB/dosya; kod/JSON alıntıları 4.000 karakter) |
| Arama, varsayılan (AND, tam terim) | **ort 6 ms · p50 1 · p95 26 · max 69 ms** |
| Arama, `--or` (Klasik profil) | ort 118 ms · p95 1.021 ms · max 2.090 ms |
| Arama, `--prefix` (yazma anı) | p95 5 ms |
| 44 Faz 0 sorgusu, yalnızca FTS — literal hit@5 | **20/26** (varsayılan) · 22/26 (`--or`) |
| 44 Faz 0 sorgusu, yalnızca FTS — paraphrase hit@5 | 2/18 · 3/18 (`--or`) — embedding olmadan beklenen |
| `watch` gecikmesi | dosya oluşturma → indekste 3 ms (debounce 500 ms sonrası) |

Karşılaştırma: Faz 0'da yalnızca cosine (200 dosyalık örneklem) hit@5 44/44. Faz 2'de RRF, FTS'in kesin (AND) sinyalini vektörle birleştirir; FTS'in görevi tam ad/terim isabetidir, geri çağırma embedding'den gelir.

## Bulgular

1. **Önek taraması büyük korpusta ölçeklenmiyor.** Sorgu tarafında kök kırpma + her terimde `*` ile 128k dosyada p95 2 sn, max 5,7 sn. Çözüm: kırpmayı indeks tarafına da uygulayıp tam terim eşleşmesi (ADR-0003 §3) → p95 26 ms. Önek yalnızca yazma anında son token için.
2. **OR geri dönüşü pahalı.** "dava", "mahkeme" gibi terimler 13k+ mahkeme kararında geçiyor; BM25 hepsini puanlıyor (1-2 sn). Varsayılan kapalı; Klasik profil için `--or`/`SearchOptions.or_fallback`. Hibrit akışta gereksiz.
3. **Türkçe ek çeşitliliği FTS'i kırıyor.** "beyannamesi" ↔ "beyanname", "velayetin" ↔ "velayet" eşleşmiyordu (17/44 → 22/44). Hafif, simetrik ek kırpma (kök ≥ 4 karakter) yeterli; tam bir stemmer (Zemberek) gerekmedi.
4. **`kurulum` tür sözcüğü değil.** "jarvis kurulum rehberi" installer filtresine düşüp hedefi kaçırdı; tür sözcükleri yalnızca açık çoğul/uzantı biçimlerinde filtre olmalı.
5. **PDFium iş parçacığı güvenli değil, `thread_safe` özelliği yanıltıcı.** Tek mutex ile sıralandı; 11 ms/PDF ile yeterli. Release'te kütüphane yolu için `DIZIN_PDFIUM_DIR` veya `<app_data>/bin` şart (debug'daki repo geri dönüşü yok) — Model Manager Faz 2'de PDFium'u da sidecar gibi yerleştirmeli.
6. **pdf-extract'in "bozuk" dediği dosyalar gerçekten bozuk.** `durusma-celbi.pdf`, `odeme-emri (1).pdf` 22 baytlık başlıklardan ibaret; PDFium temiz hata veriyor.
7. **DB boyutu spec tahmininin ~2 katı** (128k → 892 MB, spec 100k → ~400 MB). Fark kod/JSON dosyalarının 4.000 karakterlik alıntıları ve katlanmış kopya. Seçenek: kod türünde 1.500 karakter; Faz 3'te ölçülerek karar.
8. **Downloads alt klasörleriyle 128k dosya**: 13k mahkeme kararı JSON'u, repo checkout'ları. Varsayılan hariç tutma listesi (`node_modules`, `.git`, `target`…) çalıştı; kullanıcı `.dizinignore` ile daraltabilir. Spec'in "10k dosya" varsayımı Downloads için iyimser; 100k+ tasarım hedefi doğru.
9. **Docker/Spotlight yükü altında ölçüldü** (VM ~3 çekirdek, `mds_stores` %79); temiz makinede rakamlar daha iyi olur, göreli sonuçlar geçerli.

## Spec v0.3'e işlenecekler
- §7: `refinery` → `user_version` koşucusu; `name_fold/title_fold/text_fold` **`fold_stem`** (kırpılmış), `path_stem` sütunu, `path_fold` yalnızca LIKE; `tokenchars` yok.
- §9.1/9.3: FTS kesin (AND) sinyal; OR yalnızca Klasik; önek yalnızca yazma anı; ek kırpma simetrik.
- §9.2: "kurulum" tür sözcüğü değil; kategori ipuçları etiket yoksa uygulanmaz.
- §12: PDFium kütüphanesi sidecar ile aynı paketleme reçetesi (`Frameworks`, rpath, `DIZIN_PDFIUM_DIR`).
- §13: DB ~7 KB/dosya (kod ağırlıklı), arama p95 26 ms @128k.
