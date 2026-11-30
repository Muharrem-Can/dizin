# ADR 0001 — Uygulama çatısı: Tauri v2 (Electron yerine)

**Durum:** Kabul edildi · Eylül 2026

## Bağlam
Dizin "küçük ve hafif, tek tıkla kur" konumlandırmasıyla çıkıyor. Kurulum paketi ≤ 25 MB, boşta RAM ≤ 300 MB hedefleniyor. Çekirdek iş yükü dosya sistemi I/O, hash, paralel metin çıkarma ve vektör hesabı.

## Karar
Tauri v2 (Rust çekirdek + sistem WebView) kullanılır. Arayüz React 19 + TypeScript.

## Gerekçe
- Electron 150 MB kurulum ve 300+ MB boşta RAM ile hedeflerle çelişir.
- Rust, dosya sistemi ağır işler için zaten doğru dil; IPC üzerinden JS'e taşımak gereksiz.
- Tauri v2 sidecar, fs, dialog ve shell eklentileri olgun; llama-server'ı sidecar olarak paketlemek doğrudan destekleniyor.

## Sonuçlar
- WebView farklılıkları (WebKitGTK / WebView2) için 3 OS smoke test gerekir.
- Rust derleme süresi Electron'a göre uzun; CI cache şart.
