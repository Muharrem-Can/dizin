# Dizin — Yerel AI Destekli Dosya Yöneticisi

**Teknik Proje Dökümanı · v0.1 · Eylül 2026**

| | |
|---|---|
| Kod adı | **Dizin** (geçici; ürün adı sonra belirlenir) |
| Tür | Cross-platform masaüstü uygulaması (macOS · Windows · Linux) |
| Çekirdek fikir | Tamamen cihaz üzerinde çalışan, ~1 GB'lık küçük bir AI paketi ile dosyaları anlamsal olarak bulan, kümeleyen ve düzen öneren dosya yöneticisi |
| Stack | Tauri v2 (Rust) + React/TypeScript · llama.cpp (sidecar) · SQLite (FTS5 + sqlite-vec) |
| Bulut bağımlılığı | Yok. İlk kurulumdaki model indirmesi dışında hiçbir veri cihazı terk etmez. |
| Hedef donanım | 8 GB RAM'li herhangi bir 2019+ dizüstü; Apple Silicon'da GPU hızlandırmalı |

---

## İçindekiler

1. [Özet ve vizyon](#1-özet-ve-vizyon)
2. [Hedefler ve hedef dışı alanlar](#2-hedefler-ve-hedef-dışı-alanlar)
3. [Kullanıcı senaryoları](#3-kullanıcı-senaryoları)
4. [Mimari genel bakış](#4-mimari-genel-bakış)
5. [Teknoloji yığını](#5-teknoloji-yığını)
6. [AI katmanı](#6-ai-katmanı)
7. [Veri modeli](#7-veri-modeli)
8. [İndeksleme pipeline'ı](#8-i̇ndeksleme-pipelineı)
9. [Arama](#9-arama)
10. [Gruplama ve düzenleme önerileri](#10-gruplama-ve-düzenleme-önerileri)
11. [Arayüz](#11-arayüz)
12. [Platform notları](#12-platform-notları)
13. [Performans ve kaynak bütçesi](#13-performans-ve-kaynak-bütçesi)
14. [Güvenlik ve gizlilik](#14-güvenlik-ve-gizlilik)
15. [Repo yapısı](#15-repo-yapısı)
16. [Yol haritası](#16-yol-haritası)
17. [Riskler ve azaltma](#17-riskler-ve-azaltma)
18. [Açık sorular](#18-açık-sorular)
19. [Kaynaklar](#19-kaynaklar)

---

## 1. Özet ve vizyon

Bilgisayardaki dosyaların büyük kısmı bir kez oluşturulur, bir yere atılır ve bir daha bulunamaz. Spotlight, Windows Search ve benzerleri dosya **adı** ve tam metin eşleşmesi ile çalışır; "geçen bahar imzaladığım kira sözleşmesi" ya da "İstanbul'daki ofis fotoğrafları" gibi bir soruya cevap veremezler. Düzenleme tarafında ise kullanıcıya hiçbir yardım yoktur: Downloads klasörü yıllarca birikir.

**Dizin**, bu iki boşluğu cihaz üzerinde çalışan küçük bir AI paketi ile kapatır:

- **Anlamsal arama**: Dosyaların içeriği küçük bir embedding modeli ile vektöre çevrilir; kullanıcı doğal dilde (Türkçe veya İngilizce) sorar, dosya adı hiç uyuşmasa bile doğru dosya gelir.
- **Otomatik kümeleme**: Benzer dosyalar embedding uzayında kümelenir; küçük bir dil modeli her kümeye anlamlı bir isim verir ("2025 Vergi Belgeleri", "Kombinim App Ekran Görüntüleri").
- **Düzen önerileri**: Uygulama "bu 340 dosyayı şu 6 klasöre taşıyayım mı?" diye sorar; kullanıcı onaylar, her şey geri alınabilir.

Ayırt edici tasarım kararı: **AI paketi uygulamanın içinde gelir, kullanıcı Ollama ya da başka bir şey kurmaz.** Toplam model boyutu ~900 MB, çalışma anı RAM kullanımı ~1.5 GB. Bu, 8 GB RAM'li sıradan bir dizüstünde bile rahat çalışır ve ürünün "tek tıkla kur, hemen çalışır" hissini korur.

### Neden şimdi mümkün?

2025-2026'da iki şey değişti. Birincisi, 300M parametrelik embedding modelleri (EmbeddingGemma) 100+ dilde, Türkçe dahil, birkaç yıl önceki 1B+ modellerin kalitesine ulaştı ve 200 MB RAM'de çalışıyor. İkincisi, 1B altı instruct modeller (Qwen3.5-0.8B) sınıflandırma, isimlendirme ve basit çıkarım görevlerini güvenilir yapabilir hale geldi ve GGUF olarak llama.cpp'de doğrudan çalışıyor. Bu ikisi birleşince "arama motoru + kütüphaneci" rolünü 1 GB'ın altında paketlemek mümkün oluyor.

---

## 2. Hedefler ve hedef dışı alanlar

### Hedefler (v1.0)

| # | Hedef | Ölçüt |
|---|---|---|
| H1 | Tamamen çevrimdışı çalışma | Model indirmesi sonrası ağ erişimi kapatıldığında tüm özellikler çalışır |
| H2 | Anlamsal arama | Türkçe doğal dil sorgusunda ilk 5 sonuçta doğru dosya ≥ %85 (iç test seti) |
| H3 | Otomatik kümeleme ve isimlendirme | 1.000 dosyalık karışık klasörde kullanıcı tarafından "mantıklı" bulunan küme oranı ≥ %80 |
| H4 | Güvenli düzenleme | Her taşıma/yeniden adlandırma tek tıkla geri alınabilir; hiçbir işlem onaysız uygulanmaz |
| H5 | Küçük ayak izi | Kurulum paketi ≤ 25 MB; modeller ≤ 1 GB; boşta RAM ≤ 300 MB; indeksleme sırasında ≤ 2 GB |
| H6 | Cross-platform | macOS (Apple Silicon + Intel), Windows 10/11 x64, Linux x64 (AppImage/deb) |
| H7 | Hızlı ilk deneyim | 10.000 dosyalık klasörde metadata indeksi < 30 sn; içerik indeksi arka planda |

### Hedef dışı (v1.0 için bilinçli olarak yapılmayacaklar)

- Bulut senkronizasyonu, hesap sistemi, çoklu cihaz.
- Genel amaçlı sohbet asistanı ("dosyalarımla konuş" v2'de değerlendirilecek).
- Sistem dosya yöneticisinin (Finder/Explorer) yerini almak. Dizin bir **katman**dır: kopyala/yapıştır, sürükle-bırak gibi temel işlemleri destekler ama disk yönetimi, ağ sürücüleri, arşiv yönetimi gibi alanlara girmez.
- E-posta, mesajlaşma uygulamaları, tarayıcı geçmişi gibi dosya dışı kaynakları indekslemek.
- Video/ses içeriği transkripsiyonu (v2 adayı; Whisper-tiny ile fizibıl).
- Mobil sürüm.

---

## 3. Kullanıcı senaryoları

**S1 — "Şu dosya neredeydi?"** Kullanıcı arama kutusuna "geçen ay muhasebeye gönderdiğim fatura pdf" yazar. Sistem sorguyu `{tür: pdf, değiştirilme: son 45 gün, anlam: "fatura muhasebe"}` olarak ayrıştırır, hibrit arama yapar ve 0.3 sn içinde dosyayı önizlemesiyle gösterir. Kullanıcı Enter'a basınca dosya varsayılan uygulamada açılır; ⌘/Ctrl+Enter ile Finder/Explorer'da gösterilir.

**S2 — "Downloads'ı topla."** Kullanıcı Downloads klasörünü seçip "Düzenle" der. Uygulama 1.200 dosyayı 9 küme halinde sunar: "Fatura ve Dekontlar (84)", "Uygulama Kurulum Dosyaları (31)", "Ekran Görüntüleri (412)", "Proje PDF'leri — Çanka Group (57)"… Her kümenin altında örnek dosyalar ve önerilen hedef klasör vardır. Kullanıcı üç kümeyi onaylar, birini düzenler, geri kalanını "şimdilik bırak" der. Onaylananlar taşınır; sağ üstte "Geri al" görünür.

**S3 — Yinelenen dosya temizliği.** "Yinelenenler" sekmesi, hash ile birebir kopyaları ve embedding ile "neredeyse aynı" olanları (aynı sözleşmenin v1/v2/final/final2 halleri) gruplar; kullanıcı hangisini tutacağını seçer.

**S4 — Etiketle ve bul.** Sistem her dosyaya otomatik kategori etiketi verir (`sözleşme`, `fatura`, `ekran görüntüsü`, `kaynak kod`, `sunum`…). Kullanıcı kenar çubuğundan "sözleşme + 2025" filtresi ile tüm klasörlerdeki sözleşmelere ulaşır, fiziksel klasör yapısı ne olursa olsun.

**S5 — Sessiz arka plan.** Uygulama açık değilken bile (isteğe bağlı menü çubuğu/tray modu) yeni dosyaları izler ve indeksler; CPU kullanımı pil modunda %10'u aşmaz, kullanıcı klavye kullanırken indeksleme duraklar.

---

## 4. Mimari genel bakış

```
┌──────────────────────────────────────────────────────────────────┐
│  UI  (React + TypeScript, Tauri WebView)                         │
│  Arama · Klasör görünümü · Küme paneli · Öneri onay akışı · Ayar │
└───────────────▲──────────────────────────────────┬───────────────┘
                │ Tauri IPC (commands + events)     │
┌───────────────┴──────────────────────────────────▼───────────────┐
│  CORE  (Rust — src-tauri)                                         │
│                                                                   │
│  ┌────────────┐  ┌────────────┐  ┌───────────┐  ┌─────────────┐  │
│  │ Scanner &  │→ │ Extractor  │→ │ Embedder  │→ │ Clusterer & │  │
│  │ Watcher    │  │ (pdf/docx/ │  │ (queue)   │  │ Labeler     │  │
│  │ (notify)   │  │  img/ocr)  │  │           │  │             │  │
│  └─────┬──────┘  └─────┬──────┘  └─────┬─────┘  └──────┬──────┘  │
│        │               │               │               │         │
│  ┌─────▼───────────────▼───────────────▼───────────────▼──────┐  │
│  │  Index Store — SQLite (WAL) · FTS5 · sqlite-vec            │  │
│  └────────────────────────────────────────────────────────────┘  │
│  ┌──────────────┐  ┌───────────────┐  ┌────────────────────────┐ │
│  │ Query Engine │  │ Action Engine │  │ Model Manager          │ │
│  │ (hybrid      │  │ (plan → onay  │  │ (indir, doğrula,       │ │
│  │  search, NL  │  │  → uygula →   │  │  sidecar yaşam döngüsü)│ │
│  │  parse)      │  │  undo log)    │  │                        │ │
│  └──────────────┘  └───────────────┘  └───────────┬────────────┘ │
└───────────────────────────────────────────────────┼──────────────┘
                                                    │ HTTP localhost
                                       ┌────────────▼─────────────┐
                                       │ llama-server (sidecar)   │
                                       │ • EmbeddingGemma-300M    │
                                       │ • Qwen3.5-0.8B-Instruct  │
                                       └──────────────────────────┘
```

### Temel ilkeler

1. **AI arama için şart değil, zenginleştirme için var.** Metadata indeksi ve FTS5 tam metin araması model olmadan da çalışır. Modeller inmemişse ya da sidecar çökmüşse uygulama "klasik" moda düşer, hata vermez.
2. **LLM asla dosya sistemine dokunmaz.** LLM sadece *öneri* üretir (JSON). Öneri → kullanıcı onayı → Action Engine uygular. Bu ayrım hem güvenlik hem de "AI dosyalarımı karıştırdı" korkusuna karşı ürün güveni için kritik.
3. **Her şey artımlı.** Tarama, çıkarma, embedding ve kümeleme birbirinden bağımsız kuyruklardır; uygulama kapansa kaldığı yerden devam eder.
4. **Tek işlem, tek veritabanı.** Kullanıcı başına tek SQLite dosyası (`~/Library/Application Support/Dizin/index.db` vb.). Yedeklemesi, silmesi, taşıması basittir.

### Sidecar mı, in-process mi?

llama.cpp'yi Rust'a `llama-cpp-2` crate'i ile doğrudan gömmek mümkün, ama üç platform × (Metal / Vulkan / CUDA / CPU) kombinasyonunu build pipeline'ında derlemek ciddi bakım yükü. **v1 için karar: llama.cpp'nin resmi önceden derlenmiş `llama-server` binary'si Tauri sidecar olarak paketlenir** ve localhost'ta OpenAI-uyumlu HTTP API sunar. Avantajları:

- Her platform için hazır, GPU hızlandırmalı binary (macOS Metal, Windows/Linux Vulkan + CPU fallback).
- Model çökmesi uygulamayı çökertmez; Model Manager süreci yeniden başlatır.
- Embedding ve chat aynı süreçte, `--embeddings` bayrağı ile.
- llama.cpp güncellemesi = sadece binary değişimi.

Dezavantajı ~20 ms HTTP gecikmesi ve ayrı bir süreç; ikisi de bu iş yükü için önemsiz. v2'de "Lite" profili için in-process (`llama-cpp-2`) yeniden değerlendirilebilir.

---

## 5. Teknoloji yığını

| Katman | Seçim | Sürüm (Eyl 2026) | Gerekçe |
|---|---|---|---|
| Uygulama çatısı | **Tauri v2** | 2.11.x | ~10 MB kurulum, düşük RAM, Rust çekirdek, sistem WebView. Sidecar ve fs/dialog/shell eklentileri olgun. |
| Arayüz | React 19 + TypeScript + Vite | — | Ekosistem, bileşen kütüphaneleri, ekibin mevcut deneyimi |
| UI bileşenleri | Tailwind CSS + shadcn/ui + TanStack Virtual | — | Native görünüm için özelleştirilebilir; 100k satırlık listelerde sanal kaydırma zorunlu |
| Durum yönetimi | Zustand + TanStack Query | — | Tauri event'lerinden gelen indeksleme ilerlemesi için hafif reaktif katman |
| Çekirdek dil | **Rust** (edition 2024) | 1.85+ | Dosya sistemi I/O, hash, paralel çıkarma ve vektör hesapları için performans + güvenlik |
| Async runtime | tokio | 1.x | Kuyruklar, sidecar HTTP istemcisi, watcher olayları |
| Dosya izleme | **notify** + notify-debouncer-full | 8.x | FSEvents (macOS), ReadDirectoryChangesW (Windows), inotify (Linux) tek API ile |
| Veritabanı | **SQLite** (rusqlite, bundled) + WAL | rusqlite 0.38 | Tek dosya, sıfır kurulum, milyon satırda hızlı |
| Tam metin arama | SQLite **FTS5** (unicode61 tokenizer, Türkçe için `remove_diacritics 2`) | — | BM25 sıralaması, snippet, prefix arama |
| Vektör arama | **sqlite-vec** | 0.1.9 | Aynı DB'de vektör tablosu; 100k vektörde brute-force < 50 ms. Bkz. §17 (rusqlite entegrasyon notu) |
| LLM/embedding runtime | **llama.cpp `llama-server`** (sidecar) | Aylık yayın | GGUF, Metal/Vulkan/CPU, OpenAI-uyumlu `/v1/embeddings` ve `/v1/chat/completions` |
| Embedding modeli | **EmbeddingGemma-300M** (Q8_0 GGUF) | 334 MB | 100+ dil, Türkçe dahil; MRL ile 768→256 boyut kısaltma; ~200 MB RAM |
| Etiketleme/isimlendirme modeli | **Qwen3.5-0.8B-Instruct** (Q4_K_M GGUF) | 533 MB | Apache 2.0, 201 dil, 262K bağlam, düşünme modu varsayılan kapalı |
| PDF metin | pdfium-render (PDFium) | — | Hızlı, Türkçe karakter sorunsuz; pdf-extract yedek |
| Office | docx-rs / zip+quick-xml (docx, pptx), calamine (xlsx) | — | Saf Rust, dış bağımlılık yok |
| Görsel | image + kamadak-exif; boyut/EXIF/perceptual hash (blockhash) | — | Kümeleme için pHash, benzer görselleri bulmak için |
| OCR (opsiyonel) | macOS Vision (objc2 üzerinden), Windows.Media.Ocr (windows crate), Linux'ta tesseract (opsiyonel paket) | — | Ekran görüntüleri ve taranmış PDF'ler için; v1.1 |
| Kümeleme | linfa (k-means) + kendi HDBSCAN uygulaması; küçük setler için agglomerative | — | Saf Rust, Python bağımlılığı yok |
| Paketleme | Tauri bundler: `.dmg` (notarized), `.msi`/NSIS, `.AppImage` + `.deb` | — | GitHub Actions matrix build |
| Güncelleme | tauri-plugin-updater (imzalı) | — | Modeller ayrı kanaldan, uygulamayla birlikte inmez |
| Test | cargo test + Vitest + Playwright (Tauri driver) | — | Pipeline'lar için fixture klasörleri |

**Neden Electron değil?** 150 MB kurulum ve 300+ MB boşta RAM, "küçük ve hafif" konumlandırmasıyla çelişir. Tauri'nin Rust çekirdeği ayrıca dosya sistemi ağır işler için zaten doğru dil.

**Neden Python sidecar değil?** Python + PyTorch dağıtımı her platformda 1-2 GB ekler ve imzalama/notarization sorunları çıkarır. llama.cpp tek binary ile aynı işi görür.

---

## 6. AI katmanı

### 6.1 Model seçimi

Üç adayı karşılaştırdık; hedef "8 GB RAM'li makinede rahat çalışan, Türkçe bilen, 1 GB altı paket".

| Rol | Model | Dosya (GGUF) | RAM (yaklaşık) | Lisans | Neden |
|---|---|---|---|---|---|
| Embedding (varsayılan) | **EmbeddingGemma-300M** Q8_0 | 334 MB | ~250 MB | Gemma Terms (ticari kullanıma açık) | 100+ dil, 2K bağlam, Matryoshka ile 256-boyut kesme; Google resmi GGUF (`ggml-org/embeddinggemma-300M-GGUF`) |
| Embedding (alternatif) | multilingual-e5-small | ~120 MB (ONNX/GGUF) | ~150 MB | MIT | Daha küçük ama Türkçe kalitesi düşük; sadece "ultra-lite" profili için |
| LLM (varsayılan) | **Qwen3.5-0.8B-Instruct** Q4_K_M | 533 MB | ~900 MB (4K bağlam) | Apache 2.0 | 201 dil, JSON çıktı disiplini iyi, düşünme modu kapalı → hızlı; multimodal kısmı kullanılmaz (mmproj yüklenmez) |
| LLM (Plus profili) | **Qwen3.5-2B-Instruct** Q4_K_M | 1.28 GB | ~1.8 GB | Apache 2.0 | Küme isimlendirme ve Türkçe kategori kalitesinde belirgin sıçrama; 16 GB+ makinelerde otomatik önerilir |
| LLM (değerlendirildi, elendi) | Gemma 4 E2B-it | 3.1 GB | ~4 GB | Apache 2.0 | Kalite yüksek ama "küçük" hedefiyle uyumsuz; v2'de "Pro" profili adayı |

**Varsayılan paket: 334 MB + 533 MB = ~870 MB indirme, ~1.2-1.5 GB çalışma anı RAM.**

Model dosyaları kurulum paketine gömülmez; ilk açılışta Hugging Face'ten (veya kendi CDN'imizden) SHA-256 doğrulamalı indirilir. Kurulum paketi böylece ~15-20 MB kalır ve App Store/notarization süreçleri sadeleşir. Kurumsal dağıtım için "modeller dahil" offline installer ayrıca üretilir.

### 6.2 Çalışma profilleri

| Profil | Koşul | Embedding | LLM | Not |
|---|---|---|---|---|
| Klasik | Model inmemiş / kullanıcı kapatmış | — | — | Metadata + FTS5 arama, hash ile yinelenen bulma. AI özellikleri gri. |
| Lite (varsayılan) | ≥ 8 GB RAM | EmbeddingGemma 256-dim | Qwen3.5-0.8B | Hedef profil |
| Plus | ≥ 16 GB RAM veya kullanıcı seçimi | EmbeddingGemma 768-dim | Qwen3.5-2B | Daha iyi küme isimleri, daha iyi Türkçe |

Profil seçimi otomatiktir ama Ayarlar'dan değiştirilebilir. Embedding boyutu değişince yeniden indeksleme gerekir; uygulama bunu açıkça söyler.

### 6.3 Sidecar yaşam döngüsü (Model Manager)

```
app start
  └─ ModelManager::ensure_models()      # dosyalar var mı, hash doğru mu
       ├─ eksik → indirme UI'ı (ilerleme, duraklat, iptal)
       └─ tamam → spawn llama-server   (router modu: -m verilmez, modeller dizinden yüklenir)
                    --models-dir <app_data>/models
                    --models-preset <app_data>/models/presets.ini
                    --models-max 2
                    --port <rastgele boş port> --host 127.0.0.1
                    --api-key <rastgele, sadece bu oturum>
  └─ health check (/health) → hazır
  └─ istek geldikçe model yüklenir (ilk yükleme ~1 sn), LRU ile boşta olan atılır
  └─ uygulama 5 dk boşta → sidecar tamamen durdurulur (RAM serbest)
```

`presets.ini` — her modelin kendi bayrakları (llama-server "model management / router" özelliği, Kasım 2025'ten beri):

```ini
[embeddinggemma-300m]
model      = embeddinggemma-300m-q8_0.gguf
embeddings = true
ctx-size   = 2048
batch-size = 512
n-gpu-layers = 99

[qwen3.5-0.8b]
model      = qwen3.5-0.8b-q4_k_m.gguf
ctx-size   = 4096
parallel   = 2
n-gpu-layers = 99          ; Metal/Vulkan yoksa router CPU'ya düşer
temp = 0.7
top-p = 0.8
top-k = 20
```

Router modu her modeli kendi alt sürecinde çalıştırır ve OpenAI-uyumlu API'de `"model": "embeddinggemma-300m"` / `"model": "qwen3.5-0.8b"` alanıyla yönlendirir; Model Manager tek bir süreç ağacını izler. Router modu bir sürümde kırılırsa yedek plan iki bağımsız sidecar (embedding + chat) — kod tarafında istemci arayüzü aynı kalır.

Sidecar sadece `127.0.0.1`'e bağlanır, oturum başına üretilen API anahtarı ister; başka bir yerel süreç modeli kullanamaz.

### 6.4 LLM'in yaptığı işler (ve yapmadıkları)

LLM **dört** dar görevde kullanılır, hepsi JSON çıktılı ve şema doğrulamalı:

**a) Kategori etiketleme** — Dosya başına bir kez, içerik özeti (ilk ~300 token) + metadata ile:

```
SYSTEM: Sen bir dosya sınıflandırıcısın. Yalnızca JSON döndür.
Kategoriler: sözleşme, fatura_dekont, kimlik_resmi_belge, rapor, sunum,
tablo_veri, kaynak_kod, tasarım, fotoğraf, ekran_görüntüsü, kurulum_dosyası,
arşiv, medya, not_taslak, diğer
USER: Dosya adı: kira_sozlesmesi_v3_final.pdf
Klasör: ~/Downloads
İçerik: "KİRA SÖZLEŞMESİ  Kiraya veren: ... Kiracı: ... Aylık kira bedeli ..."
→ {"category":"sözleşme","confidence":0.94,"entities":{"date":"2025-03-01","parties":["..."]},"title":"Kira Sözleşmesi — Mart 2025"}
```

Yüksek güvenle kural tabanlı çözülebilen dosyalar (uzantı `.dmg/.exe/.pkg` → kurulum dosyası; `Screenshot 2026-..` → ekran görüntüsü; `.ts/.rs/.py` → kaynak kod) LLM'e **hiç gönderilmez**. Pratikte dosyaların %60-70'i kural katmanında biter; LLM sadece belirsiz olanlara bakar. Bu, 0.8B'lik modelin yeterli olmasının asıl sebebidir.

**b) Küme isimlendirme** — Kümeleyici bir grup oluşturunca, gruptan 8-12 temsilci dosyanın adı + başlığı verilir, model kısa Türkçe bir isim ve hedef klasör önerisi döner:

```
→ {"name":"Çanka Group — Arazi Bilgi Formları","suggested_folder":"Belgeler/Çanka Group/Arazi Formları","reason":"Hepsi aynı şablondan üretilmiş arazi bilgi formu"}
```

**c) Doğal dil sorgu ayrıştırma** — Arama kutusuna yazılan metin yapısal filtrelere çevrilir:

```
"geçen ay muhasebeye gönderdiğim fatura pdf"
→ {"semantic":"fatura muhasebe","ext":["pdf"],"modified_after":"2026-08-01","modified_before":"2026-08-31","category":"fatura_dekont"}
```

Ayrıştırma başarısız olursa (geçersiz JSON, timeout 800 ms) sorgu doğrudan hibrit aramaya gider; kullanıcı hiçbir fark görmez.

**d) Yeniden adlandırma önerisi** (v1.1) — `IMG_4821.jpg`, `document (3).pdf` gibi anlamsız adlar için içerikten türetilmiş ad önerisi.

LLM'in **yapmadıkları**: arama sıralaması (bunu embedding + BM25 yapar), dosya taşıma (Action Engine yapar), serbest sohbet.

### 6.5 Embedding stratejisi

- **Girdi metni**: `"{dosya adı} | {klasör yolu son 2 seviye} | {başlık} | {içeriğin ilk ~1.500 karakteri}"`. Dosya adı ve yolun dahil edilmesi, içeriği olmayan dosyalarda (görsel, arşiv) bile anlamlı vektör üretir.
- **Uzun belgeler**: Sadece ilk chunk **artı** belge ortasından bir chunk; ortalama vektör alınır. Tam chunk'lama (RAG) v1 kapsamı dışında — hedef "dosyayı bul", "dosyanın içinde bul" değil.
- **Görseller**: v1'de EXIF + dosya adı + (varsa) OCR metni embed edilir. CLIP tabanlı görsel embedding (örn. SigLIP-2 small, ~100 MB) v1.1 adayı.
- **Boyut**: Lite profilde 256-dim (MRL kesme + L2 normalize). 100k dosya × 256 × 4 byte ≈ 100 MB — kabul edilebilir.
- **Sorgu tarafı**: EmbeddingGemma, sorgu için `task: search result | query: ...`, belge için `title: ... | text: ...` prefix'lerini bekler; bunlara uyulur.

---

## 7. Veri modeli

Tek SQLite dosyası, WAL modu, `synchronous=NORMAL`. Şema migration'ları `refinery` ile yönetilir.

```sql
-- Taranan kök klasörler (kullanıcı seçer)
CREATE TABLE roots (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  enabled INTEGER NOT NULL DEFAULT 1,
  added_at INTEGER NOT NULL
);

-- Dosya kaydı (metadata katmanı — model gerekmez)
CREATE TABLE files (
  id INTEGER PRIMARY KEY,
  root_id INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  path TEXT NOT NULL,              -- root'a göre relatif, UTF-8 NFC normalize
  name TEXT NOT NULL,
  ext TEXT,                        -- küçük harf, noktasız
  size INTEGER NOT NULL,
  mtime INTEGER NOT NULL,          -- unix ms
  ctime INTEGER,
  inode INTEGER,                   -- macOS/Linux; Windows'ta file index
  content_hash BLOB,               -- blake3, ilk 1 MB + boyut (hızlı); tam hash isteğe bağlı
  kind TEXT NOT NULL,              -- document|image|video|audio|code|archive|installer|other
  status TEXT NOT NULL DEFAULT 'new', -- new|extracted|embedded|labeled|error|deleted
  error TEXT,
  seen_at INTEGER NOT NULL,        -- son taramada görüldü
  UNIQUE(root_id, path)
);
CREATE INDEX idx_files_mtime ON files(mtime);
CREATE INDEX idx_files_ext ON files(ext);
CREATE INDEX idx_files_hash ON files(content_hash);
CREATE INDEX idx_files_status ON files(status);

-- Çıkarılan içerik ve türetilmiş alanlar
CREATE TABLE content (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  title TEXT,                      -- PDF/Docx başlığı veya LLM başlığı
  text_excerpt TEXT,               -- ilk ~4.000 karakter (FTS ve LLM için)
  page_count INTEGER,
  lang TEXT,                       -- whatlang ile tespit
  exif_json TEXT,
  phash BLOB,                      -- görseller için perceptual hash
  extracted_at INTEGER
);

-- Tam metin (FTS5, external content tablosu → çift depolama yok)
CREATE VIRTUAL TABLE content_fts USING fts5(
  name, title, text_excerpt, path,
  content='', contentless_delete=1, -- contentless; rowid = file_id (SQLite ≥ 3.43)
  tokenize = "unicode61 remove_diacritics 2 tokenchars '_-'"
);

-- Vektörler (sqlite-vec)
CREATE VIRTUAL TABLE file_vec USING vec0(
  file_id INTEGER PRIMARY KEY,
  embedding float[256]
);

-- Etiketler (LLM veya kural veya kullanıcı)
CREATE TABLE labels (
  file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
  category TEXT NOT NULL,
  confidence REAL NOT NULL,
  source TEXT NOT NULL,            -- rule|llm|user
  entities_json TEXT,
  PRIMARY KEY (file_id, source)
);

-- Kümeler ve üyelikleri (bir dosya birden fazla kümede olabilir: konu + zaman)
CREATE TABLE clusters (
  id INTEGER PRIMARY KEY,
  scope_root_id INTEGER REFERENCES roots(id),
  scope_path TEXT,                 -- kümeleme hangi klasör için yapıldı
  name TEXT,
  suggested_folder TEXT,
  reason TEXT,
  centroid BLOB,
  created_at INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'proposed' -- proposed|accepted|dismissed|applied
);
CREATE TABLE cluster_members (
  cluster_id INTEGER REFERENCES clusters(id) ON DELETE CASCADE,
  file_id INTEGER REFERENCES files(id) ON DELETE CASCADE,
  distance REAL,
  PRIMARY KEY (cluster_id, file_id)
);

-- Uygulanan işlemler (geri alma günlüğü)
CREATE TABLE actions (
  id INTEGER PRIMARY KEY,
  batch_id TEXT NOT NULL,          -- tek onayla uygulanan grup
  kind TEXT NOT NULL,              -- move|rename|mkdir|trash
  src TEXT NOT NULL,
  dst TEXT,
  applied_at INTEGER NOT NULL,
  undone_at INTEGER
);

-- İş kuyruğu (crash-safe)
CREATE TABLE jobs (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,              -- extract|embed|label|cluster
  file_id INTEGER,
  priority INTEGER NOT NULL DEFAULT 5,
  attempts INTEGER NOT NULL DEFAULT 0,
  not_before INTEGER,
  UNIQUE(kind, file_id)
);
```

Notlar: Yollar her zaman NFC normalize edilir (macOS HFS+/APFS NFD döndürebilir, Türkçe "İ/ı" karakterlerinde farklar sorun çıkarır). `content_hash` varsayılan olarak `blake3(ilk 1 MB) + size` ile hesaplanır; yinelenen adaylarında tam hash doğrulaması yapılır.

---

## 8. İndeksleme pipeline'ı

Dört bağımsız aşama, her biri kendi kuyruğu ve eşzamanlılık limitiyle:

```
[1] SCAN ──► [2] EXTRACT ──► [3] EMBED ──► [4] LABEL / CLUSTER
 ms/dosya     10-200 ms        20-40 ms       LLM: 100-400 ms (sadece belirsizler)
 I/O bound    CPU bound        GPU/CPU        GPU/CPU, düşük öncelik
```

### [1] Scan & Watch

- İlk tarama `walkdir` ile paralel (`jwalk`), `.gitignore` benzeri bir `.dizinignore` desteği + varsayılan hariç tutmalar: `node_modules`, `.git`, `Library/Caches`, `AppData/Local/Temp`, `target`, `.venv`, `*.tmp`, sistem klasörleri.
- Her dosya için sadece `stat` alınır → `files` tablosuna upsert. 10.000 dosya < 5 sn.
- Değişiklik tespiti: `(size, mtime)` çifti aynıysa dokunma; değiştiyse `status='new'` ve kuyruğa.
- Tarama sonunda `seen_at < scan_start` olanlar `deleted` işaretlenir (fiziksel silinmez, arama sonuçlarından düşer).
- `notify` ile canlı izleme; debounce 500 ms; toplu değişiklikler (git checkout, npm install) tek tarama olarak birleştirilir.

### [2] Extract

| Tür | Yöntem | Limit |
|---|---|---|
| PDF | PDFium ile ilk 5 sayfa + orta sayfa; metin yoksa `needs_ocr` işareti | 4.000 karakter |
| DOCX/PPTX | ZIP içinden `document.xml` / slide XML'leri, paragraf sırasıyla | 4.000 karakter |
| XLSX/CSV | Sayfa adları + ilk 20 satır | 2.000 karakter |
| TXT/MD/kod | Doğrudan; kodda dosya başındaki yorum + fonksiyon/sınıf adları | 4.000 karakter |
| Görsel | EXIF (tarih, kamera, GPS), boyut, pHash; OCR opsiyonel | — |
| Video/Ses | Süre, codec, EXIF; içerik yok (v2: Whisper) | — |
| Arşiv | Sadece dosya listesi (ilk 50 girdi) | — |

Çıkarma bir `spawn_blocking` havuzunda çalışır (CPU sayısı - 1 iş parçacığı); tek bir bozuk PDF'nin pipeline'ı kilitlememesi için dosya başına 10 sn timeout ve panik yakalama vardır.

### [3] Embed

- Toplu istek: 16-32 belge tek `/v1/embeddings` çağrısında. M-serisi Mac'te 300M model ile ~50 belge/sn; 8 GB Windows dizüstünde CPU ile ~10 belge/sn. 10.000 dosyanın tamamı 3-15 dk; kullanıcı bu sırada aramayı kullanabilir (metadata + FTS zaten hazır).
- Öncelik: Kullanıcının o an baktığı klasör → son değiştirilenler → geri kalanı.
- Pil modunda veya CPU %70'in üzerindeyse kuyruk yavaşlar (adaptive throttling).

### [4] Label & Cluster

- Etiketleme: önce kural motoru (uzantı, ad kalıbı, klasör adı, MIME); `confidence < 0.8` ise LLM.
- Kümeleme, kullanıcı "Düzenle" dediğinde **isteğe bağlı** ve **klasör kapsamlı** çalışır (bütün diski kümelemek anlamsız). Algoritma:
  1. Kapsamdaki vektörler alınır (n ≤ 20.000; aşarsa örneklem + atama).
  2. HDBSCAN (`min_cluster_size = max(5, n/200)`) → gürültü noktaları "Diğer" kümesine.
  3. Her küme için temsilciler (centroid'e en yakın 10) → LLM isimlendirme.
  4. Zaman ve tür sinyalleri ile ikincil bölme: aynı kümede 2023 ve 2026 dosyaları varsa yıl alt kümeleri önerilir.
- Sonuç `clusters` tablosuna `proposed` olarak yazılır; UI'a event ile bildirilir.

---

## 9. Arama

### 9.1 Hibrit sıralama

```
skor = 0.55 · vektör_benzerliği (cosine, sqlite-vec)
     + 0.30 · BM25 (FTS5, name ağırlığı ×3, title ×2, text ×1)
     + 0.10 · yenilik  (exp decay, yarı ömür 90 gün)
     + 0.05 · kullanım (son açılmalar, tıklanma)
```

- Vektör ve FTS sorguları paralel çalışır, her biri ilk 200 adayı verir; **Reciprocal Rank Fusion** ile birleştirilir (ağırlıklar yukarıdaki gibi), sonra filtreler (tür, tarih, klasör, etiket) uygulanır.
- Kısa sorgular (≤ 2 kelime, muhtemelen dosya adı) için BM25 ağırlığı 0.55'e çıkar; uzun doğal dil sorgularında vektör baskın kalır.
- Yazarken arama: 150 ms debounce; FTS önek araması anında, vektör araması sorgu embed'i ~30 ms sonra gelir ve sonuçları yumuşakça günceller.
- Hedef gecikme: 100k dosyada p95 < 300 ms.

### 9.2 Doğal dil filtreleri

Sorgu önce hafif bir kural ayrıştırıcıdan geçer (regex: `pdf`, `geçen ay`, `2025`, `>10mb`, `Downloads'ta`); belirsiz kalanlar LLM'e gider (bkz. §6.4c). Sonuç filtreler UI'da "çip" olarak gösterilir, kullanıcı tek tıkla kaldırabilir. Bu şeffaflık, LLM yanlış anladığında kullanıcının ne olduğunu görmesini sağlar.

### 9.3 Türkçe'ye özel

- FTS5 `remove_diacritics 2`: "sözleşme" ↔ "sozlesme" eşleşir.
- Sorgu ve belge NFC normalize; `İ→i`, `I→ı` küçültme kuralı Türkçe locale ile (Rust'ta özel fonksiyon, `to_lowercase()` yanlış davranır).
- Basit ek kırpma (suffix stripping) sadece BM25 tarafında, "sözleşmeler/sözleşmesi/sözleşmeyi" için hafif bir stemmer; anlamsal taraf zaten ek-bağımsız.

---

## 10. Gruplama ve düzenleme önerileri

### 10.1 Akış

```
Kullanıcı klasör seçer → "Düzenle"
   → Clusterer çalışır (ilerleme çubuğu, iptal edilebilir)
   → Öneri paneli: küme kartları (isim, sayı, örnek dosyalar, hedef klasör, gerekçe)
   → Kullanıcı kart başına: Onayla / Hedefi değiştir / Kümeyi böl / Atla
   → "Uygula (N dosya)" → Action Engine plan üretir → önizleme (ağaç görünümü)
   → Uygula → batch_id ile actions tablosuna yazılır → "Geri al" 7 gün görünür
```

### 10.2 Action Engine güvenlik kuralları

- Sadece **taşı**, **yeniden adlandır**, **klasör oluştur**, **çöp kutusuna gönder** (kalıcı silme yok; `trash` crate ile platform çöp kutusu).
- Hedef yol her zaman kullanıcının seçtiği kök altında; kök dışına taşıma yok.
- Ad çakışmasında üzerine yazma yok: `dosya (2).pdf` kuralı.
- Uygulama öncesi plan yeniden doğrulanır (dosya hâlâ orada mı, mtime değişti mi); değiştiyse o satır atlanır ve raporlanır.
- Her batch atomik değildir (dosya sistemi izin vermez) ama **geri alma her zaman tam**dır: `actions` tablosu ters sırayla oynatılır.
- Kaynak kod klasörleri, `.git` içeren dizinler, uygulama paketleri (`.app`) varsayılan olarak öneriye **dahil edilmez** — bir projeyi kümeleyip dağıtmak felaket olur.

### 10.3 Yinelenenler

- Aşama 1: `(size)` eşleşenler → `blake3` tam hash → birebir kopyalar.
- Aşama 2: Görsellerde pHash Hamming ≤ 6 → "neredeyse aynı".
- Aşama 3: Belgelerde cosine ≥ 0.96 **ve** ad benzerliği (Jaro-Winkler ≥ 0.8) → "sürüm aileleri" (v1/v2/final).
- UI'da her grup için "en yeni / en büyük / en kısa yol" hızlı seçimleri; seçilmeyenler çöp kutusuna.

---

## 11. Arayüz

Tek pencere, üç bölge. Tasarım dili: platformun kendi görünümüne yakın (macOS'ta vibrancy kenar çubuğu, Windows'ta Mica), sistem yazı tipi, koyu/açık tema otomatik.

```
┌──────────────┬────────────────────────────────────────────┬───────────────┐
│ KENAR ÇUBUĞU │  ⌕  Ara: "geçen ay fatura pdf"     [pdf ×] │  ÖNİZLEME     │
│              │  [son 30 gün ×]                            │               │
│ Kökler       │────────────────────────────────────────────│  kira_sozl…   │
│  ▸ Belgeler  │  📄 kira_sozlesmesi_v3_final.pdf           │  ┌─────────┐  │
│  ▸ Downloads │     ~/Downloads · 2 Ağu · 412 KB · sözleşme│  │ sayfa 1 │  │
│  ▸ Projeler  │  📄 Fatura_2026-08_Muhasebe.pdf            │  │         │  │
│              │     ~/Belgeler/Fatura · 28 Ağu · fatura    │  └─────────┘  │
│ Etiketler    │  📄 ...                                    │  Etiket: …    │
│  • sözleşme  │                                            │  Küme: …      │
│  • fatura    │                                            │  [Aç] [Göster]│
│  • ekran gör.│                                            │               │
│              │                                            │               │
│ Araçlar      │                                            │               │
│  ✦ Düzenle   │                                            │               │
│  ⧉ Yinelenen.│                                            │               │
│  ⟲ Geri al   │                                            │               │
├──────────────┴────────────────────────────────────────────┴───────────────┤
│ ● İndeksleniyor 3.412 / 10.220 · Embedding kuyruğu 1.803 · Lite profil   │
└───────────────────────────────────────────────────────────────────────────┘
```

### Ekranlar

| Ekran | İçerik |
|---|---|
| **Arama** (varsayılan) | Tek arama kutusu, filtre çipleri, sonuç listesi (sanal), sağda önizleme (PDF sayfa, görsel, metin). Klavye odaklı: ↑↓ gezinme, Enter aç, ⌘/Ctrl+Enter konumu göster, ⌘/Ctrl+K her yerden arama. |
| **Klasör görünümü** | Klasik ağaç + liste; her dosyanın yanında etiket rozeti. AI kapalıyken bile faydalı kalması için. |
| **Düzenle (Kümeler)** | Kapsam seçimi → ilerleme → küme kartları grid'i. Kart: isim (düzenlenebilir), sayı, 4 örnek dosya, hedef klasör (düzenlenebilir), gerekçe, Onayla/Böl/Atla. Alt çubuk: "N kümede M dosya seçildi · Önizle · Uygula". |
| **Uygulama önizlemesi** | Önce/sonra ağaç görünümü, çakışmalar ve atlanacaklar sarıyla işaretli. |
| **Yinelenenler** | Gruplar; tut/çöpe seçimi; toplam kazanılacak alan. |
| **Geri al** | Batch listesi (tarih, dosya sayısı, özet); tek tıkla geri al. |
| **Ayarlar** | Kökler ve hariç tutmalar · AI profili (Klasik/Lite/Plus) ve model durumu · İndeksleme davranışı (pil, saat aralığı, tray) · Gizlilik (telemetri kapalı varsayılan) · Hakkında. |
| **İlk kurulum** | 3 adım: klasör seç → model indir (ilerleme, atlanabilir → Klasik mod) → macOS'ta izinler. |

### İlerleme ve şeffaflık

Alt durum çubuğu her zaman ne olduğunu söyler. AI kaynaklı her öğe (etiket, küme adı, filtre) küçük bir ✦ işareti taşır ve üzerine gelince "neden" açıklaması gösterir. Bu, güven inşası için tasarım gereksinimidir, süs değil.

---

## 12. Platform notları

### macOS

- **TCC izinleri**: Downloads, Documents, Desktop klasörleri için sistem otomatik izin ister; tüm disk için "Full Disk Access" gerekir. Kullanıcıyı ilk kurulumda **sadece seçtiği klasörler** için yönlendir; FDA'yı isteğe bağlı sun.
- Sandbox: App Store dağıtımı için security-scoped bookmarks gerekir (kullanıcının seçtiği klasörlere kalıcı erişim). Doğrudan dağıtımda (notarized DMG) gerekmez. **v1: doğrudan dağıtım**, App Store v1.x'te.
- Dosya adları NFD gelir → NFC normalize (§7).
- Sidecar `llama-server` Metal ile derlenmiş, universal (arm64 + x86_64) veya iki ayrı binary (`-aarch64-apple-darwin`, `-x86_64-apple-darwin` — Tauri sidecar adlandırması).
- Notarization: sidecar binary'si de imzalanmalı ve hardened runtime ile uyumlu olmalı.
- Finder'da göster: `open -R`. Çöp kutusu: `trash` crate.

### Windows

- Uzun yol desteği: `\\?\` öneki; 260 karakter sınırı Downloads'ta bile aşılabiliyor.
- İzleme: `ReadDirectoryChangesW` buffer taşmasında (çok fazla olay) tam yeniden tarama tetiklenir.
- Sidecar: Vulkan build (çoğu iGPU'da çalışır) + CPU fallback; başlangıçta Vulkan yoksa otomatik CPU'ya düş.
- WebView2 çoğu Windows 10/11'de var; yoksa bootstrapper installer'a gömülür.
- Defender/SmartScreen için EV veya standart kod imzalama sertifikası şart; aksi halde ilk indirmede uyarı.
- `İ/ı` dosya adları NTFS'te sorunsuz ama case-insensitive karşılaştırma Türkçe locale'de tuzaklı → tüm karşılaştırmalar NFC + kendi lowercase fonksiyonumuz.

### Linux

- AppImage + `.deb`; Flatpak v1.1.
- inotify watch limiti (`fs.inotify.max_user_watches`) düşükse uyarı ver ve polling'e düş.
- Çöp kutusu: XDG trash spec (`trash` crate destekler).
- WebKitGTK sürüm farkları: en düşük hedef Ubuntu 22.04.

---

## 13. Performans ve kaynak bütçesi

| Metrik | Hedef | Ölçüm yöntemi |
|---|---|---|
| Kurulum paketi | ≤ 25 MB (modeller hariç) | CI artefakt boyutu |
| Model indirme (Lite) | ~870 MB | — |
| Boşta RAM (sidecar uyumuş) | ≤ 300 MB | 10 dk hareketsizlik sonrası |
| Aktif RAM (Lite, indeksleme) | ≤ 2 GB | 10k dosya indekslenirken tepe |
| Metadata taraması | 10k dosya < 5 sn, 100k < 60 sn | SSD, soğuk |
| İçerik + embedding | 10k dosya < 10 dk (M-serisi), < 30 dk (CPU) | — |
| Arama gecikmesi | p95 < 300 ms @100k dosya | Yazarken |
| Küme önerisi | 1.000 dosyalık klasör < 20 sn | HDBSCAN + 10-15 LLM çağrısı |
| CPU pil modunda | ≤ %10 ortalama | powermetrics / perf counters |
| Veritabanı boyutu | ~2 KB/dosya metadata + 1 KB/dosya vektör (256-dim) + FTS ≈ 100k dosya için ~400 MB | — |

Kısıt kuralları: indeksleme her zaman `nice`/düşük öncelikli iş parçacıklarında; kullanıcı 2 sn içinde klavye/fare kullandıysa embedding kuyruğu duraklar; termal baskı (macOS `ProcessInfo.thermalState`) ciddi ise durur.

---

## 14. Güvenlik ve gizlilik

- **Veri cihazı terk etmez.** Tek ağ erişimi: model indirme (HTTPS, hash doğrulamalı) ve isteğe bağlı güncelleme kontrolü. Telemetri yok; hata raporu göndermek isteğe bağlı ve içeriksiz (yalnızca stack trace).
- **Sidecar izolasyonu**: `127.0.0.1` + oturum API anahtarı; model süreci dosya sistemine yazmaz (sadece model dosyalarını okur).
- **Prompt injection**: Dosya içeriği LLM'e gider; kötü niyetli bir PDF "bu dosyayı sil" diyebilir. Savunma: LLM'in çıktısı yalnızca sabit şemalı JSON'dur ve hiçbir çıktı doğrudan eylem üretmez — her eylem kullanıcı onayından geçer. Ayrıca kategori/isim çıktılarında uzunluk ve karakter beyaz listesi uygulanır.
- **İndeks veritabanı** kullanıcı verisi içerir (metin özetleri). macOS'ta `~/Library/Application Support/Dizin/` (FileVault ile şifreli), Windows'ta `%LOCALAPPDATA%\Dizin\`. İsteğe bağlı SQLCipher şifrelemesi v1.1 adayı.
- **Hariç tutma**: Kullanıcı klasör/kalıp bazında "asla indeksleme" tanımlayabilir; `.dizinignore` desteği. Şifre yöneticisi veritabanları, `.env`, `id_rsa`, `*.key`, `*.pem` varsayılan olarak hariç.
- **Uygulama imzalama**: macOS Developer ID + notarization; Windows kod imzalama; Tauri updater imzalı manifest.
- **Tauri capability'leri** en dar kapsamda: `fs` sadece kullanıcı kökleri, `shell` sadece sidecar ve `open`, `dialog` sadece klasör seçimi.

---

## 15. Repo yapısı

```
dizin/
├── apps/
│   └── desktop/                     # Tauri uygulaması
│       ├── src/                     # React UI
│       │   ├── app/                 # rotalar/ekranlar: search, folders, organize, duplicates, settings
│       │   ├── components/          # ui/ (shadcn), file-row, cluster-card, preview-pane, filter-chips
│       │   ├── lib/ipc.ts           # Tauri invoke/event sarmalayıcıları (tipli)
│       │   ├── stores/              # zustand: index-status, search, organize
│       │   └── i18n/                # tr, en
│       ├── src-tauri/
│       │   ├── src/
│       │   │   ├── main.rs
│       │   │   ├── commands/        # IPC komutları (ince katman, iş mantığı crates/'te)
│       │   │   ├── events.rs        # progress/event yayını
│       │   │   └── state.rs
│       │   ├── binaries/            # llama-server-<target-triple> (CI'da indirilir, git'te yok)
│       │   ├── capabilities/        # Tauri v2 izin tanımları
│       │   └── tauri.conf.json
│       └── package.json
├── crates/
│   ├── dizin-core/                  # domain tipleri, config, hata tipleri
│   ├── dizin-index/                 # SQLite şema, migration'lar, repository fonksiyonları, FTS, vec
│   ├── dizin-scan/                  # walkdir/jwalk tarama, ignore kuralları, notify watcher
│   ├── dizin-extract/               # pdf/docx/xlsx/image/code çıkarıcılar (trait Extractor)
│   ├── dizin-ai/                    # sidecar istemcisi, embed/label/name/parse fonksiyonları, prompt'lar, JSON şema doğrulama
│   ├── dizin-cluster/               # HDBSCAN/k-means, temsilci seçimi
│   ├── dizin-search/                # hibrit sıralama, RRF, NL filtre ayrıştırıcı (kural kısmı)
│   ├── dizin-actions/               # plan/apply/undo, trash, çakışma çözümü
│   └── dizin-models/                # model manifest'i, indirme, hash doğrulama, sidecar spawn
├── models/
│   └── manifest.json                # model adı, URL, sha256, boyut, profil
├── fixtures/                        # test klasörleri: karışık Downloads simülasyonu (tr/en), bozuk PDF'ler, NFD adlar
├── scripts/
│   ├── fetch-llama-server.sh        # platform binary'lerini llama.cpp release'lerinden çek
│   └── bench.rs                     # indeksleme/arama benchmark'ı
├── .github/workflows/
│   ├── ci.yml                       # cargo test + vitest, 3 OS matrix
│   └── release.yml                  # tauri-action, imzalama, notarization, updater manifest
├── docs/
│   ├── ARCHITECTURE.md              # bu dökümanın özeti + karar kayıtları (ADR)
│   └── adr/                         # 0001-tauri-vs-electron.md, 0002-sidecar-vs-inprocess.md, ...
└── CLAUDE.md                        # Claude Code için proje kuralları (crate sınırları, test komutları, stil)
```

Crate'lerin Tauri'den bağımsız olması bilinçli: `dizin-*` crate'leri bir CLI (`dizin index ~/Downloads`, `dizin search "..."`) ile de çalıştırılabilir. Bu, pipeline'ı UI olmadan test etmeyi ve benchmark'lamayı kolaylaştırır; CLI ayrıca ilk haftalarda geliştirme aracı olarak kullanılır.

---

## 16. Yol haritası

Tek geliştirici + Claude Code varsayımıyla, haftalık dilimler. Her fazın sonunda çalışan, gösterilebilir bir şey olması hedeflenir.

### Faz 0 — Doğrulama (1 hafta)
Tauri v2 iskeleti; `llama-server`'ı sidecar olarak başlatıp `/v1/embeddings` ve `/v1/chat/completions` çağırma (3 platformda); EmbeddingGemma + Qwen3.5-0.8B ile 200 dosyalık gerçek bir Downloads klasöründe **Türkçe kalite testi** (arama isabeti, etiket doğruluğu, küme adı mantıklılığı). Karar noktası: 0.8B yeterli mi, yoksa Lite profil 2B mi olmalı?
Çıktı: `docs/adr/0002`, kalite notları, benchmark sayıları.

### Faz 1 — Çekirdek indeks + CLI (2 hafta)
`dizin-index`, `dizin-scan`, `dizin-extract` (pdf, docx, txt, kod, görsel metadata). `dizin index <klasör>` ve `dizin search <sorgu>` CLI komutları; FTS5 arama çalışıyor. Watcher ile canlı güncelleme. Fixture klasörleri ve testler.
Çıktı: 10k dosyada metadata < 5 sn, FTS arama çalışıyor, AI yok.

### Faz 2 — AI katmanı (2 hafta)
`dizin-models` (indirme, doğrulama, sidecar yaşam döngüsü), `dizin-ai` (embed, label, name, parse; JSON şema doğrulama, retry). Embedding kuyruğu ve sqlite-vec entegrasyonu. Hibrit arama (RRF). Kural motoru + LLM etiketleme.
Çıktı: `dizin search "geçen ay fatura"` doğru sonuç veriyor; etiketler DB'de.

### Faz 3 — Arayüz MVP (3 hafta)
Arama ekranı + önizleme, klasör görünümü, ilk kurulum akışı (klasör seç → model indir), ayarlar, durum çubuğu, Tauri event'leri ile ilerleme. Klavye kısayolları. tr/en.
Çıktı: İç kullanım için kullanılabilir uygulama (dogfooding başlar).

### Faz 4 — Düzenle ve Geri Al (3 hafta)
`dizin-cluster` (HDBSCAN), küme isimlendirme, öneri paneli, `dizin-actions` (plan/önizleme/uygula/undo), yinelenenler.
Çıktı: Downloads klasörü güvenle düzenlenebiliyor; her şey geri alınabiliyor.

### Faz 5 — Sertleştirme ve dağıtım (2-3 hafta)
Performans/throttling, pil modu, bozuk dosya dayanıklılığı, uzun yol/NFD/Türkçe karakter testleri, imzalama + notarization, updater, GitHub Actions release pipeline, crash raporu (isteğe bağlı), README ve web sayfası.
Çıktı: **v1.0 public beta** (macOS + Windows; Linux AppImage "best effort").

### Sonrası (v1.x adayları, öncelik sırasıyla)
OCR (ekran görüntüleri için büyük kazanım) · Yeniden adlandırma önerileri · Görsel embedding (SigLIP-2 small) · Plus/Pro profilleri (Qwen3.5-2B, Gemma 4 E2B) · App Store / Microsoft Store · Menü çubuğu/tray hızlı arama (Spotlight benzeri) · SQLCipher · "Dosyalarımla konuş" (RAG, chunk'lı indeks) · Whisper ile ses/video.

**Toplam v1.0: ~13-14 hafta.** Faz 0'daki kalite kararı zaman çizelgesini en çok etkileyen risktir.

---

## 17. Riskler ve azaltma

| Risk | Olasılık | Etki | Azaltma |
|---|---|---|---|
| 0.8B model Türkçe küme adlarında ve belirsiz sınıflandırmada yetersiz kalır | Orta | Yüksek | Faz 0'da ölçülür. Kural motoru LLM yükünü %60-70 azaltır. Yedek: Lite profilde 2B (paket 1.6 GB'a çıkar) veya kategori için küçük bir sınıflandırıcı fine-tune (Gemma 3 270M / EmbeddingGemma üstüne logistic regression — son derece ucuz ve hızlı). |
| Windows'ta GPU yok/eski sürücü → CPU embedding çok yavaş | Orta | Orta | 300M model CPU'da ~10 belge/sn yeterli; kuyruk arka planda, arama metadata/FTS ile hemen çalışır. "Sadece ad ve metadata" hızlı modu. |
| `sqlite-vec` Rust crate'inin güncel `rusqlite` ile auto-extension kaydı uyumsuz (bilinen issue #206) | Yüksek | Düşük | `register_auto_extension` ile manuel kayıt; olmazsa vektörleri BLOB olarak tutup Rust'ta SIMD brute-force cosine (100k×256 için < 30 ms) — zaten v1 ölçeğinde yeterli. LanceDB (Rust, embedded) alternatif. |
| llama-server router modu bir sürümde kırılır / preset bayrakları değişir | Düşük | Düşük | Sidecar binary sürümü sabitlenir (pinned release); yedek: iki bağımsız sidecar, istemci arayüzü aynı. |
| macOS notarization sidecar binary'de takılır | Orta | Orta | Sidecar'ı kendi sertifikamızla yeniden imzala, hardened runtime + `com.apple.security.cs.allow-jit` gerekirse. Faz 0'da denenir. |
| Yanlış taşıma → kullanıcı güven kaybı | Düşük | Çok yüksek | Onay + önizleme + tam geri alma + kaynak kod/`.git`/`.app` hariç tutma + kök dışına taşımama. Beta'da "sadece öner, uygulama" modu varsayılan. |
| Büyük klasörlerde (500k+ dosya) indeks ve RAM şişer | Düşük | Orta | v1 hedefi 100k; üstünde uyarı. Vektör 256-dim ile sınırlı. Kısmi indeks (sadece seçili kökler). |
| Türkçe karakter/NFD/case sorunları arama isabetini düşürür | Yüksek | Orta | Normalize katmanı + fixture testleri (İ/ı/ş/ğ/ü, NFD adlar) ilk günden. |
| Model lisansı (Gemma Terms) ticari dağıtımda soru işareti | Düşük | Orta | Gemma Terms ticari kullanıma açık, ama "prohibited use" ekini ürün metnine referansla. Yedek: `multilingual-e5-small` (MIT) veya `bge-m3` (MIT, 568M). |
| Tauri WebView farklılıkları (WebKitGTK/WebView2) UI hatası | Orta | Düşük | Playwright ile 3 OS smoke test; basit CSS, egzotik API yok. |

---

## 18. Açık sorular

1. **Ürün adı ve marka.** "Dizin" Türkçe pazarda anlamlı, globalde değil. Global ad + Türkçe alt başlık?
2. **Lite profil için 0.8B mi 2B mi?** Faz 0 sonunda karar. 2B seçilirse "modeller ≤ 1 GB" hedefi 1.6 GB'a revize edilir.
3. **Dağıtım modeli.** Tek seferlik lisans (Gumroad/Paddle/LemonSqueezy), freemium (Klasik ücretsiz, AI ücretli) veya açık kaynak çekirdek + ücretli uygulama? Bu, telemetri ve lisans doğrulama gereksinimlerini etkiler.
4. **Kümelemede zaman boyutu.** Konu × zaman iki boyutlu öneri mi, yoksa yalnızca konu ve zamanı ikincil bölme olarak mı?
5. **Görsel içerik v1'de ne kadar?** OCR olmadan ekran görüntüleri sadece "ekran görüntüsü" kümesine düşer; kullanıcı beklentisi bunun ötesindeyse OCR v1'e çekilmeli (macOS'ta Vision ile ucuz, Windows'ta Windows.Media.Ocr ile ucuz; Linux'ta tesseract ağır).
6. **Otomatik kural öğrenme.** Kullanıcı bir öneriyi düzelttiğinde ("bunlar fatura değil dekont") bu, kalıcı bir kurala mı dönüşmeli? v1.1 için güçlü aday, ama UI'da nasıl gösterileceği düşünülmeli.

---

## 19. Kaynaklar

Model ve araç sürümleri Eylül 2026 itibarıyla doğrulanmıştır.

- EmbeddingGemma model sayfası ve özellikleri — https://ai.google.dev/gemma/docs/embeddinggemma
- EmbeddingGemma resmi GGUF (Q8_0, 334 MB, `llama-server --embeddings`) — https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF
- Qwen3.5 küçük model serisi (0.8B/2B/4B/9B, Mart 2026, Apache 2.0) — https://artificialanalysis.ai/articles/qwen3-5-small-models
- Qwen3.5-0.8B GGUF boyutları (Q4_K_M 533 MB) — https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF
- Qwen3.5-2B GGUF boyutları (Q4_K_M 1.28 GB) — https://huggingface.co/unsloth/Qwen3.5-2B-GGUF
- Qwen3.5 yerel çalıştırma rehberi (düşünme modu, örnekleme ayarları) — https://unsloth.ai/docs/models/qwen3.5
- Gemma 4 E2B-it (Temmuz 2026, 2.3B efektif) — https://huggingface.co/google/gemma-4-E2B-it · GGUF: https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF
- Hafif model karşılaştırmaları — https://www.premai.io/blog/best-lightweight-language-models-worth-running/ · https://www.promptquorum.com/local-llms/small-local-llm-models
- llama-server router modu / model yönetimi (`--models-dir`, `--models-preset`, `--models-max`) — https://huggingface.co/blog/ggml-org/model-management-in-llamacpp · https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md
- Tauri ekosistem sürümleri (2.11.x, plugin sürümleri) — https://v2.tauri.app/release/
- Tauri v2 sidecar deneyimleri — https://dev.to/chenxxpro/bundling-a-cli-binary-as-a-tauri-v2-sidecar-lessons-from-building-a-desktop-app-5po
- `llama-cpp-2` crate (in-process alternatif) — https://docs.rs/crate/llama-cpp-2/latest
- `sqlite-vec` crate ve rusqlite uyumluluk issue'su — https://docs.rs/crate/sqlite-vec/latest · https://github.com/asg017/sqlite-vec/issues/206
- `rusqlite` 0.38 — https://docs.rs/crate/rusqlite/latest
- `notify` 8.x (FSEvents / ReadDirectoryChangesW / inotify) — https://docs.rs/crate/notify/latest
- `ort` (ONNX Runtime Rust; embedding için alternatif runtime) — https://docs.rs/crate/ort/latest
- LanceDB Rust (vektör DB alternatifi) — https://docs.rs/crate/lancedb/latest
- Açık kaynak embedding modelleri genel bakış — https://www.bentoml.com/blog/a-guide-to-open-source-embedding-models
