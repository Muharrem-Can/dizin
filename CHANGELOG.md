# Değişiklik günlüğü

## 0.4.0 — 7 Eylül 2026

- **Telefondan bağlanma (Seçenek A):** Ayarlar › "Telefondan bağlan" anahtarı yerel ağda HTTP servisi (axum, varsayılan port 7474) açar. Eşleşme iki aşamalı: QR yalnızca adres + servis başına gizli parça taşır (`#pair=`; parça olmadan eşleşme başlatılamaz, portu bulan kimse ekranda kod belirtemez); telefon `pair/start` deyince bilgisayar ekranında 6 haneli kod belirir (Ayarlar'da büyük, ayrıca toast), telefon kodu girer (2 dk, 5 deneme), doğruysa cihaza özel anahtar verilir (`meta.remote_devices`; Ayarlar'da cihaz listesi, tek tek/tümünü çıkarma). Aynı React arayüzü telefonda: arama, klasörler, önizleme (tam ekran), dosya indirme ("Aç"), sohbet + işlem modu, etiketleme, Düzenle/Yinelenenler okuma; kenar çubuğu çekmece (≤700 px). Telefondan belge/fotoğraf yükleme → ilk kökte `Dizin Telefondan/` (izleyici indeksler, görselse OCR). Sunucu: `/api/cmd/<ad>` aynı komut fonksiyonlarına dispatch, `/api/events` SSE (uygulama olayları broadcast), `/api/file` kök içi akış, `/api/upload`. Masaüstüne özgü/yıkıcı komutlar (kök ekle/kaldır, ayar, temizlik, çöp, model indirme) uzaktan 403. Şifreleme yok (yalnızca güvenilen Wi‑Fi; dışarısı için Tailscale, Seçenek B). Geliştirme: `DIZIN_REMOTE=1 DIZIN_REMOTE_TOKEN=…`; `tauri dev`de arayüz Vite'tan vekâletle gelir.

- **Arayüz tazeleme + duyarlı düzen:** Renkler uygulama simgesinin çivit mavisinden türetildi (açık/koyu), başlık ve sayılar `ui-rounded` (SF Pro Rounded; paket yok). Masaüstünde kenar rayı + gömme içerik kartı (önizleme kartın sağ sütunu); etkin gezinti ögesinde "dizin sekmesi" çentiği. Telefonda (≤700 px) alt sekme çubuğu (Arama · Klasörler · Sohbet · Daha → çekmece: kökler, etiketler, araçlar, ayarlar), önizleme alttan açılan sayfa (tutamaç, arkaya dokununca kapanır, ekran değişince kapanır), durum çubuğu yalnızca iş varken ince şerit, dokunma hedefleri ≥ 40 px, satırlar 66/44 px, girdiler 16 px (iOS odak yakınlaştırması yok: `maximum-scale=1`), güvenli alan (`env(safe-area-inset-*)`), diyaloglar alttan sayfa, toast'lar sekme çubuğunun üstünde. Tailwind `narrow:`/`touch:` varyantları (`index.css`). Ayar satırları dar ekranda alt alta.
- **Düzeltmeler (telefon):** anahtar yokken `get_app_state` 401 → yeniden yükleme döngüsü (eşleşme ekranı hiç gelmiyordu); görsel önizlemesi `asset://` adresi telefonda açılmıyordu → `/api/file`.

## 0.3.0 — 7 Eylül 2026

- **Sohbet işlem modu:** "Haziran faturalarının toplamı ne?", "kaç fatura var", "en yüksek tutar hangisi", "… listele" gibi sorular artık modele bırakılmıyor. Kural tabanlı niyet (toplam/sayı/liste/en büyük/en küçük) → aday belgeler (fatura etiketi; tarih süzgeci dosya tarihine değil belge tarihine) → her belgeden JSON şema ile bir kez olgu çıkarımı (`extract_invoice`: satıcı, tarih, ödenecek toplam, para birimi; `doc_facts` önbelleği, migration 0004; "Okunuyor 3/12" ilerlemesi) → hesap Rust'ta → kaynak numaralı liste + toplam. Para birimine göre ayrı toplam; tutarı okunamayan belgeler ayrıca sayılır. 2B model artık toplama yapmıyor, yalnızca okuyor.
- Sohbet ilerleme metni genelleştirildi ("Okunuyor: 3/12").

## 0.2.1 — 3 Eylül 2026

- **Düzeltme (sohbet bağlam aşımı):** ikinci soruda "request (4429 tokens) exceeds the available context size (4096)". Sidecar `parallel = 2` olduğundan slot başına 4.096 token var ve Türkçe ~1,8 karakter/token. Bütçe eklendi: 5 kaynak × 650 karakter, geçmiş kullanıcı 200 / asistan 320 karakter (markdown süsleri düşer), soru 400; sığmazsa kaynaklar sondan, sonra geçmiş düşer; yine aşarsa geçmişsiz/yarı kaynakla bir kez yeniden denenir. Uzun belge bölümü 2.600 karakter.

## 0.2.0 — 3 Eylül 2026

- **Sohbet (Faz 6 başlangıcı):** kenar çubuğunda "Sohbet" (⌘7). Soru → hibrit arama (6 kaynak, 900'er karakter alıntı) → yerel Qwen3.5-2B akışlı yanıt, kaynak numaralı [1]; numara/kaynak kartı → önizleme, çift tık → aç. Önizleme panelinde "Özetle" (çıkarılmış metnin ilk 4.000 karakteri). Son 4 tur bağlam; geçmiş bellekte. Model dosya sistemine dokunmaz. `AiClient::chat_stream` (SSE), `chat_ask`/`chat_cancel`, `chat-token` olayı. Ölçüm (M4 Pro, izole test): kaynaklı yanıt 1,4 sn, özet 1,6 sn. Autotest'e sohbet + özet adımı eklendi.
- Sohbet 2. adım: **uzun belge okuma** (metin 4.000 karakteri aşıyorsa ya da PDF > 6 sayfa: `extract_long` ile sayfalar sırayla, 12 bölüm × 3.000 karakter, bölüm notları → bütün özet; "Belge okunuyor: bölüm 3/6" ilerlemesi, `chat-progress`) ve **kalıcı sohbet geçmişi** (migration 0003 `chat_threads`/`chat_messages`; Geçmiş paneli, konu aç/sil, kaynaklar JSON). Ölçüm: 8 sayfalık kanun PDF'i 6 bölüm, 17 sn.

## 0.1.2 — 3 Eylül 2026

- **Düzeltme:** Paketlenmiş uygulamada PDF metni çıkarılamıyordu ("pdfium kütüphanesi yok"): `dizin_extract::pdfium` aday dizinlerine `Dizin.app/Contents/Frameworks` (ve yürütülebilir dizini) eklendi; uygulama açılışta ve PDFium indirmesi sonrası `pdfium::configure` çağırıyor. Belirti: yeni PDF sayıya giriyor ama embedding/etiket almıyor, iş üç denemeden sonra düşüyor.

- **Düzeltme:** Embedding/etiket isteği üç kez başarısız olunca (sidecar yeniden başlarken "error sending request") dosya 'error' durumuna düşüyor ve bir daha AI almıyordu; artık yalnızca çıkarma hatası dosyayı 'error' yapar. Açılışta `requeue_transient_errors` eski AI hatalarını 'extracted'a, PDFium hatalarını (kütüphane varsa) yeniden çıkarma kuyruğuna alır.

## 0.1.1 — 3 Eylül 2026

- **Düzeltme:** Plus profiline geçince (768 boyut) vektör tablosu 256 boyutta kaldığı için AI aşaması sessizce hata veriyor, yeni klasörler embedding/etiket almıyor ve durum çubuğu "AI kapalı" gösteriyordu. Artık boyut değişince vektör tablosu otomatik sıfırlanıp embedding'ler yeniden üretiliyor (`reset_vec_table`); indeksleme hataları durum çubuğunda kalıyor (boşta emit'i silmiyor).
- Durum çubuğu: sidecar başlamadıysa ama AI açık ve modeller hazırsa "AI beklemede" (kapalı değil); boşta açıklaması ("pil modu…") görünür.
- Ayarlar anahtarları WebKit'te bozuk çiziliyordu (knob konumsuz) → düzeltildi.
- Kalıcı günlük: `~/Library/Application Support/Dizin/logs/dizin.log.<gün>` (info); destek için.

## Yayınlanmamış (v0.1.0 hedefi — v1.0 public beta yolu)

### Eklendi (3 Eylül 2026, dogfooding geri bildirimi)
- Klasör görünümü: **Liste / Izgara** seçimi (araç çubuğu, kalıcı). Liste modunda sütunlar (Ad, Etiket, Tür, Boyut, Değiştirilme) ve başlığa tıklayarak sıralama; ızgara modunda kartlar + görsel küçük resmi, sıralama seçicisi. Sıralama istemci tarafında (`Intl.Collator`, sayısal).
- İndeksleyici **iptal bayrağı** (`dizin_pipeline::Cancel`): tarama, çıkarma, embedding ve etiket adımları adım arasında kesilebilir; kiralanmış işler kuyruğa geri bırakılır (`Index::release_job`), yarım taramada `mark_unseen_deleted` çalışmaz.
- **Kök kaldırma artık beklemez**: `remove_root` süren işi keser, `RemoveRoot` kuyrukta öne alınır; kesilen iş `Rescan(None)` ile sona eklenir. UI kökü "Kaldırılıyor…" gösterir (`removing_root_ids`), izleyici kaldırma bittikten sonra yeniden başlar.
- Durum çubuğunda **Durdur / Sürdür**: `pause_indexing` süren geçişi keser ve otomatik işleri (izleyici, AI kuyruğu) bekletir; `resume_indexing` tam geçişle sürdürür (`index-progress` `phase: "paused"`).
- **Düzeltme (etiketleme verimi):** `drain_label_queue` `max` kontrolü parti içindeydi; parti parti çalıştırmada (`Some(1)`) her 8 kiralanan işten 7'sinin LLM sonucu atılıyor, işler kirada kalıp sonraki tıkta yeniden hesaplanıyordu. Kontrol parti sonuna alındı. Paket duman testi (`DIZIN_AUTOTEST`, izole `DIZIN_DATA_DIR`) yakaladı: 16 dosya, embedding+etiket+arama+organize 11 sn, sidecar çıkışta kapanıyor.
- Otomatik güncelleme (uçtan uca doğrulandı: 0.0.9 test kopyası yerel latest.json ile 0.1.0'ı indirip kendini değiştirdi ve yeniden başladı; ilk yayın https://github.com/Muharrem-Can/dizin-releases/releases/tag/v0.1.0): Tauri updater (minisign imzalı `.app.tar.gz` + `latest.json`, endpoint `dizin-releases` deposu), açılışta sessiz denetim + toast, Ayarlar'da 'Güncellemeleri denetle'; `release-macos.sh` updater artefaktlarını ve `latest.json`'ı üretir. Açık anahtar tauri.conf.json'da; gizli anahtar `~/.tauri/dizin.key` (parolalı, kullanıcıda).
- macOS imza + notarization tamamlandı (3 Eyl 2026): Developer ID Application (takım N9VVX64ZZS), sertleştirilmiş çalışma zamanı, `notarytool submit --wait` Accepted (~30 sn), `stapler staple` .app + .dmg. Gatekeeper `spctl` accepted. Duman testi imzalı pakette geçti.
- macOS paketleme: `pnpm tauri build` ile `.app` + `.dmg`; paket içi sidecar/dylib/PDFium/OCR çözümlemesi (`bundle_sidecar_path`, `bundle_frameworks_dir`), `libpdfium.dylib` Frameworks'e eklendi. İmzasız (ad-hoc); Developer ID + notarization sonraki adım.
- Uygulama ikonu yenilendi: kaynak `apps/desktop/src-tauri/icons/icon.svg` (512×512, bere + büyüteçli klasör); `pnpm tauri icon` ile .icns/.ico/PNG/Windows Store/iOS/Android setlerinin tamamı üretildi. Şablon artıkları (`public/vite.svg`, `tauri.svg`) kaldırıldı.
- **Toplu veri klasörleri AI dışı:** aynı klasörde aynı uzantıdan ≥ 200 dosya ve klasörün ≥ %90'ı (kök hariç) "veri seti" sayılır (`Index::refresh_bulk_files`, `temp.bulk_files`); embedding/LLM etiketi almaz, bekleyen işleri düşer (`drop_ai_jobs_for_bulk`); metadata + FTS'te kalır. Sebep: Downloads'taki 23 bin mahkeme kararı JSON'u (13kjson/, snapshot_json/) etiket kuyruğunun %88'iydi.
- **Düzeltme (arayüz donması / "etikete basınca takılıyor"):** sebep yetim sidecar'lardı — uygulama SIGKILL ile ölünce (dev yeniden derleme, çökme, zorla kapatma) llama-server hayatta kalıyordu; 11 yetim aile 12 GB tutup takası doldurdu. Unix'te sidecar bekçi kabuk sarmalayıcısıyla başlar (ana süreç ölünce SIGTERM), `dizin_models::kill_orphans` açılışta ebeveynsiz llama-server ağaçlarını kapatır (sidecar.json'daki canlı oturum korunur). Windows için iş nesnesi (Job Object) yapılacak.
- **Görsellerde yazı tanıma (OCR, macOS):** `tools/dizin-ocr` (Swift, Apple Vision, Neural Engine) uzun ömürlü yardımcı süreç; `dizin_extract::ocr` boru üzerinden konuşur (ısınma ~15 sn bir kez, sonra 0,3–1 sn/görsel, ölçüldü). OCR metni `content.text_excerpt` olur → metin arama, embedding ve etiketleme. EXIF yönü dikkate alınır. Ayar `ocr_enabled` (varsayılan açık), `ocr_seed` ile var olan görseller bir kez kuyruğa alınır; ayar açılınca `RequeueImages`. Tauri `tauri.macos.conf.json` externalBin; `scripts/build-ocr.sh`, dev.sh ve CI (macOS) derler. Diğer platformlarda OCR atlanır, EXIF çıkar.
- AI yükü ayarı (`Settings.ai_intensity` low/balanced/high): etiketleme eşzamanlılığı 1/2/4, çıkarma paralelliği 2 / çekirdek÷2 / tümü; düşükte her partiden sonra parti süresi kadar bekleme (%50 görev döngüsü). Embedding ve etiket kuyrukları parti parti çekilir (`drain_embed_queue` `max`).
- "Yalnızca boştayken" (`ai_only_when_idle`): `dizin_core::power::user_idle_secs` (macOS `ioreg` HIDIdleTime) 2 dk girdi yoksa AI aşamaları çalışır; kullanıcı dönünce parti sonunda durur, 2 dk'lık `Ai` tıkı boşta yeniden dener.
- Depolama temizliği: Ayarlar › Hakkında › **Temizle** (`db_cleanup` → `IndexerCmd::Cleanup` → `Index::cleanup`): silinmiş dosya satırları kalıcı silinir (CASCADE), FTS optimize, `wal_checkpoint(TRUNCATE)`, `VACUUM`; `cleanup-done` olayı toast gösterir. Büyük silmeden sonra otomatik WAL checkpoint. Ölçüm (3 Eyl): 699 MB dosyada 313 MB boş sayfa + 94 bin silinmiş satır.
- Sorgu ayrıştırıcı zaman ifadelerini geniş tanıyor: çıplak ay adı ("haziran faturaları" → en son haziran, "aralık" → geçen aralık), "bu/geçen haziran", çıplak yıl ("2025 fatura" → 2025; eski ilke "yıl metinde kalır" kullanıcı isteğiyle değişti, çip kaldırılınca sözcük geri döner), ek almış biçimler ("dünkü", "bugünkü", "bu ayki", "geçen haftanın", "haziranda", "2025 haziranındaki") — `date_base` iki ek soyar. Çip etiketleri Türkçe ay adıyla ("haziran 2026").
- Kenar çubuğundaki etiketler artık sorguya sözcük eklemiyor; **etiket filtresi** olarak çalışıyor (`SearchOpts.category`): tıkla → yalnızca o etiketli dosyalar (sorgu boşsa "X etiketli dosyalar" listesi), tekrar tıkla → filtre kalkar. Arama kutusunun altında kaldırılabilir "Etiket: X" çipi; metindeki kategori ipuçları çip olmaktan çıkıp sözcük olarak sorguya döner. Kategori çipleri görünen adla gösterilir (`fatura_dekont` yerine "Fatura ve Dekontlar").
- Kaynak kod türleri varsayılan olarak indekslenmiyor: `dizin_scan::DEFAULT_USER_IGNORE_GLOBS` (*.js, *.php, *.py, *.rs, stil, betik, derleme artığı, yapılandırma) ilk açılışta **kullanıcının düzenlenebilir listesine** (`Settings.extra_ignore_globs`, `ignore_seed`) tohumlanır; Ayarlar'da satır silinebilir, "Varsayılanlara dön" düğmesi var. JSON/XML/CSV/HTML bilerek dışarıda. Kullanıcı kalıpları artık büyük/küçük harf duyarsız; izleyici tek dosya olayları da aynı filtreden (`should_index_path`) geçer.
- **Düzeltme (kök kaldırma saatlerce bekliyordu):** yığın örneği indeksleyiciyi `mark_unseen_deleted` içinde gösterdi — yeni hariç kuralları on binlerce dosyayı "görülmeyen" yaptı; `jobs` tablosunda `file_id` indeksi olmadığından her silme tam tarama yapıyordu ve tek transaction iptal edilemiyordu. Migration `0002_jobs_file_id.sql` (`idx_jobs_file`), silme 500'lük parçalarda kendi transaction'ında + iptal kontrolü + ilerleme mesajı (`scan_into_index_with`), tarayıcı yürüyüşü de `ScanOptions::cancel` ile durur. `scripts/dev.sh` artık `RUST_LOG=info` ile çalışır.
- Varsayılan hariç tutma: paket/bağımlılık klasörleri (`vendor`, `bower_components`, `Pods`, `DerivedData`, `site-packages`, `deps`, `_build`, `obj`, `coverage`…) ve macOS paketleri (`*.app`, `*.framework`, `*.xcodeproj`, `*.photoslibrary`…) — `dizin_scan::is_ignored_dir_name`.


### Faz 4 — Düzenle ve Geri Al (3 Eyl 2026)
- `dizin-cluster`: saf Rust HDBSCAN (+ k-means), 4.000×256'da 175 ms; `dizin-actions`: plan/uygula/geri al, güvenlik kuralları; `organize` orkestrasyonu (2B adlandırma, şablon klasör); yinelenenler (birebir + sürüm aileleri).
- Tauri: `organize_*`, `clusters_*`, `dupes_*`, `undo_*` komutları; CLI `organize`, `dupes`, `undo`.
- Güvenlik: bulut servis hesabı anahtarları ve jeton içeren dosyalar indekslenmez; silinen dosyanın içeriği DB'den temizlenir.

### Faz 3 — Arayüz MVP (3 Eyl 2026)
- Tauri uygulaması: tek sidecar yaşam döngüsü (5 dk boşta durdurma, `sidecar.json` paylaşımı), arka plan indeksleyici, 16 IPC komutu, asset protokolü ile görsel önizleme, `DIZIN_AUTOTEST`.
- React arayüz: arama (çipler, hibrit), klasör görünümü, ayarlar, ilk kurulum, durum çubuğu, tr/en, klavye; tarayıcı mock modu.

### Faz 2 — AI katmanı (3 Eyl 2026)
- Model Manager (devam edebilen SHA-256 doğrulamalı indirme, profil, PDFium), sqlite-vec KNN, ağırlıklı RRF hibrit arama (hit@5 44/44), iki parçalı embedding, kural + LLM etiketleme (19 sınıf).

### Faz 1 — Çekirdek indeks (3 Eyl 2026)
- SQLite WAL + migration + FTS5 external content + simetrik kök kırpma; paralel tarama, `.dizinignore`, watcher; PDFium; kural tabanlı sorgu filtreleri; 128k dosyada tarama 5 sn, arama p95 26 ms.

### Faz 0 — Doğrulama (2 Eyl 2026)
- llama-server sidecar (router modu), EmbeddingGemma-300M + Qwen3.5 karşılaştırması → Lite = 2B; spec v0.2.
