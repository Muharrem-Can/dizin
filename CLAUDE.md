# Dizin — Claude Code proje kuralları

Yerel AI destekli dosya yöneticisi. Teknik spec: `docs/spec/dizin-teknik-spec.md` (**v0.2**, Faz 0 bulguları işlenmiş; v0.1 yanında). Faz 0 sonuçları `docs/faz0/`, kararlar `docs/adr/`. Dil: Türkçe yorum ve dökümantasyon, İngilizce tanımlayıcılar.

## Yapı
- `crates/dizin-*` — Tauri'den bağımsız çekirdek. `apps/desktop` bu crate'leri kullanan ince Tauri katmanı.
- `crates/dizin-cli` — `dizin` komutu; pipeline'ı UI olmadan çalıştırmak ve benchmark için.
- `models/manifest.json` — model ve sidecar sürümlerinin tek kaynağı. Sürüm değişikliği yalnızca burada.
- `models/cache/`, `apps/desktop/src-tauri/binaries/` git'te yok; `scripts/fetch-llama-server.sh` ve Model Manager doldurur.

## Değişmez kurallar
- LLM dosya sistemine dokunmaz. LLM yalnızca şema doğrulamalı JSON üretir; eylemler `dizin-actions` üzerinden, kullanıcı onayıyla.
- AI olmadan da çalışır: metadata + FTS5 her zaman ayakta; sidecar yoksa "Klasik" moda düş, hata verme.
- Türkçe metin: `to_lowercase()` kullanma, `dizin_core::text::tr_lowercase` kullan. Yollar NFC normalize.
- Sidecar Unix'te `/bin/sh` bekçi sarmalayıcısıyla başlar (`Sidecar::pid()` = sarmalayıcı); ana süreç ölünce kapanır. Açılışta `kill_orphans`. Yalnızca `127.0.0.1`, oturum başına API anahtarı, `--no-webui`. Router modunda modeller `presets.ini` ile tanımlanır (`version = 1`, mutlak yollar); `--models-dir` kullanılmaz.
- Faz 0 kararları geri açılmaz: Lite = Qwen3.5-2B (0.8B yalnızca Ultralite); LLM sorgu ayrıştırma yok (kural tabanlı filtre, ham sorgu); embedding ubatch 512 + alıntı 600 karakter; görseller LLM'e gitmez (OCR metni gider: `dizin_extract::ocr`, macOS `dizin-ocr` yardımcısı, `scripts/build-ocr.sh`; `tauri.macos.conf.json` externalBin).

## Komutlar
- Rust: `~/.cargo/bin/cargo` (rustup `--no-modify-path` ile kuruldu; PATH'te olmayabilir).
- Test: `cargo test --workspace --exclude dizin-desktop` · Clippy: `cargo clippy --workspace --exclude dizin-desktop --all-targets`
- CLI: `dizin index <klasör> [--ai --profile lite]` · `dizin search "<sorgu>" [--fts]` · `dizin watch <klasör> [--ai]` · `dizin stats` · `dizin models status|download|pdfium` · `dizin eval` · `dizin doctor` · `dizin bench` (`--db`/`DIZIN_DB`; modeller `DIZIN_MODELS_DIR`, binary'ler `DIZIN_BIN_DIR`, profil `DIZIN_PROFILE`)
- Karşılaştırmalı ölçümlerde `--profile lite` (256-dim); otomatik profil 24 GB makinede Plus (768-dim) seçer ve `file_vec` boyutu DB'de sabitlenir.
- Embedding/etiket durumu `files.status`'ta değil: `file_vec` ve `labels` tabloları + `jobs` kuyruğu. `set_embedding` DELETE+INSERT (vec0'da INSERT OR REPLACE çalışmaz). Profil boyutu DB'dekinden farklıysa `backfill_ai_jobs` `reset_vec_table` ile tabloyu sıfırlar (embedding'ler yeniden üretilir).
- İndeks şeması: `crates/dizin-index/migrations/*.sql` (user_version tabanlı; yeni değişiklik = yeni dosya, eskisine dokunma). FTS senkronu Rust tarafında: files/content'e yazan her yol `fts_delete` → değişiklik → `fts_insert` sırasını korumalı (ADR-0003).
- Metin: FTS'e giren her şey `dizin_core::text::fold_stem`'den geçer (indeks ve sorgu simetrik); embedding girdisi yalnızca NFC, katlanmaz.
- PDF: PDFium (`scripts/fetch-pdfium.sh`, `DIZIN_PDFIUM_DIR`); pdf-extract kullanılmaz. PDFium çağrıları `dizin_extract::pdfium::with` mutex'i altında.
- macOS sürüm paketi: `scripts/release-macos.sh` (Developer ID imza + notarization + mühür). Kullanıcının kabuğunda cargo PATH'te olmayabilir; betikler PATH'i kendileri ayarlar.
- Günlük: release'te `<app_data>/logs/dizin.log.<gün>` (info); geliştirmede `RUST_LOG` ile stderr de.
- Arayüz tasarımı: belirteçler `apps/desktop/src/index.css` (simge çivit mavisi; `--font-display` = `ui-rounded`), primitifler `components/ui.tsx`. Dar ekran (≤700 px) tek eşik: `useIsNarrow()` (JS) ve `narrow:` Tailwind varyantı (CSS) — yeni eşik ekleme. Telefon kabuğu `App.tsx` `Shell` (TabBar + çekmece + alttan sayfa önizleme); masaüstünde gömme içerik kartı. Ekran başlıkları `font-display`; dokunma hedefleri dar ekranda ≥ 40 px, metin girdileri 16 px (iOS yakınlaştırmasın).
- Tauri: `scripts/dev.sh app` (env'leri ayarlar). UI'sız doğrulama: `scripts/dev.sh autotest <klasör>`. Arayüz tek başına: `pnpm dev` (mock). IPC sözleşmesi `apps/desktop/src/lib/ipc-contract.ts` — Rust `commands.rs` ile birebir; yeni komut ikisine de eklenir. **Her komut `#[tauri::command(rename_all = "snake_case")]` taşır** (Tauri varsayılanı argümanları camelCase bekler; `root_id` → `rootId` hatası bundan çıktı). `DIZIN_AUTOTEST` IPC serileştirmesini atlar, bu tür hatayı yakalamaz; komut ekleyince gerçek uygulamada dene.
- Uzun pipeline adımları (`scan_into_index`, `drain_*_queue`) `&Cancel` alır; Tauri indeksleyicisi kaldırma/duraklatmada süren işi keser ve `RemoveRoot`'u öne alır. CLI `&Cancel::default()` geçer. Kesilen iş kiralarını `release_job` ile bırakır. Taramada 'görülmeyen' silme parçalı (500) ve iptal edilebilir (`scan_into_index_with`); dosya başına silme yapan her sorgu `jobs(file_id)` indeksine (migration 0002) dayanır — yeni tabloya `file_id` ile silme eklerken indeksini de ekle.
- Varsayılan hariç tutma: `DEFAULT_IGNORE_DIRS` (paket klasörleri dahil) + `DEFAULT_IGNORE_DIR_SUFFIXES` (macOS paketleri); tek giriş `dizin_scan::is_ignored_dir_name`. Kaynak kod türleri sabit listede değil, `DEFAULT_USER_IGNORE_GLOBS` ile kullanıcı listesine tohumlanır (`settings::IGNORE_SEED`; kalıp ekleyince sürümü artır). İzleyici tek dosya olayları `dizin_scan::should_index_path` ile aynı filtreden geçer.
- Toplu veri klasörleri (`refresh_bulk_files`: klasörde aynı uzantıdan ≥200 dosya, ≥%90 pay) embedding/etiket almaz; `backfill_ai_jobs` her geçişte tazeler.
- AI aşamaları `extract_and_ai` içinde parti parti (`max: Some(1)`) çalışır; `ai_intensity` eşzamanlılık/görev döngüsü, `ai_only_when_idle` `user_is_idle(120)` ile karar verir. Depolama temizliği `Index::cleanup` (yazıcı bağlantı, transaction dışı; VACUUM uzun sürebilir).
- Telefon servisi (`remote.rs`, axum): komut adı → aynı komut fonksiyonu (`dispatch`; yeni komut eklenince buraya da ekle), `DESKTOP_ONLY` listesi 403, olaylar `AppState.event_bus` (lib.rs'te `app.listen` ile beslenir; yeni olay adı eklenince listeye ekle), dosya erişimi kök içi. Eşleşme: QR gizli parçası (`RemoteHandle.qr_secret`, servis başına) + 6 haneli kod (`AppState.pairing`, 2 dk/5 deneme) → cihaz anahtarı (`meta.remote_devices`, `load_devices`/`save_devices`). Arayüz `isRemote` (ipc.ts): anahtar yoksa `PairScreen`; fetch + tek SSE. Test: `DIZIN_REMOTE=1 DIZIN_REMOTE_TOKEN=x` (sabit geliştirme cihazı).
- Sohbet işlem modu: `detect_intent` (toplam/sayı/liste/en büyük) → `run_operation`; fatura olguları `dizin_ai::extract_invoice` (tutar `find_total_tr` ile metinden, model yedek) → `doc_facts` (migration 0004). Hesap modele bırakılmaz.
- Sohbet (`commands_chat.rs`): yanıt yalnızca hibrit arama kaynaklarına dayanır, kaynak numaralı; eylem yok. Akış `chat-token`; `AiClient::chat_stream` SSE. Bağlam: `parallel = 2` → slot başına 4.096 token, Türkçe ~1,8 karakter/token; prompt bütçesi `commands_chat.rs` sabitlerinde (kaynak/geçmiş kırpma). Uzun belge: `dizin_extract::extract_long` (60 sn) + bölüm notları → özet; geçmiş `chat_threads`/`chat_messages` (migration 0003, okuyucu bağlantıdan yazılır).
- Arama: çıplak yıl/ay adı zaman filtresidir (kullanıcı kararı, 3 Eyl 2026; `parse.rs` `date_base` ek soyar). Kenar çubuğu etiketleri `SearchOpts.category` ile kesin filtre (sorgu metnine sözcük eklenmez); metindeki kategori ipuçları yalnızca sözcükten çıkarım.
- İş mantığı `crates/dizin-pipeline` üzerinden paylaşılır; Tauri komutları ince kalır. Sidecar yalnızca Tauri runtime'ında (`AiManager`), indeksleyici kendi iş parçacığında (rusqlite Sync değil).
- Ortam: `DIZIN_MODELS_DIR`, `DIZIN_LLAMA_SERVER` ile yerel yolları geçersiz kıl.
