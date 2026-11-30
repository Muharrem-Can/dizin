# Faz 5 — Sertleştirme ve dağıtım (başladı 3 Eylül 2026)

Spec v0.2 §16 Faz 5: performans/throttling, pil modu, bozuk dosya dayanıklılığı, uzun yol/NFD/Türkçe karakter testleri, imzalama + notarization, updater, GitHub Actions release pipeline, crash raporu (isteğe bağlı), README ve web sayfası. Çıktı: v1.0 public beta (macOS + Windows; Linux "best effort").

## Yapılanlar
- [x] `.github/workflows/ci.yml`: 3 OS matrisinde cargo test/clippy (`-D warnings`), frontend tsc/build, Tauri derleme (sidecar + PDFium fetch script'leriyle).
- [x] `.github/workflows/release.yml`: `v*` etiketinde tauri-action ile 4 hedef (macOS arm64/x64, Linux x64, Windows x64), taslak ön-sürüm; imza/notarization/updater sırları belgelendi (kullanıcı ekler).
- [x] Pil modu (`dizin_core::power`): pilde çıkarma paralelliği 2, AI aşamaları ertelenir; 2 dk'da bir kuyruk kontrolü.
- [x] Windows uzun yol: `FileRow::abs_path` 240+ karakterde `\\?\` öneki (derlenmedi/test edilmedi — Windows makinesi yok).
- [x] Bozuk dosya dayanıklılığı: çıkarmada panik yakalama + 10 sn zaman aşımı (Faz 1), PDFium temiz hata (Faz 1), boş/sıfır bayt dosyalar (Faz 1 perf ağacı), NFD adlar (Faz 1 testleri).
- [x] CHANGELOG.md.

## Yapılamayanlar / kullanıcı gerektirenler
- **İmzalama ve notarization:** Developer ID sertifikası ve Apple hesabı gerekir; sidecar + 10 dylib + libpdfium'un hardened runtime ile imzalanması denenmeli (`com.apple.security.cs.allow-jit` gerekebilir). Windows kod imzalama sertifikası.
- **Updater:** `tauri-plugin-updater` için anahtar çifti (`pnpm tauri signer generate`) ve `plugins.updater.pubkey` + endpoint; anahtar üretimi kullanıcıya bırakıldı.
- **Windows/Linux doğrulaması:** CPU'da 2B etiket gecikmesi, Vulkan sidecar, WebView2/WebKitGTK; CI derlemesi var, çalışma zamanı testi yok.
- **Kullanıcı etkinliği duraklatması** (klavye/fare 2 sn) ve termal baskı: işletim sistemi kancası gerektirir; v1.x.
- **Crash raporu:** isteğe bağlı, eklenmedi.
- **Web sayfası:** yok; README var.

## Dogfooding bulguları
1. **`invalid args rootId for command list_folder`** (3 Eyl, ilk gerçek kullanım): Tauri v2 komut argümanlarını JS'te camelCase bekler; sözleşme snake_case. Düzeltme: 28 komuta `rename_all = "snake_case"`. `DIZIN_AUTOTEST` komut fonksiyonlarını doğrudan çağırdığı için IPC serileştirmesini test etmiyordu — öğrenim: gerçek webview üzerinden en az bir duman testi (Faz 5: Playwright/Tauri driver).

## Bilinen açık riskler
- Çıkarma zaman aşımında iş parçacığı sızıntısı (bozuk dosya 10 sn sonra arka planda sürebilir; PDFium mutex'i o sırada kilitli kalır).
- DB boyutu kod/JSON ağırlıklı klasörlerde ~7 KB/dosya (Faz 1 bulgusu); kod türünde alıntı 1.500 karaktere indirilebilir.
- 2B'nin Türkçe yazım hataları küme adlarında; kullanıcı düzenler.

## macOS paketleme (ilk aşama, imzasız) — 3 Eylül 2026

```bash
scripts/fetch-llama-server.sh && scripts/fetch-pdfium.sh && scripts/build-ocr.sh   # binaries/ dolu olmalı
cd apps/desktop && pnpm tauri build
```

Çıktı: `target/release/bundle/macos/Dizin.app` ve `target/release/bundle/dmg/Dizin_<sürüm>_aarch64.dmg`.

Pakete girenler: `Contents/MacOS/llama-server` + `dizin-ocr` (externalBin, `tauri.macos.conf.json`), `Contents/Frameworks/` altında llama.cpp dylib'leri + `libpdfium.dylib`. Modeller pakete girmez; ilk açılışta Model Manager `~/Library/Application Support/Dizin/models/` altına indirir (`DIZIN_MODELS_DIR` ile değiştirilebilir). Uygulama paket içi yolları çalışma anında çözer (`ModelManager::sidecar_path` → exe yanı, `lib_dir` → Frameworks; `dizin_extract::ocr::helper_path` → exe yanı).

İmza: Developer ID sertifikası yokken Tauri ad-hoc imzalar. Aynı Mac'te çalışır; başka Mac'te Gatekeeper "tanımlanamayan geliştirici" uyarısı verir → sağ tık › Aç, ya da `xattr -dr com.apple.quarantine Dizin.app`. Dağıtım için: `APPLE_SIGNING_IDENTITY` + notarization (`APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`) — release.yml'de yer tutucular hazır.

Duman testi (paket içi çözümlemeyi doğrular): 
```bash
DIZIN_DB=/tmp/dizin-smoke.db DIZIN_MODELS_DIR=models/cache DIZIN_AUTOTEST=<küçük klasör> target/release/bundle/macos/Dizin.app/Contents/MacOS/dizin-desktop
```

### İmza ve notarization (Developer ID)

Gerekli sertifika **Developer ID Application** (Apple Development değil; o yalnızca geliştirme içindir, Gatekeeper başka Mac'te kabul etmez).
1. Xcode › Settings › Accounts › (hesap) › Manage Certificates › + › **Developer ID Application** → anahtarlıkta "Developer ID Application: Ad (TAKIM)" görünür (`security find-identity -v -p codesigning`).
2. Notarization kimliği (parola bir kez anahtarlığa, kimse görmez):
   `xcrun notarytool store-credentials dizin-notary --apple-id <Apple ID> --team-id N9VVX64ZZS --password <uygulamaya özel parola>`
   (Takım kimliği sertifikadaki `TeamIdentifier`; ad içindeki 6J6JQDSL4J kişisel kimliktir, takım değil.)
   (uygulamaya özel parola: appleid.apple.com › Sign-In and Security › App-Specific Passwords)
3. Derleme: `APPLE_SIGNING_IDENTITY="Developer ID Application: Ad (TAKIM)" pnpm tauri build` → sertleştirilmiş çalışma zamanıyla imzalı `.app` + `.dmg`.
   Tauri'nin kendi notarization'ı için ek olarak `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` ortam değişkenleri; ya da elle:
   `xcrun notarytool submit target/release/bundle/dmg/Dizin_*.dmg --keychain-profile dizin-notary --wait && xcrun stapler staple target/release/bundle/macos/Dizin.app`
4. Doğrulama: `codesign --verify --deep --strict -v Dizin.app`, `spctl -a -t exec -vv Dizin.app` (notarization sonrası "accepted").

Notlar: llama-server'ın `@executable_path/../Frameworks` rpath'i var (fetch betiği ekler); sertleştirilmiş çalışma zamanında `DYLD_LIBRARY_PATH` yok sayılsa da dylib'ler bulunur. libpdfium `Frameworks/` altında aynı takım imzasıyla dlopen edilir. Sertifika yokken ad-hoc imza (yerelde çalışır).

Deneme (3 Eyl 2026): Apple Development sertifikasıyla imzalı build → app + llama-server + dizin-ocr sertleştirilmiş çalışma zamanı, dylib'ler imzalı, `codesign --verify --deep --strict` geçti, izole duman testi 10 sn'de tamamlandı (rpath ile dylib'ler bulundu). `spctl` notarization'a kadar 'rejected' der.

Sonuç (3 Eyl 2026): Developer ID ile imzalı DMG `notarytool submit --wait` → Accepted (30 sn), `stapler staple` .app + .dmg, `spctl -a -t exec` accepted. Tekrarı: `APPLE_SIGNING_IDENTITY="Developer ID Application: Muharrem Can Kuloglu (N9VVX64ZZS)" pnpm tauri build && xcrun notarytool submit target/release/bundle/dmg/Dizin_*.dmg --keychain-profile dizin-notary --wait && xcrun stapler staple target/release/bundle/macos/Dizin.app && xcrun stapler staple target/release/bundle/dmg/Dizin_*.dmg`.

Tek komut: `scripts/release-macos.sh` (PATH'i kendi ayarlar; derleme → imza → notarization → mühür → doğrulama). Ortam: `APPLE_SIGNING_IDENTITY`, `NOTARY_PROFILE` ile değiştirilebilir.

### Otomatik güncelleme (Tauri updater)

- İstemci: `tauri-plugin-updater` + `tauri-plugin-process`; `plugins.updater.endpoints` = `https://github.com/Muharrem-Can/dizin-releases/releases/latest/download/latest.json`, `pubkey` = minisign açık anahtarı (`tauri.conf.json`). Açılıştan 20 sn sonra sessiz denetim → toast "Yeni sürüm hazır" → tek tık indir/kur/yeniden başlat; Ayarlar › Hakkında › "Güncellemeleri denetle".
- Anahtar çifti (bir kez, kullanıcı): `cd apps/desktop && pnpm tauri signer generate -w ~/.tauri/dizin.key` → `~/.tauri/dizin.key` (gizli, parolalı) ve `~/.tauri/dizin.key.pub` (tauri.conf.json'a girer). Gizli anahtar kaybolursa eski kurulumlar yeni sürümü kabul etmez; yedekle.
- Yayın deposu: ana depo özel olduğu için güncelleme dosyaları **herkese açık** `Muharrem-Can/dizin-releases` deposunun Releases bölümünde tutulur (tag `v<sürüm>`): `Dizin_<sürüm>_aarch64.dmg`, `.app.tar.gz`, `.app.tar.gz.sig`, `latest.json`. `scripts/release-macos.sh` bunları `target/release/bundle/updater/` altına hazırlar; yükleme elle (ya da `gh release create`).
- Sürüm numarası üç yerde aynı olmalı: `Cargo.toml` (workspace), `apps/desktop/package.json`, `apps/desktop/src-tauri/tauri.conf.json`.
- CI: `release.yml` `includeUpdaterJson: true`; `TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)` sırları eklenirse aynı dosyaları taslak sürüme koyar.

Not: `bundle.createUpdaterArtifacts: true` olduğundan `pnpm tauri build` updater anahtarı olmadan hata verir; `scripts/release-macos.sh` anahtarı `~/.tauri/dizin.key`'den okur ve parolayı sorar (ya da `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` ortam değişkeni).

## Telefondan bağlanma (0.4.0, Seçenek A)

Mac'te Ayarlar › Telefondan bağlan → servis (port 7474) + QR. Telefon QR'ı okutur (adres + gizli parça), eşleşme ekranında bilgisayarda beliren 6 haneli kodu girer, cihaz anahtarı alır (localStorage). Sunucu: `remote.rs` (axum): `/api/pair/start|complete`, `/api/cmd/<ad>` (aynı komut fonksiyonları, `DESKTOP_ONLY` 403), `/api/events` (SSE), `/api/file` (kök içi), `/api/upload` (`Dizin Telefondan/`). Geliştirmede arayüz Vite'tan vekâletle gelir (`tauri::is_dev()`); pakette gömülü `dist/`. Test: `DIZIN_DATA_DIR=<izole> DIZIN_REMOTE=1 DIZIN_REMOTE_TOKEN=devtoken scripts/dev.sh app` → `curl -H 'Authorization: Bearer devtoken' -X POST :7474/api/cmd/remote_status`. Şifreleme yok; dışarıdan erişim için Tailscale (Seçenek B).
