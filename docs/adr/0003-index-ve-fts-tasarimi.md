# ADR 0003 — İndeks deposu ve tam metin arama tasarımı (Faz 1)

**Durum:** Kabul edildi · 3 Eylül 2026

## Bağlam
Spec v0.2 §7/§9 tek SQLite dosyası, FTS5 external content, `*_fold` sütunları ve ağırlıklı RRF öngörüyor. Faz 1'de bunlar kodlanırken beş noktada spec'ten sapıldı veya spec'in bıraktığı boşluk dolduruldu.

## Kararlar

1. **Migration: `PRAGMA user_version` tabanlı gömülü SQL, `refinery` değil.** refinery'nin rusqlite özelliği belirli bir rusqlite sürümüne bağlı; workspace rusqlite 0.40 (bundled) ile iki farklı libsqlite3-sys bağlanma riski var. Kendi koşucumuz 20 satır: `migrations/000N_*.sql` `include_str!` ile gömülü, sürüm > `user_version` olanlar tek transaction'da uygulanır. Spec §7'de refinery ifadesi v0.3'te güncellenmeli.

2. **FTS5 external content, kaynak bir VIEW; senkron Rust tarafında.** `fts_source` view'ı `files ⋈ content`'i katlanmış sütunlarla sunar; `content_fts` bu view'ı okur (kendi metin kopyası yok, `snippet()` mümkün). İki tabloya yayılan tetikleyiciler yerine `Index::fts_delete(id)` (değişiklikten ÖNCE, view'daki güncel değerlerle `'delete'` komutu) ve `fts_insert(id)` (değişiklikten SONRA) her yazma yolunda çağrılır; `rebuild_fts()` onarım içindir. Test edildi: silinen dosya aramadan düşer, geri gelen dosya yeniden girer, rebuild aramayı geri getirir.

3. **Kök kırpma indeks ve sorguya simetrik; sorgu tam terim eşleşmesi.** İlk deneme (yalnızca sorgu tarafında kırpma + her terimde önek `*`) 128k dosyada p95 2 sn, en kötü 5,7 sn verdi: kısa köklerin önek taraması binlerce terimi geziyor. Çözüm: `dizin_core::text::fold_stem` (NFC → Türkçe küçük harf → ı/ş/ğ/ü/ö/ç katlama → alfanümerik token'lama → hafif ek kırpma, kök ≥ 4 karakter, rakamlı token'lara dokunmaz) hem `name_fold/title_fold/text_fold/path_stem`'e hem sorguya uygulanır; terimler tam eşleşir, yalnızca son token (yazma anı) önek alır. Bedel: FTS'in içindeki metin kırpılmış olduğundan snippet orijinal `text_excerpt`'ten Rust'ta üretilir (`snippet::make_snippet`, karakter eşlemeli). `path_fold` (kırpılmamış) yalnızca `LIKE` yol öneki filtresi için ayrı tutulur.

4. **`tokenchars '_-'` yok.** Spec §7'deki tokenizer seçeneği "faiz_hesaplama_tablosu"nu tek token yapar ve "faiz" aramasını kaçırırdı; alt çizgi ve tire ayırıcıdır. Zaten `fold_stem` alfanümerik dışını ayırıyor.

5. **Snippet orijinal metinden.** Katlanmış/kırpılmış FTS metni kullanıcıya gösterilmez; `make_snippet` orijinal metni karakter karakter katlayıp eşleşme aralığını orijinale eşler (NFD birleşik işaretler dahil), `…` ile pencereler.

6. **AND → OR geri dönüşü, durak sözcük listesi.** Önce tüm kökler AND; 3'ten az sonuçta en uzun 4 kökle OR (BM25 çok terim eşleşeni öne alır). Türkçe/İngilizce durak sözcükler (`ile`, `için`, `hangi`, `kadar`…) atılır. Faz 0'ın 44 sorgusunda yalnızca FTS ile literal hit@5 23/26, paraphrase 5-6/18: paraphrase için embedding şart (Faz 2, RRF).

7. **PDFium tek global mutex altında.** `pdfium-render` 0.9.3'ün `thread_safe` özelliği yalnızca `Send/Sync` işaretler, FFI'ı kilitlemez; PDFium iş parçacığı güvenli değildir. `dizin_extract::pdfium::with` tek `Mutex` ile sıralar; PDF çıkarma efektif tek iş parçacıklı (Downloads'ta ortalama 11 ms/PDF, sorun değil). Kütüphane sürece bir kez bağlanır (`OnceLock`); ikinci bağlanma PDFium'da assert ile panikler.

8. **Tarama ayrı iş parçacığında, yazma tek bağlantıda.** `dizin_scan::scan` callback'i `Send` ister, rusqlite bağlantısı `Sync` değildir: tarayıcı `sync_channel(4096)` ile `FileMeta` üretir, ana iş parçacığı tek transaction içinde upsert eder (10k dosya: release'de 292 ms).

9. **Kural tabanlı ayrıştırıcıda çıplak yıl filtre değildir.** "2026 yılı bilirkişilik tarifesi"ndeki yıl içerik yılıdır; yalnızca "2025'te", "2025 yılında", "mart 2026", "geçen ay", "son 3 ay" gibi ifadeler tarih filtresi olur. Kategori sözcükleri ("fatura") metinde kalır ve yalnızca etiket varsa filtreye dönüşür; kök adı ipucu ("Downloads'taki") kök klasör adıyla eşleşirse `root_id`, değilse yol öneki olur. "kurulum" tür sözcüğü değildir ("kurulum rehberi").

## Sonuçlar
- Şema sürümü 1; `path_stem` sütunu ve `fold_stem` spec §7'ye v0.3'te işlenmeli (v0.2 `tr_fold` diyor).
- DB boyutu: 128k dosyada 919 MB (~7 KB/dosya, kod ve JSON alıntıları baskın). Spec'in 100k için ~400 MB tahmini belge ağırlıklı klasörler içindi; kod/JSON'da alıntı 4.000 karakterde kaldığı sürece bu oran beklenmeli. Seçenek: `code` türünde alıntıyı 1.500 karaktere indirmek (Faz 3'te ölçülerek).
