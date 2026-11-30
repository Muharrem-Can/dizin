# ADR 0002 — LLM runtime: llama-server sidecar (in-process `llama-cpp-2` yerine)

**Durum:** Kabul edildi (Faz 0 doğrulaması ile) · Eylül 2026

## Bağlam
İki model (EmbeddingGemma-300M, Qwen3.5-0.8B) üç platformda GPU hızlandırmalı çalışmalı. Seçenekler: (a) `llama-cpp-2` crate ile in-process, (b) llama.cpp'nin resmi `llama-server` binary'sini Tauri sidecar olarak paketlemek.

## Karar
**(b) Sidecar, router modunda.** `llama-server` `-m` verilmeden başlatılır; modeller `presets.ini` ile tanımlanır, her model kendi alt sürecinde çalışır, OpenAI-uyumlu API'de `model` alanıyla yönlendirilir. Yalnızca `127.0.0.1`, oturum başına rastgele API anahtarı, Web UI kapalı.

## Faz 0'da doğrulananlar (macOS arm64, M4 Pro, llama.cpp b10763)
- Router modu bayrakları güncel README'de mevcut: `--models-preset`, `--models-max`, `--models-autoload`. `--models-dir` **kullanılmıyor**: preset ile birlikte verilince aynı GGUF hem dosya adıyla hem preset adıyla listeleniyor; preset tek kaynak.
- `presets.ini` formatı: dosya başında `version = 1` zorunlu; `[*]` bölümü ortak ayarlar; model yolları mutlak. Anahtarlar CLI bayrağı adıyla aynı (`n-gpu-layers`, `ctx-size`...). Router'a verilen CLI argümanları preset'i ezer → `--embeddings` router'a **verilmez**, yalnızca embedding modelinin bölümünde `embeddings = true`.
- Embedding için `batch-size = ubatch-size = ctx-size`: pooled embedding'de tek dizinin token sayısı ubatch'i aşamaz.
- Qwen3.5 düşünme modu: preset `reasoning-budget = 0` + istekte `chat_template_kwargs: {"enable_thinking": false}`; `jinja = true` gerekli.
- JSON çıktı: `response_format: {type: "json_schema"}` grammar'a çevriliyor → LLM çıktısı her zaman şemaya uyan geçerli JSON. Kategori enum'u grammar ile kısıtlanıyor; Rust tarafında ayrıca deserialize + beyaz liste.
- `/health` router seviyesinde çalışır ve API anahtarı istemez; model yüklemez. Modeller ilk istekte yüklenir (`--models-autoload` varsayılan açık).
- **Sidecar ayak izi (macOS arm64):** `llama-server` 51 KB + 10 dylib = **24 MB** açık, 11 MB sıkıştırılmış. Binary `@rpath/libX.0.dylib` ister, `LC_RPATH = @loader_path`. Geliştirmede dylib'ler binary'nin yanında (`DYLD_LIBRARY_PATH` ile de garanti), pakette `Contents/Frameworks` (`bundle.macOS.frameworks`) + binary'ye `@executable_path/../Frameworks` rpath'i eklenip ad-hoc yeniden imzalanıyor (`scripts/fetch-llama-server.sh`).
- Resmi binary ad-hoc "linker-signed"; notarization için Developer ID ile yeniden imza şart (Faz 5). Hardened runtime + `com.apple.security.cs.allow-jit` gerekip gerekmediği Faz 5'te denenecek.
- GitHub `releases/latest` binary içermeyen bir etiket (`v0.3.0`) dönüyor; b-etiketleri "prerelease". Sürüm `models/manifest.json`'da sabit (`b10763`), script buradan okur.
- Windows Vulkan zip 35 MB, Ubuntu Vulkan 34 MB sıkıştırılmış → H5 "kurulum paketi ≤ 25 MB" hedefi macOS'ta tutuyor, Windows/Linux'ta tutmuyor. Seçenek: sidecar'ı da modeller gibi ilk açılışta indirmek.

## Sonuçlar
- ~20 ms HTTP gecikmesi ve ayrı süreç kabul edildi. Model çökmesi uygulamayı çökertmez; Model Manager router'ı yeniden başlatır.
- Router bir sürümde kırılırsa yedek: iki bağımsız sidecar (embedding + chat), `AiClient` arayüzü aynı kalır.
- v2 "Lite" profili için in-process `llama-cpp-2` yeniden değerlendirilebilir.

## Kalite kararı (0.8B vs 2B) — 2 Eylül 2026
**Lite profil = EmbeddingGemma-300M (256-dim) + Qwen3.5-2B-Instruct Q4_K_M.** Model indirme hedefi 0,87 GB → **1,6 GB** olarak revize edilir (spec §18/2). Qwen3.5-0.8B yalnızca "Ultra-lite" profilde (< 8 GB RAM veya çok yavaş CPU) kullanılır; orada küme adı LLM yerine şablonla üretilir.

Dayanak (`docs/faz0/README.md`): 200 dosyalık gerçek Downloads, 44 Türkçe sorgu, dört koşu.
- Arama iki modelde aynı (embedding ortak): hit@5 44/44, hit@1 42-43/44 → H2 sağlandı.
- Küme adı mantıklılığı: 0.8B 4-5/10 ("Kasacık Bilim", "Bilgi Günü"), 2B 8/10. Başlık kalitesi ve uydurma ("Kira Sözleşmesi") farkı belirgin.
- Etiket kategorisi ikisinde de ≈%60: darboğaz taksonomi (mevzuat/talimat, dilekçe, rehber sınıfları yok).
- Anonim bellek: 0.8B 353 MB, 2B 362 MB (ağırlıklar mmap). Asıl tüketici embedding ubatch'i: 2048 → 2 GB, 512 → 0,6 GB. Karar: ubatch 512, alıntı ≤ ~600 karakter, istek başına ≤ 8 belge.
- Gecikme (M4 Pro, Metal): etiket p50 0.8B 0,7 sn, 2B 1,2 sn — arka plan işi için kabul edilebilir. CPU (Windows) Faz 5'te ölçülecek.

Ek karar: **LLM ile sorgu ayrıştırma (§6.4c) v1'den çıkarıldı.** Her iki model `semantic` alanını bozuyor; ham sorgu ile vektör arama daha isabetli. Filtreler yalnızca kural tabanlı ayrıştırıcıdan gelir.
