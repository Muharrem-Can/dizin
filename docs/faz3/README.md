# Faz 3 — Arayüz MVP (3 Eylül 2026)

Spec v0.2 §16 Faz 3: arama ekranı + önizleme, klasör görünümü, ilk kurulum akışı, ayarlar, durum çubuğu, Tauri event'leri ile ilerleme, klavye kısayolları, tr/en. Çıktı: iç kullanım için kullanılabilir uygulama (dogfooding).

## Mimari

```
apps/desktop/src-tauri/src/
  lib.rs          kurulum: okuyucu Index, ayarlar, AiManager (idle loop), indeksleyici iş parçacığı, asset scope, watcher, Rescan(None); Exit → sidecar stop; DIZIN_AUTOTEST
  state.rs        AppState { reader: Mutex<Index>, indexer, ai: Arc<AiManager>, settings, progress, watcher, models_downloading }
  settings.rs     Settings (meta tablosunda JSON)
  ai_manager.rs   tek sidecar: ilk ihtiyaçta başlar, 5 dk boşta durur, profil değişince yeniden; tüm process işleri Tauri runtime'ında (client() başka runtime'dan çağrılabilir)
  indexer.rs      kendi iş parçacığı + current_thread runtime + yazıcı Index; komut kanalı (AddRoot/Rescan/RemoveRoot/Changed/Ai); index-progress, stats-changed, roots-changed olayları
  commands.rs     IPC (ipc-contract.ts ile birebir): get_app_state, add_root, remove_root, rescan, search (auto/fts/hybrid, typing, exclude_chips), get_preview (asset URL), open/reveal, list_folder, label_counts, get/set_settings, models_status/download, ai_restart, set_user_label
apps/desktop/src/
  lib/ipc-contract.ts  sözleşme (tipler, olay adları, kategoriler)
  lib/ipc.ts           tipli invoke/listen + tarayıcı mock modu
  stores/ app/search/ui (Zustand) · i18n/ tr,en · app/ Search, Folder, Settings, FirstRun · components/
```

## Tasarım kararları
1. **İki SQLite bağlantısı:** komutlar okuyucu (`Mutex<Index>`, kilit await üzerinden tutulmaz), indeksleyici yazıcı; WAL + `busy_timeout 5000`. rusqlite bağlantısı `Sync` olmadığı için indeksleyici kendi iş parçacığında `current_thread` runtime ile `block_on` çalışır (spawn_blocking havuzu var).
2. **Sidecar yalnızca Tauri runtime'ında.** `tokio::process::Child` oluşturulduğu runtime'a bağlıdır; indeksleyici `AiManager::client()` çağırınca iş `tauri::async_runtime::spawn` ile ana runtime'a atlanır ve `reqwest` istemcisinin klonu döner (istemci runtime bağımsız). Uçtan uca testte hibrit arama ve indeksleyici embedding'i aynı sidecar'ı kullandı.
3. **Model Manager yaşam döngüsü (spec §6.3):** ilk AI ihtiyacında başlar, 30 sn'de bir kontrol, 5 dk boşta durur (`ai-status: stopped`), profil/ayar değişince durdurulup indeksleyiciye `Ai` komutu gönderilir, uygulama çıkışında 5 sn üst sınırla kapatılır.
4. **Görsel önizleme asset protokolü ile:** kökler `asset_protocol_scope().allow_directory` ile açılır; `image_src` Tauri `convertFileSrc` biçiminde (`asset://localhost/<encodeURIComponent>`); CSP `img-src asset: http://asset.localhost`.
5. **Çip kaldırma:** `exclude_chips` ile kaldırılan çipin kaynak ifadesi sorgu metnine geri döner, ilgili filtre türü sıfırlanır.
6. **Boş sorgu = son değiştirilenler** (`recent_files`), mod `list`.
7. **Sidecar paylaşımı:** uygulama (ve `dizin watch --ai`) çalışırken `<app_data>/sidecar.json` (URL + oturum anahtarı, 0600) yazar; CLI `AiSession::start_or_attach` ile önce bunu dener (`/health` 200 ise bağlanır, süreci durdurmaz), yoksa kendi sidecar'ını açar. Faz 2'deki "iki sidecar → 29 sn model yükleme" sorunu kapandı: `watch --ai` açıkken `search` 0,6 sn. `DIZIN_SIDECAR_URL`/`DIZIN_SIDECAR_KEY` ile elle de verilebilir.
8. **`DIZIN_AUTOTEST=<klasör>`:** UI'sız uçtan uca doğrulama (kök ekle → indeksleme → FTS/hibrit/liste arama → önizleme → klasör → watcher → çık). CI adayı (modeller gerektirir).

## Ölçümler (autotest, 5 dosyalık klasör, lite)
- Kök ekleme → çıkarma + embedding + LLM etiket (3 belge) tamamı: **4,2 sn** (sidecar soğuk başlatma dahil).
- Hibrit arama komutu: 10-13 ms (sorgu embedding dahil, sidecar sıcak); FTS 0 ms; liste 0 ms.
- Watcher: yeni dosya yazıldıktan ~1 sn sonra aramada.
- Çıkışta sidecar temiz kapandı.

## Arayüz (React 19 + Tailwind v4 + Zustand + TanStack Query/Virtual, 3,8k satır)

- **Ekranlar:** Arama (varsayılan; boş sorguda son değiştirilenler), Klasör görünümü (breadcrumb, alt klasör sayıları, etiket rozetleri), Ayarlar (kökler, AI profili + model durumu/indirme, izleme, pil, hariç tutma kalıpları, dil, hakkında/tanı), İlk kurulum (3 adım: klasör → modeller "Lite · 1,6 GB" indirme ilerlemesi veya Klasik'e atla → macOS izin notu).
- **Arama davranışı:** 150 ms debounce; önce `fts` (`typing: true`, önek) anında, `ai.state === "ready"` ise ardından `auto` (hibrit) — satırlar id ile yerinde güncellenir. Çipler kutunun altında, tıklayınca `exclude_chips` ile kaldırılır ve ifade sorguya döner. Sonuç satırı: ad, başlık, klasör, tarih, boyut, tür, etiket rozeti (kaynak: kural/✦ AI/kullanıcı; hover'da neden), fts/vec sıra numarası.
- **Önizleme:** görsel (asset protokolü), metin alıntısı (eşleşme vurgulu), etiketler + güven, dil, sayfa, EXIF; Aç / Finder'da göster; kullanıcı etiketi seçici (`set_user_label`).
- **Klavye:** ↑↓ seçim, Enter aç, ⌘Enter göster, ⌘K arama, Esc temizle, ⌘1/2/3 ekranlar.
- **Durum çubuğu:** `index-progress` (tarama/çıkarma/embedding/etiket sayaçları), kuyruklar, profil, AI durumu (hazır/başlıyor/kapalı/hata).
- **Tema:** sistem koyu/açık; CSS değişkenleri; sanal liste (56 px satır, 100k hazır).
- **Mock modu:** Tauri dışında (`pnpm dev`) 43 dosyalık sahte veri, kural tabanlı çip ayrıştırma, sahte ilerleme; `?firstrun=1`, `?ai=off`, `?slow=1`. Tarayıcıda görsel doğrulama bununla yapıldı.
- **Doğrulama:** `tsc` temiz, `pnpm build` 339 kB (gzip 105 kB); `DIZIN_AUTOTEST` gerçek uygulamada 3,3 sn'de kök ekle → indeks → arama → önizleme → klasör → watcher.

Bilinen eksikler: ✦ ipuçları yerel `title` ile (özel tooltip Faz 5); klasör görünümünde alt klasörler ↑↓'a dahil değil; Vitest/Playwright yok; boyutlar ondalık (Finder gibi); Windows için mutlak yol `FileRow.path` alanı önerisi (şu an `root_path + rel_path`).

## Spec v0.3'e işlenecekler
- §6.3: uygulama `sidecar.json` yazar; CLI `start_or_attach`; profil değişimi sidecar'ı yeniden başlatır.
- §7: `status` yalnızca çıkarma; embedding/etiket tablolarda (Faz 2 notu tekrarı).
- §11: mock modu ve `DIZIN_AUTOTEST` geliştirme/CI araçları olarak; iki bağlantı (okuyucu/yazıcı) mimarisi; indeksleyici iş parçacığı.
- §14: asset protokolü kapsamı yalnızca kullanıcı kökleri (`allow_directory`), CSP `img-src asset:`.
