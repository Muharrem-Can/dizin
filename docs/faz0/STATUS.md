# Faz 0-4 ✓ · **Faz 5 sürüyor** (kendi başıma yapılabilenler bitti; imza/updater/Windows-Linux testi kullanıcı gerektiriyor) — 3 Eylül 2026

Karar ve bulgular: `docs/faz0/README.md` (Sonuçlar) ve `docs/adr/0002-sidecar-vs-inprocess.md` (Kalite kararı).

## Özet
- Lite profil = EmbeddingGemma-300M + **Qwen3.5-2B**; 0.8B yalnızca Ultralite. Model indirme hedefi 1,6 GB.
- LLM ile sorgu ayrıştırma v1'den çıkarıldı (ham sorgu + kural filtreleri).
- Embedding: ubatch 512, alıntı 600 karakter, istek başına ≤ 8-16 belge → ayak izi ~0,6 GB, 90 belge/sn.
- Taksonomiye `görsel` eklendi; `mevzuat_talimat`, `dilekçe_hukuki`, `rehber_kılavuz` önerildi (spec v0.2).
- NFC normalizasyonu tüm karşılaştırmalarda; pdf-extract → PDFium (Faz 1).

## Git
Repo `git init` edildi, dosyalar staged, **commit yok** (kullanıcı istemedi). `models/cache/`, `binaries/*`, `docs/faz0/report-*` ve `sample-*` git dışı.

## Faz 1 özeti (ayrıntı: `docs/faz1/README.md`, kararlar: `docs/adr/0003`)
- `dizin-index`, `dizin-scan`, `dizin-search` crate'leri; PDFium; `dizin index|search|watch|stats`; 59 test; 10k dosya 292 ms, 128k dosya 5 sn tarama / 91 sn çıkarma; arama p95 26 ms.
- Kod tarafında hâlâ bekleyen v0.2 maddeleri: Ultralite şablon adı, iki parçalı embedding ortalaması (Faz 2).

## Faz 3 durumu (ayrıntı: `docs/faz3/README.md`)
- Backend ✓: `dizin-pipeline` crate'i (CLI + Tauri ortak), Tauri `AppState`/`AiManager` (tek sidecar, 5 dk boşta, `sidecar.json` paylaşımı)/indeksleyici iş parçacığı/16 IPC komutu/olaylar, `DIZIN_AUTOTEST` uçtan uca geçti (4,2 sn), CLI `start_or_attach`.
- Frontend ✓: React arayüzü (arama, klasör, ayarlar, ilk kurulum, durum çubuğu, tr/en, klavye), mock modu; tarayıcıda görsel kontrol yapıldı, `pnpm build` temiz. Dogfooding: `scripts/dev.sh app`.
- Faz 4 için UI'a eklenecek: Düzenle (küme kartları, önizleme ağacı, Uygula), Yinelenenler, Geri al ekranları + `organize_*`, `dupes_*`, `undo_*` IPC komutları (sözleşmeye eklenecek).

## Faz 5 durumu (ayrıntı: `docs/faz5/README.md`)
- ✓ CI (3 OS test/clippy/frontend/Tauri derleme) ve release (tauri-action, 4 hedef, taslak) iş akışları; pil modu kısıtlaması; Windows `\\?\` öneki; kod/JSON alıntısı 1.500 karakter; CHANGELOG.
- Kullanıcı gerektiren: Developer ID/notarization, Windows kod imzası, updater anahtarı, Windows/Linux çalışma zamanı testi.

## Faz 4 backend (UI'dan bağımsız, Faz 3 beklenirken başlandı)
- ✓ `dizin-actions`: plan (taşı/yeniden adlandır/mkdir/çöp), doğrulama (kök dışı yok, korumalı dizinler, üzerine yazma yok, uygulama öncesi mtime/boyut kontrolü), `actions` günlüğü, ters sırayla geri alma, indeks `rename_file` senkronu; 4 test.
- ✓ `dizin-pipeline::dupes`: birebir (boyut → tam blake3) + sürüm aileleri (KNN cosine ≥ 0,96 + Jaro-Winkler ad ≥ 0,8); Downloads üst düzeyde 171 birebir grup (308 MB), 8 sürüm ailesi, 1 sn.
- ✓ CLI `dupes`, `undo`.
- ✓ `dizin-cluster` HDBSCAN (4.000×256 → 175 ms), `organize` orkestrasyonu (HDBSCAN + gürültü ataması → temsilciler → 2B ad, klasör şablondan → `clusters` → plan/apply), CLI `organize`, Tauri komutları (`organize_*`, `clusters_*`, `dupes_*`, `undo_*`), autotest'te uçtan uca (kümele → taşı → geri al) geçti. Ayrıntı: `docs/faz4/README.md`.
- ✓ **Güvenlik bulgusu ve düzeltme:** bulut servis hesabı anahtarları (Firebase/GCP JSON) indekslenmişti → `NEVER_INDEX_FILES` genişletildi + içerikte özel anahtar/jeton tespiti (alıntı saklanmaz) + silinen dosyanın içeriği DB'den temizlenir.
- ✓ UI: Düzenle / Yinelenenler / Geri al ekranları (⌘4/5/6), önizleme modalı, toast/undo; `pnpm build` ve Tauri derlemesi temiz; tarayıcı mock'unda görsel kontrol; uygulama autotest'inde kümele → uygula → geri al geçti.
- Görsel pHash (spec §10.3 aşama 2) `dizin-extract`'e eklenmedi (image decode maliyeti; v1.1). Kümede "zaman ile ikincil bölme" (§8 adım 4) yalnızca yıl aralığı bilgisi olarak var.

## Faz 2 özeti (ayrıntı: `docs/faz2/README.md`)
- Model Manager (indirme/devam/SHA-256, profil, PDFium yerleşimi, sidecar config), sqlite-vec KNN + etiketler, RRF hibrit arama, iki parçalı embedding, kural + LLM etiketleme, `models|eval` komutları, `index --ai`, `watch --ai`; 94 test.
- Ölçüm (Downloads üst düzey 2.871 dosya, lite): kural etiketi %81, embedding 94 belge/sn, LLM etiket 757 ms/dosya, hibrit arama hit@5 44/44 · hit@1 42/44 · 2,5 ms/sorgu.
- Kalan: LLM etiket kuyruğunda 474 dosya (`index --ai` ile devam eder); Ultralite şablon adı fonksiyonu var ama kümeleme Faz 4'te.

## Sonraki adımlar (Faz 5 kalanları — kullanıcı gerektirir)
1. Dogfooding: `scripts/dev.sh app` ile uygulamayı kullan; ilk kurulumda kök ekle (Downloads), modeller repo içi `models/cache`'ten (env) gelir.
2. Developer ID sertifikası + notarization denemesi (sidecar/dylib/pdfium hardened runtime), Windows kod imzası.
3. Updater anahtar çifti (`pnpm tauri signer generate`) → `tauri.conf.json` `plugins.updater` + release.yml sırları.
4. Windows ve Linux'ta çalışma zamanı doğrulaması (CPU'da 2B gecikmesi, Vulkan, WebView2/WebKitGTK).
5. Spec v0.3 (Faz 1-5 notları: `docs/faz*/README.md` "Spec v0.3'e işlenecekler" bölümleri).
6. İsteğe bağlı: `ClusterDto` rozet alanları, kümeyi böl, organize iptali, pHash, tray hızlı arama (v1.x).

## Eski adımlar (Faz 3 — tamamlandı)
1. Tauri: Model Manager'ı uygulama yaşam döngüsüne bağla (tek sidecar, 5 dk boşta durdurma, `ai_doctor` → gerçek Model Manager), ilk kurulum akışı (klasör seç → `ensure_models` ilerleme → macOS izinleri).
2. Arama ekranı: `search_hybrid` + çipler + önizleme; yazarken arama (`prefix_last`, 150 ms debounce); klavye kısayolları; durum çubuğu (kuyruklar, profil).
3. Klasör görünümü + etiket rozetleri; Ayarlar (kökler, profil, hariç tutmalar); tr/en.
4. Arka plan indeksleme: `dizin-scan::watch` + kuyruklar Tauri tarafında (tokio task), ilerleme event'leri.
5. ~~CLI: `DIZIN_SIDECAR_URL` ile çalışan sidecar'a bağlanma.~~ ✓ (`sidecar.json` + `start_or_attach`)

## Eski Faz 2 adımları (tamamlandı)
1. `dizin-models`: indirme UI'ı/ilerleme, profil seçimi, PDFium'u da `<app_data>/bin`'e yerleştirme.
2. `dizin-ai`: iki parçalı embedding ortalaması, Ultralite şablon adı; embedding kuyruğu (`jobs.kind=embed`, ubatch 512, ≤16 belge/istek) → `file_vec`.
3. `dizin-search`: ağırlıklı RRF (FTS AND + vektör), `fixtures/faz0-queries.json` ile ağırlık ayarı; kural motoru + LLM etiketleme (`jobs.kind=label`, 19 sınıf) → `labels`.
4. CLI: `dizin search` hibrit; `dizin index` embed/label aşamaları; `docs/faz2/`.

## Eski adımlar
1. ~~Spec v0.2~~ ✓ `docs/spec/dizin-teknik-spec.md` (11 değişiklik, §0 günlük); kopya `~/Downloads/dizin-teknik-spec-v0.2.md`. Kodda henüz yansımayan v0.2 maddeleri: taksonomideki 3 yeni sınıf (`mevzuat_talimat`, `dilekçe_yazışma`, `rehber_kılavuz`) `dizin-core::Category`'ye eklenecek; Ultralite şablon adı; iki parçalı embedding ortalaması.
2. Faz 1: `dizin-index` (SQLite WAL + FTS5 + sqlite-vec), `dizin-scan` (jwalk + notify), `dizin-extract` PDFium, CLI `index`/`search`.
3. Tauri: `pnpm tauri dev` ile etkileşimli deneme (arayüzdeki "Sidecar testini çalıştır").

## Ortam
```bash
export PATH="$HOME/.cargo/bin:$PATH"
export DIZIN_MODELS_DIR="$PWD/models/cache"
export DIZIN_LLAMA_SERVER="$PWD/apps/desktop/src-tauri/binaries/llama-server-aarch64-apple-darwin"
cargo run -p dizin-cli -- doctor
cargo run -p dizin-cli -- bench ~/Downloads --queries fixtures/faz0-queries.json
DIZIN_AUTODOCTOR=1 ./target/debug/dizin-desktop
```

## Dogfooding geri bildirimi (3 Eylül 2026)
- ✓ Klasör görünümü liste/ızgara + sütun sıralama (`FolderTable`, `FolderGrid`, `ui.folderView/folderSort`).
- ✓ Kök kaldırma ağır taramada takılıyordu → iptal bayrağı + kaldırma önceliği + "Kaldırılıyor…" durumu + Durdur/Sürdür (`pause_indexing`/`resume_indexing`).
- ✓ Varsayılan hariç listesine paket klasörleri (`vendor` vb.) ve macOS paketleri eklendi.
- ✓ İkinci kök bulgusu: toplu 'görülmeyen' silme `jobs.file_id` indeksi olmadan saatler sürüyordu → migration 0002 + parçalı/iptal edilebilir silme + ilerleme; tarayıcı yürüyüşü de iptalle durur.
- Doğrulama: `cargo test` 120+ ✓, clippy 0 uyarı, `tsc`/`pnpm build` ✓, mock UI görsel kontrol. Gerçek uygulamada kaldırma akışı kullanıcı tarafından denenecek.
- ✓ Kaynak kod türleri (*.js/*.php/*.py…) kullanıcı listesine tohumlandı (`ignore_seed`); Ayarlar'da silinebilir, 'Varsayılanlara dön' var.
- ✓ Etiket tıklaması = filtre (toggle), sorguya sözcük eklemiyor (`SearchOpts.category`, `search.category`).
- ✓ Tarih ayrıştırma: çıplak ay/yıl ve ek almış göreli ifadeler (dünkü, bu ayki, haziranda) filtreye dönüşüyor.
- ✓ AI performans ayarı (düşük/dengeli/yüksek) + yalnızca boştayken; depolama temizliği (Temizle: purge + optimize + checkpoint + VACUUM).
- ✓ OCR (macOS Apple Vision, `dizin-ocr` yardımcısı): görsellerdeki yazı arama/etiketlemeye girer. Görsel açıklama (VLM) yapılmadı; ikinci adım, kapalı varsayılan planı.
- ✓ Yetim sidecar düzeltmesi (bekçi sarmalayıcı + açılış temizliği); Windows Job Object bekliyor.
- ✓ Toplu veri klasörleri (JSON dökümleri) AI aşamalarından çıkarıldı (eşik 200 dosya / %90).
- ✓ macOS paketleme, Developer ID imzası ve notarization (`dizin-notary` anahtarlık profili, takım N9VVX64ZZS): `target/release/bundle/macos/Dizin.app` + `dmg/Dizin_0.1.0_aarch64.dmg`; paket içi çözümleme duman testiyle doğrulandı. Sonraki: Developer ID + notarization.
- Faz 5 kalanlar: Windows kod imzası + Job Object, updater anahtarı, Windows/Linux çalışma zamanı testi, spec v0.3.
- ✓ Otomatik güncelleme: updater anahtarı (~/.tauri/dizin.key, kullanıcıda), `dizin-releases` deposu, v0.1.0 yayında, akış uçtan uca test edildi. `scripts/release-macos.sh` tek komut (gh ile yayın).
- 0.1.1 (3 Eyl): Plus'a geçişte vektör tablosu boyut uyuşmazlığı (sessiz AI hatası) düzeltildi; hata görünürlüğü, 'AI beklemede', Switch WebKit düzeltmesi, kalıcı günlük dosyası. Yayın: kullanıcı `scripts/release-macos.sh` → kurulu 0.1.0 updater ile güncellenir (gerçek dünya testi).
- 0.2.0: Sohbet ekranı (kaynaklı yanıt + özet, akışlı), uzun belge okuma (bölüm bölüm), kalıcı geçmiş (migration 0003). Sonraki: belgeye soru (UI), güvenli eylemler, spec v0.3, Windows Job Object.
- 0.2.1: sohbet bağlam bütçesi (slot 4.096 token; 5×650 kaynak, kırpılmış geçmiş, aşımda yeniden deneme).
- 0.3.0 (7 Eyl): sohbet işlem modu (niyet → fatura olguları JSON + belirleyici Türkçe tutar ayrıştırma → Rust'ta toplam/sayı/en büyük/liste, doc_facts önbelleği). Sonraki: spec v0.3, Windows Job Object, belgeye soru düğmesi.
- 0.4.0 (7 Eyl): telefondan bağlanma (yerel ağ servisi + QR + mobil düzen + yükleme). Eşleşme iki kademeli: QR gizli parçası (`#pair=`) + bilgisayar ekranında 6 haneli kod (2 dk, 5 deneme) → cihaz anahtarı; portu bulan biri eşleşme bile başlatamaz (403). Tarayıcı ve curl ile uçtan uca doğrulandı. Sonraki: Seçenek B (Tailscale notu/test), HTTPS seçeneği, telefon sekme çubuğu, spec v0.3.
