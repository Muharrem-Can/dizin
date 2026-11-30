# Dizin — Yerel AI Destekli Dosya Yöneticisi

**Teknik Proje Dökümanı · v0.2 · 3 Eylül 2026** — v0.1 (2 Eylül 2026) + Faz 0 doğrulama bulguları. Değişen yerler *(v0.2)* ile işaretlidir; özet için [Değişiklik günlüğü](#0-değişiklik-günlüğü-v02).

| | |
|---|---|
| Kod adı | **Dizin** (geçici; ürün adı sonra belirlenir) |
| Tür | Cross-platform masaüstü uygulaması (macOS · Windows · Linux) |
| Çekirdek fikir | Tamamen cihaz üzerinde çalışan, ~1,6 GB'lık küçük bir AI paketi ile dosyaları anlamsal olarak bulan, kümeleyen ve düzen öneren dosya yöneticisi *(v0.2: ~1 GB → 1,6 GB, bkz. §6.1)* |
| Stack | Tauri v2 (Rust) + React/TypeScript · llama.cpp `llama-server` (sidecar, router modu) · SQLite (FTS5 + sqlite-vec) |
| Bulut bağımlılığı | Yok. İlk kurulumdaki model indirmesi dışında hiçbir veri cihazı terk etmez. |
| Hedef donanım | 8 GB RAM'li herhangi bir 2019+ dizüstü; Apple Silicon'da GPU hızlandırmalı; 6-8 GB için Ultralite profili *(v0.2)* |
| Durum | **Faz 0 (doğrulama) tamamlandı — 2 Eylül 2026.** Sonuçlar: `docs/faz0/README.md`, kararlar: `docs/adr/0002`. Faz 1 başlıyor. |

---

## İçindekiler

0. [Değişiklik günlüğü (v0.2)](#0-değişiklik-günlüğü-v02)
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

## 0. Değişiklik günlüğü (v0.2)

Faz 0, 2 Eylül 2026'da M4 Pro (24 GB) üzerinde llama.cpp b10763 ile koşuldu: 200 gerçek Downloads dosyası, 44 Türkçe sorgu, beş benchmark koşusu, `footprint` ile bellek ölçümü, Tauri uçtan uca test. Ayrıntı: `docs/faz0/README.md`. Bu sürümdeki değişiklikler:

| # | Değişiklik | Bölüm | Dayanak |
|---|---|---|---|
| 1 | **Lite profil LLM'i Qwen3.5-0.8B → Qwen3.5-2B.** 0.8B "Ultralite" profiline indi. Model indirme hedefi 1 GB → 1,6 GB. | §1, §2 H5, §5, §6.1, §6.2, §13, §17 | Küme adı mantıklılığı 0.8B 4-5/10 ("Kasacık Bilim"), 2B 8/10; anonim bellek maliyeti aynı (~360 MB) |
| 2 | **LLM ile doğal dil sorgu ayrıştırma v1'den çıkarıldı.** Filtreler yalnızca kural tabanlı ayrıştırıcıdan; anlamsal sorgu asla yeniden yazılmaz. | §3, §4, §6.4c, §9.2 | Her iki model `semantic` alanını bozdu ("kredi faizini hesaplayan tablo" → "fiziği hesaplama"); ham sorgu ile hit@5 44/44 |
| 3 | **Embedding bellek bütçesi: ubatch 512, alıntı ≤ 600 karakter, istek başına ≤ 16 belge.** | §6.5, §8, §13 | Embedding örneği ayak izi ubatch ile doğrusal: 512 → 0,6 GB, 2048 → 2,0 GB; kısa alıntı arama kalitesini düşürmedi, hızı 42 → 90 belge/sn'ye çıkardı |
| 4 | **Sidecar tanımı düzeltildi:** router modu, her model kendi alt sürecinde, `--embeddings` yalnızca preset'te; `presets.ini` `version = 1` + mutlak yol; `--models-dir` kullanılmıyor; `--no-webui`. | §4, §6.3, §14 | v0.1 §4 ile §6.3 çelişiyordu; güncel README ve Faz 0 |
| 5 | **Kategori taksonomisi genişletildi:** `görsel` (kural, LLM'e gitmez), `mevzuat_talimat`, `dilekçe_yazışma`, `rehber_kılavuz`. Güven değeri eşik olarak kullanılmaz. | §6.4a, §8 | Talimat/yönetmelik → "sözleşme", dilekçe → "fatura_dekont" hataları; içeriksiz görsellere 0.8B hep "medya" dedi; güven hep 0.95-0.99 |
| 6 | **FTS5 external content** (view üzerinden) — v0.1'deki contentless tabloda `snippet()` çalışmıyordu; katlanmış (`*_fold`) sütunlar eklendi. | §7, §9.3 | Şema incelemesi |
| 7 | **Hibrit sıralama ağırlıklı RRF olarak netleştirildi** (v0.1 skor toplamı ile RRF'yi karıştırıyordu). | §9.1 | Spec incelemesi |
| 8 | **Noktasız ı katlama + NFC** tüm karşılaştırmalarda. | §7, §9.3, §12 | `remove_diacritics 2` ı'yı katlamaz; Downloads'ta 118/3.029 dosya adı NFD, "Bilirkişilik" eşleşmedi |
| 9 | **PDF: pdfium-render zorunlu**, pdf-extract yedek olmaktan çıktı. | §5, §8, §17 | 53 PDF'in 5'inde hata/panik, stdout gürültüsü, Türkçe glyph sorunları |
| 10 | **Kurulum paketi hedefi platforma göre** (macOS ≤ 25 MB, Windows/Linux ≤ 60 MB) ve sidecar paketleme reçetesi (dylib bağlantı adları, `Frameworks` rpath). | §2 H5, §12, §13 | macOS sidecar 24 MB açık / 11 MB sıkıştırılmış; Windows Vulkan 35 MB sıkıştırılmış |
| 11 | Faz 0 tamamlandı; yol haritası, riskler ve açık sorular güncellendi. Repo yapısı gerçek duruma çekildi. | §15, §16, §17, §18 | — |

---

## 1. Özet ve vizyon

Bilgisayardaki dosyaların büyük kısmı bir kez oluşturulur, bir yere atılır ve bir daha bulunamaz. Spotlight, Windows Search ve benzerleri dosya **adı** ve tam metin eşleşmesi ile çalışır; "geçen bahar imzaladığım kira sözleşmesi" ya da "İstanbul'daki ofis fotoğrafları" gibi bir soruya cevap veremezler. Düzenleme tarafında ise kullanıcıya hiçbir yardım yoktur: Downloads klasörü yıllarca birikir.

**Dizin**, bu iki boşluğu cihaz üzerinde çalışan küçük bir AI paketi ile kapatır:

- **Anlamsal arama**: Dosyaların içeriği küçük bir embedding modeli ile vektöre çevrilir; kullanıcı doğal dilde (Türkçe veya İngilizce) sorar, dosya adı hiç uyuşmasa bile doğru dosya gelir. *(v0.2: Faz 0'da 200 gerçek dosya, 44 Türkçe sorguda ilk 5'te 44/44, ilk sırada 42-43/44 — yalnızca cosine ile.)*
- **Otomatik kümeleme**: Benzer dosyalar embedding uzayında kümelenir; küçük bir dil modeli her kümeye anlamlı bir isim verir ("2025 Vergi Belgeleri", "Kombinim App Ekran Görüntüleri").
- **Düzen önerileri**: Uygulama "bu 340 dosyayı şu 6 klasöre taşıyayım mı?" diye sorar; kullanıcı onaylar, her şey geri alınabilir.

Ayırt edici tasarım kararı: **AI paketi uygulamanın içinde gelir, kullanıcı Ollama ya da başka bir şey kurmaz.** Toplam model indirmesi ~1,6 GB (Lite; Ultralite ~0,9 GB), çalışma anı anonim bellek ~1,1 GB (model ağırlıkları mmap ile dosya destekli, işletim sistemi gerektiğinde bırakır; ölçüm yöntemi §13). Bu, 8 GB RAM'li sıradan bir dizüstünde bile rahat çalışır ve ürünün "tek tıkla kur, hemen çalışır" hissini korur. *(v0.2: 900 MB / 1,5 GB → 1,6 GB / 1,1 GB; gerekçe §6.1.)*

### Neden şimdi mümkün?

2025-2026'da iki şey değişti. Birincisi, 300M parametrelik embedding modelleri (EmbeddingGemma) 100+ dilde, Türkçe dahil, birkaç yıl önceki 1B+ modellerin kalitesine ulaştı ve 200 MB RAM'de çalışıyor. İkincisi, 2B sınıfı instruct modeller (Qwen3.5-2B) sınıflandırma ve isimlendirme görevlerini Türkçe'de güvenilir yapabilir hale geldi ve GGUF olarak llama.cpp'de doğrudan çalışıyor. Bu ikisi birleşince "arama motoru + kütüphaneci" rolünü 2 GB'ın altında paketlemek mümkün oluyor. *(v0.2: Faz 0, 1B altı modelin (0.8B) etiketlemede idare ettiğini ama küme adlandırmada yetersiz kaldığını gösterdi; §6.1.)*

---

## 2. Hedefler ve hedef dışı alanlar

### Hedefler (v1.0)

| # | Hedef | Ölçüt |
|---|---|---|
| H1 | Tamamen çevrimdışı çalışma | Model indirmesi sonrası ağ erişimi kapatıldığında tüm özellikler çalışır |
| H2 | Anlamsal arama | Türkçe doğal dil sorgusunda ilk 5 sonuçta doğru dosya ≥ %85 (iç test seti: `fixtures/faz0-queries.json`, 44 sorgu) *(v0.2: Faz 0 ölçümü %100 hit@5, %95-98 hit@1)* |
| H3 | Otomatik kümeleme ve isimlendirme | 1.000 dosyalık karışık klasörde kullanıcı tarafından "mantıklı" bulunan küme oranı ≥ %80 |
| H4 | Güvenli düzenleme | Her taşıma/yeniden adlandırma tek tıkla geri alınabilir; hiçbir işlem onaysız uygulanmaz |
| H5 | Küçük ayak izi | Kurulum paketi macOS ≤ 25 MB, Windows/Linux ≤ 60 MB (Vulkan sidecar; §12); modeller Lite ≤ 1,6 GB, Ultralite ≤ 0,9 GB; boşta anonim bellek ≤ 300 MB; indeksleme sırasında ≤ 2 GB. Ölçüm: macOS `footprint`, Windows Private Bytes; `ps rss` Metal süreçlerinde yanıltıcıdır (§13) *(v0.2)* |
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

**S1 — "Şu dosya neredeydi?"** Kullanıcı arama kutusuna "geçen ay muhasebeye gönderdiğim fatura pdf" yazar. Kural tabanlı ayrıştırıcı "pdf" ve "geçen ay" ifadelerini filtreye çevirir (`{ext: pdf, değiştirilme: önceki takvim ayı}`), geri kalan metin **olduğu gibi** embed'lenir (LLM yeniden yazımı yok; §9.2), hibrit arama yapar ve 0.3 sn içinde dosyayı önizlemesiyle gösterir. *(v0.2)* Kullanıcı Enter'a basınca dosya varsayılan uygulamada açılır; ⌘/Ctrl+Enter ile Finder/Explorer'da gösterilir.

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
│  │  arama, kural│  │  → uygula →   │  │  sidecar yaşam döngüsü)│ │
│  │  filtreler)  │  │  undo log)    │  │                        │ │
│  └──────────────┘  └───────────────┘  └───────────┬────────────┘ │
└───────────────────────────────────────────────────┼──────────────┘
                                                    │ HTTP localhost
                                       ┌────────────▼─────────────┐
                                       │ llama-server (sidecar)   │
                                       │ • EmbeddingGemma-300M    │
                                       │ • Qwen3.5-2B-Instruct    │
                                       │   (Ultralite: 0.8B)      │
                                       │ router: her model kendi  │
                                       │ alt sürecinde  (v0.2)    │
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
- **Router modu** *(v0.2)*: `-m` verilmez; modeller `presets.ini` ile tanımlanır, her biri kendi alt sürecinde çalışır, tek OpenAI-uyumlu API isteği `model` alanıyla yönlendirir. `--embeddings` yalnızca embedding modelinin preset bölümündedir; router'a verilen CLI bayrakları preset'i ezdiği için router komut satırına **verilmez** (§6.3). v0.1'deki "aynı süreçte, `--embeddings` bayrağı ile" ifadesi yanlıştı.
- llama.cpp güncellemesi = sadece binary değişimi. Sürüm `models/manifest.json`'da b-etiketiyle sabittir (Faz 0: b10763); GitHub `releases/latest` binary içermeyen bir etiket döndüğü için "latest" asla kullanılmaz *(v0.2)*.

Dezavantajı HTTP gecikmesi (Faz 0: sıcak embedding isteği uçtan uca 7-12 ms, /health 100-200 ms'de hazır) ve ayrı bir süreç ağacı; ikisi de bu iş yükü için önemsiz. Faz 0'da router + iki model örneği tek `SIGTERM` ile temiz kapandı *(v0.2)*. v2'de "Lite" profili için in-process (`llama-cpp-2`) yeniden değerlendirilebilir.

---

## 5. Teknoloji yığını

| Katman | Seçim | Sürüm (Eyl 2026) | Gerekçe |
|---|---|---|---|
| Uygulama çatısı | **Tauri v2** | 2.11.x | ~10 MB kurulum, düşük RAM, Rust çekirdek, sistem WebView. Sidecar ve fs/dialog/shell eklentileri olgun. |
| Arayüz | React 19 + TypeScript + Vite | — | Ekosistem, bileşen kütüphaneleri, ekibin mevcut deneyimi |
| UI bileşenleri | Tailwind CSS + shadcn/ui + TanStack Virtual | — | Native görünüm için özelleştirilebilir; 100k satırlık listelerde sanal kaydırma zorunlu |
| Durum yönetimi | Zustand + TanStack Query | — | Tauri event'lerinden gelen indeksleme ilerlemesi için hafif reaktif katman |
| Çekirdek dil | **Rust** (edition 2024) | 1.85+ (Faz 0: 1.98) | Dosya sistemi I/O, hash, paralel çıkarma ve vektör hesapları için performans + güvenlik |
| Async runtime | tokio | 1.x | Kuyruklar, sidecar HTTP istemcisi, watcher olayları |
| Dosya izleme | **notify** + notify-debouncer-full | 8.x | FSEvents (macOS), ReadDirectoryChangesW (Windows), inotify (Linux) tek API ile |
| Veritabanı | **SQLite** (rusqlite, bundled) + WAL | rusqlite 0.40 *(v0.2)* | Tek dosya, sıfır kurulum, milyon satırda hızlı |
| Tam metin arama | SQLite **FTS5** (unicode61, `remove_diacritics 2`) + uygulama tarafında NFC ve ı→i katlama (`*_fold` sütunları, §9.3) | — | BM25 sıralaması, snippet (external content ile, §7), prefix arama *(v0.2)* |
| Vektör arama | **sqlite-vec** | 0.1.9 | Aynı DB'de vektör tablosu; 100k vektörde brute-force < 50 ms. Bkz. §17 (rusqlite entegrasyon notu) |
| LLM/embedding runtime | **llama.cpp `llama-server`** (sidecar, router modu) | b10763 — manifest'te sabit *(v0.2)* | GGUF, Metal/Vulkan/CPU, OpenAI-uyumlu `/v1/embeddings` ve `/v1/chat/completions` |
| Embedding modeli | **EmbeddingGemma-300M** (Q8_0 GGUF) | 334 MB | 100+ dil, Türkçe dahil; MRL ile 768→256 boyut kısaltma; ~200 MB RAM |
| Etiketleme/isimlendirme modeli | **Qwen3.5-2B-Instruct** (Q4_K_M GGUF); Ultralite: Qwen3.5-0.8B | 1,28 GB / 533 MB | Apache 2.0, 201 dil, düşünme modu kapalı. Faz 0: küme adlandırmada 0.8B 4-5/10, 2B 8/10 (§6.1) *(v0.2)* |
| PDF metin | **pdfium-render** (PDFium; ~5 MB kütüphane/platform, sidecar gibi paketlenir) | — | Faz 0: pdf-extract 53 PDF'in 5'inde hata/panik, stdout'a gürültü, Türkçe glyph sorunları → yedek olarak bile kullanılmaz *(v0.2)* |
| Office | docx-rs / zip+quick-xml (docx, pptx), calamine (xlsx) | — | Saf Rust, dış bağımlılık yok |
| Görsel | image + kamadak-exif; boyut/EXIF/perceptual hash (blockhash) | — | Kümeleme için pHash, benzer görselleri bulmak için |
| Metin normalizasyonu | unicode-normalization (NFC) + `dizin_core::text` (Türkçe küçük harf, ı→i katlama, beyaz liste) | — | macOS NFD adlar gerçek: Downloads'ta 118/3.029 dosya (Faz 0) *(v0.2)* |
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
| Embedding (tüm profiller) | **EmbeddingGemma-300M** Q8_0 | 334 MB | 310 MB tek belge · 630 MB (ubatch 512, 16'lık batch) — bkz. §6.5 *(v0.2)* | Gemma Terms (ticari kullanıma açık) | 100+ dil, 2K bağlam, Matryoshka ile 256-boyut kesme; Google resmi GGUF (`ggml-org/embeddinggemma-300M-GGUF`) |
| Embedding (alternatif) | multilingual-e5-small | ~120 MB (ONNX/GGUF) | ~150 MB | MIT | Daha küçük ama Türkçe kalitesi düşük; sadece "ultra-lite" profili için |
| LLM (Ultralite) | **Qwen3.5-0.8B-Instruct** Q4_K_M | 533 MB | ~350 MB anonim + 533 MB mmap (8K bağlam, 2 slot) | Apache 2.0 | Faz 0: etiket kategorisi ≈%55-60, küme adı 4-5/10 ("Kasacık Bilim", "Bilgi Günü"), başlığa sistem prompt'undaki örneği ("Kira Sözleşmesi") kopyalıyor, tekrar döngüleri → yalnızca 6-8 GB makineler; küme adı şablonla *(v0.2)* |
| LLM (varsayılan: Lite ve Plus) | **Qwen3.5-2B-Instruct** Q4_K_M | 1,28 GB | ~360 MB anonim + 1,28 GB mmap (8K bağlam, 2 slot) | Apache 2.0 | Faz 0: küme adı 8/10 ("Haciz ve Vergi Dairesi Belgeleri", "Kira ve Gayrimenkul Belgeleri"), akıcı Türkçe başlık, 0 şema hatası; GPU'da etiket p50 1,2 sn *(v0.2)* |
| LLM (değerlendirildi, elendi) | Gemma 4 E2B-it | 3.1 GB | ~4 GB | Apache 2.0 | Kalite yüksek ama "küçük" hedefiyle uyumsuz; v2'de "Pro" profili adayı |

**Varsayılan paket (Lite): 334 MB + 1,28 GB = ~1,6 GB indirme. Ultralite: ~870 MB. Çalışma anı anonim bellek: router 120 MB + embedding ~630 MB + LLM ~360 MB ≈ 1,1 GB; ağırlıklar mmap (§13).** *(v0.2 — Faz 0 kararı, ADR-0002.)*

*(v0.2)* **Faz 0 karşılaştırması** (200 gerçek Downloads dosyası, 44 sorgu, M4 Pro/Metal; `docs/faz0/README.md`):

| | Qwen3.5-0.8B | Qwen3.5-2B |
|---|---|---|
| Arama hit@1 / hit@5 (embedding ortak) | 42 / 44 | 43 / 44 |
| Belge etiketi kabul edilebilir (≈65 belge, insan değ.) | ≈%55-60 | ≈%60-65 |
| Küme adı mantıklı (10 küme) | 4-5 | 8 |
| JSON şema hatası (etiket + küme + ayrıştırma) | 0 (tuned) | 0 |
| Etiket gecikmesi p50 / p95 | 0,7 / 1,0 sn | 1,2 / 1,5 sn |
| Model yükleme (sıcak) | 0,9-1,2 sn | 1,6-1,9 sn |
| Anonim bellek (ctx 8192, 2 slot) | 353 MB | 362 MB |

Karar gerekçesi: kalite farkı düşük frekanslı ama kullanıcının doğrudan gördüğü işte (küme adı, başlık); 0.8B'nin uydurduğu adlar ürün güvenini bozar. Anonim bellek maliyeti aynı; fark 750 MB mmap ağırlık. Kategori isabetinde iki model de taksonomiye takıldı (§6.4a). Doğrulanmamış: Windows/Linux CPU gecikmesi (2B için tahmin 3-4 sn/etiket; Faz 5'te ölçülecek).

Model dosyaları kurulum paketine gömülmez; ilk açılışta Hugging Face'ten (veya kendi CDN'imizden) SHA-256 doğrulamalı indirilir. Kurulum paketi böylece ~15-20 MB kalır ve App Store/notarization süreçleri sadeleşir. Kurumsal dağıtım için "modeller dahil" offline installer ayrıca üretilir.

### 6.2 Çalışma profilleri

| Profil | Koşul | Embedding | LLM | Not |
|---|---|---|---|---|
| Klasik | Model inmemiş / kullanıcı kapatmış / < 6 GB RAM | — | — | Metadata + FTS5 arama, hash ile yinelenen bulma. AI özellikleri gri. |
| Ultralite *(v0.2)* | 6-8 GB RAM veya çok yavaş CPU | EmbeddingGemma 256-dim | Qwen3.5-0.8B | Anlamsal arama + etiketleme; küme adı LLM yerine şablonla ("Faturalar (84)") |
| Lite (varsayılan) | ≥ 8 GB RAM | EmbeddingGemma 256-dim | Qwen3.5-2B *(v0.2: 0.8B → 2B)* | Hedef profil |
| Plus | ≥ 16 GB RAM veya kullanıcı seçimi | EmbeddingGemma 768-dim | Qwen3.5-2B (v1.x adayı: Gemma 4 E2B) | 768-dim → yeniden indeksleme gerekir |

Profil seçimi otomatiktir ama Ayarlar'dan değiştirilebilir. Embedding boyutu değişince yeniden indeksleme gerekir; uygulama bunu açıkça söyler.

### 6.3 Sidecar yaşam döngüsü (Model Manager) *(v0.2: Faz 0'da doğrulanan biçim)*

```
app start
  └─ ModelManager::ensure_models()      # dosyalar var mı, boyut + SHA-256 doğru mu (manifest.json)
       ├─ eksik → indirme UI'ı (ilerleme, duraklat, iptal; tek yazıcı, .part → rename)
       └─ tamam → presets.ini yaz (mutlak yollar) ve spawn llama-server (router modu: -m yok, --models-dir yok)
                    --models-preset <app_data>/models/presets.ini
                    --models-max 2
                    --host 127.0.0.1 --port <rastgele boş port>
                    --api-key <rastgele, sadece bu oturum>
                    --no-webui
  └─ GET /health (router seviyesinde, anahtar istemez, model yüklemez) → 100-200 ms'de hazır
  └─ istek geldikçe model yüklenir (sıcak: embedding 0,5 sn, 2B 1,7 sn; ilk kurulumda soğuk 13-14 sn — Metal shader derleme)
  └─ uygulama 5 dk boşta → sidecar tamamen durdurulur (SIGTERM router'a; alt süreçler onunla kapanır)
```

`presets.ini` — güncel biçim: dosya başında `version = 1`, `[*]` ortak ayarlar, her bölüm bir model; anahtarlar CLI bayrağı adıyla aynı, model yolları **mutlak**:

```ini
version = 1

[*]
n-gpu-layers = 99          ; Metal/Vulkan yoksa router CPU'ya düşer

[embeddinggemma-300m]
model = /abs/.../embeddinggemma-300M-Q8_0.gguf
embeddings = true
ctx-size = 2048
batch-size = 512           ; pooled embedding'de tek belgenin token sayısı ubatch'i aşamaz;
ubatch-size = 512          ; alıntı ≤ 600 karakter (≈450 token) — bellek: 0,6 GB (2048'de 2,0 GB), bkz. §6.5

[qwen3.5-2b]
model = /abs/.../Qwen3.5-2B-Q4_K_M.gguf
ctx-size = 8192            ; 2 slot × 4096
parallel = 2
jinja = true
reasoning-budget = 0       ; düşünme kapalı; istek tarafında da chat_template_kwargs {"enable_thinking": false}
temp = 0.7
top-p = 0.8
top-k = 20
min-p = 0
presence-penalty = 1.5     ; tekrar döngülerine karşı (Faz 0'da 0.8B "takım, takım, takım…" üretti)
repeat-penalty = 1.1
```

Kurallar: (1) Router'a verilen CLI argümanları preset'i **ezer** → `--embeddings`, `--ctx-size` gibi model bayrakları router komut satırına verilmez. (2) `--models-dir` preset ile birlikte kullanılmaz: aynı GGUF hem dosya adıyla hem preset adıyla listelenir; preset tek kaynaktır. (3) Ürettiğimiz her JSON isteği `response_format: {type: "json_schema"}` taşır; sunucu şemayı grammar'a çevirir (Faz 0: 474 çağrıda 0 biçim hatası, tek istisna token limiti — görev başına `max_tokens` ayarlanır).

Router modu her modeli kendi alt sürecinde çalıştırır ve OpenAI-uyumlu API'de `"model": "embeddinggemma-300m"` / `"model": "qwen3.5-2b"` alanıyla yönlendirir; Model Manager tek bir süreç ağacını izler (`dizin-models::Sidecar`). Router modu bir sürümde kırılırsa yedek plan iki bağımsız sidecar (embedding + chat) — kod tarafında `AiClient` arayüzü aynı kalır.

Sidecar sadece `127.0.0.1`'e bağlanır, oturum başına üretilen API anahtarı ister, Web UI kapalıdır (`--no-webui`); başka bir yerel süreç modeli kullanamaz. `/health` anahtarsızdır ama yalnızca durum döndürür.

### 6.4 LLM'in yaptığı işler (ve yapmadıkları)

LLM **üç** dar görevde kullanılır (v0.1'deki dördüncü görev, sorgu ayrıştırma, v0.2'de çıkarıldı), hepsi JSON şema kısıtlı (grammar) ve Rust tarafında ikinci kez doğrulamalı:

**a) Kategori etiketleme** — Dosya başına bir kez, içerik özeti (ilk ~300 token) + metadata ile:

```
SYSTEM: Sen bir dosya sınıflandırıcısın. Yalnızca JSON döndür.
Kategoriler: sözleşme, mevzuat_talimat, dilekçe_yazışma, fatura_dekont, kimlik_resmi_belge,
rapor, rehber_kılavuz, sunum, tablo_veri, kaynak_kod, tasarım, fotoğraf, görsel,
ekran_görüntüsü, kurulum_dosyası, arşiv, medya, not_taslak, diğer
USER: Dosya adı: kira_sozlesmesi_v3_final.pdf
Klasör: ~/Downloads
İçerik: "KİRA SÖZLEŞMESİ  Kiraya veren: ... Kiracı: ... Aylık kira bedeli ..."
→ {"category":"sözleşme","confidence":0.94,"entities":{"date":"2025-03-01","parties":["..."]},"title":"Kira Sözleşmesi — Mart 2025"}
```

*(v0.2)* **Taksonomi genişletildi** — Faz 0'da iki model de talimat/yönetmelik/rehberi `sözleşme`, dilekçe/itiraz/haciz evrakını `fatura_dekont`/`kimlik_resmi_belge`, CV'yi `kimlik_resmi_belge` yaptı; darboğaz model değil sınıf eksikliğiydi. Yeni sınıflar: `mevzuat_talimat` (talimat, yönetmelik, tebliğ, kural kitabı), `dilekçe_yazışma` (dilekçe, itiraz, ihbarname, resmi yazışma, e-posta metni), `rehber_kılavuz` (kurulum/kullanım rehberi, kılavuz), `görsel` (kamera fotoğrafı olmayan resim: AI üretimi, web görseli, logo — **kural ile**, LLM'e gitmez). Sistem prompt'unda her sınıfın 3-5 kelimelik tanımı ve **örnek başlık verilmez**: Faz 0'da 0.8B, prompt'taki "Kira Sözleşmesi" örneğini başlık olarak kopyaladı.

*(v0.2)* **Güven değeri karar için kullanılmaz.** İki model de neredeyse her dosyaya 0.95-0.99 döndürdü; `confidence` yalnızca gösterim içindir, akış `labels.source` (rule | llm | user) ile yönetilir. Başlık dosya adının kopyasıysa uzantısız temizlenmiş ada düşülür (`dizin_ai::tasks`).

Yüksek güvenle kural tabanlı çözülebilen dosyalar (uzantı `.dmg/.exe/.pkg` → kurulum dosyası; `Screenshot 2026-..` → ekran görüntüsü; `.ts/.rs/.py` → kaynak kod; EXIF'li jpg → fotoğraf; **EXIF'siz png/webp/jpg → görsel/fotoğraf**) LLM'e **hiç gönderilmez**. *(v0.2)* Faz 0 ölçümü: görsel kuralı olmadan kural kapsamı 200 dosyada yalnızca %23 idi (0.8B içeriksiz görsellerin hepsine "medya" dedi); görsel kuralıyla %55, LLM çağrısı 154 → 90. Spec'in %60-70 hedefine OCR (v1.1) ve daha çok ad kalıbıyla ulaşılır. İçeriği olmayan hiçbir dosya LLM'e gönderilmez: adından kategori tahmini gürültüden ibarettir.

**b) Küme isimlendirme** — Kümeleyici bir grup oluşturunca, gruptan 8-12 temsilci dosyanın adı + başlığı verilir, model kısa Türkçe bir isim ve hedef klasör önerisi döner:

```
→ {"name":"Çanka Group — Arazi Bilgi Formları","suggested_folder":"Belgeler/Çanka Group/Arazi Formları","reason":"Hepsi aynı şablondan üretilmiş arazi bilgi formu"}
```

*(v0.2)* Faz 0 (aynı 10 küme): 2B "Haciz ve Vergi Dairesi Belgeleri", "Kira ve Gayrimenkul Belgeleri", "Hukuk Teknolojileri", "ChatGPT Resimler" (8/10 mantıklı); 0.8B "Bilgi Günü", "Kasacık Bilim", "İşletme Gönderileri" (4-5/10). Bu görev Lite/Plus'ta 2B ile yapılır; Ultralite'ta LLM çağrılmaz, ad şablondan üretilir: `{baskın kategori} · {yıl aralığı} ({n})`. Şema sınırları: `name ≤ 60`, `suggested_folder ≤ 120`, `reason ≤ 160` karakter, `max_tokens 220`; `suggested_folder` parçalara bölünüp beyaz listeden geçer, `..` ve kök dışı yol atılır.

**c) ~~Doğal dil sorgu ayrıştırma~~ — v0.2'de v1 kapsamından çıkarıldı.** Faz 0'da her iki model de yapısal filtreleri üretirken `semantic` alanını bozdu: "kredi faizini hesaplayan tablo" → "fiziği hesaplama", "yapay zeka modellerinin fiyat karşılaştırması" → "yaşam boyu öğrenme", "bilirkişiye ne kadar ücret ödenir" → "bilgirsizce ücret"; `category` alanı gürültülü (sık sık `kaynak_kod`), tarih alanları örnek verilmeden uyduruluyordu. Ham sorgu ile vektör arama 44/44 bulurken LLM yeniden yazımı isabeti düşürür. Karar: filtreler (uzantı, tarih, boyut, klasör, etiket) yalnızca **kural tabanlı ayrıştırıcıdan** gelir (§9.2); anlamsal kısım asla yeniden yazılmaz. LLM ayrıştırma ileride yalnızca kuralın yakalayamadığı ifadeler için ve yalnızca `ext/date/category` alanları için, bayrak arkasında değerlendirilebilir; `semantic` alanı LLM'den hiçbir zaman alınmaz.

**d) Yeniden adlandırma önerisi** (v1.1) — `IMG_4821.jpg`, `document (3).pdf` gibi anlamsız adlar için içerikten türetilmiş ad önerisi.

LLM'in **yapmadıkları**: arama sıralaması (bunu embedding + BM25 yapar), sorgu yeniden yazımı *(v0.2)*, dosya taşıma (Action Engine yapar), serbest sohbet.

### 6.5 Embedding stratejisi *(v0.2: Faz 0 ölçümleriyle)*

- **Girdi metni** (EmbeddingGemma belge prefix'i ile): `title: {dosya adı} | text: {klasör yolu son 2 seviye} | {başlık | none} | {içeriğin ilk 600 karakteri}`. Dosya adı ve yolun dahil edilmesi, içeriği olmayan dosyalarda (görsel, arşiv) bile anlamlı vektör üretir. Sorgu prefix'i: `task: search result | query: {sorgu}`.
- **Alıntı uzunluğu 600 karakter** (v0.1: 1.500). Türkçe metin Gemma tokenizer'ında ≈1,4 karakter/token; 1.500 karakter 1.000+ token oluyor ve pooled embedding'de tek belge `ubatch`'e sığmak zorunda. 600 karakter ≈ 450 token, `ubatch = 512`. Faz 0: kısa alıntı arama isabetini düşürmedi (hit@5 44/44 her iki uzunlukta), hızı 42 → 90 belge/sn'ye çıkardı. İstemci sunucudan "input is too large" alırsa alıntıyı yarılayıp yeniden dener; hiçbir belge embedding'siz kalmaz.
- **Bellek**: embedding örneğinin anonim ayak izi `ubatch` ile doğrusal büyür (Faz 0, 16 belgelik batch sonrası): 512 → 629 MB, 1024 → 1.085 MB, 2048 → 2.026 MB. v0.1'deki "~200-250 MB" varsayımı yalnızca tek belge ve küçük batch için doğru. Bu yüzden `ubatch 512` ve istek başına ≤ 16 belge (varsayılan 8) sabittir; ubatch artırılacaksa H5 bütçesi yeniden hesaplanır.
- **Uzun belgeler**: ilk 600 karakter **artı** belge ortasından 600 karakter; iki vektörün ortalaması (Faz 2). Tam chunk'lama (RAG) v1 kapsamı dışında — hedef "dosyayı bul", "dosyanın içinde bul" değil.
- **Görseller**: v1'de EXIF + dosya adı + (varsa) OCR metni embed edilir. CLIP tabanlı görsel embedding (örn. SigLIP-2 small, ~100 MB) v1.1 adayı.
- **Boyut**: Lite/Ultralite 256-dim (MRL kesme + L2 normalize; kesme istemci tarafında, sunucu 768 döndürür). 100k dosya × 256 × 4 byte ≈ 100 MB — kabul edilebilir.
- **Normalizasyon**: girdi metni NFC'dir (§9.3); embedding modeli diakritiklere duyarlıdır, katlama **yapılmaz** (katlama yalnızca FTS tarafında).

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
  name TEXT NOT NULL,              -- NFC
  name_fold TEXT NOT NULL,         -- tr_fold(name): NFC + Türkçe küçük harf + ı→i/ş→s… (FTS için, §9.3)  (v0.2)
  path_fold TEXT NOT NULL,         -- tr_fold(path)  (v0.2)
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
  title_fold TEXT,                 -- tr_fold(title)  (v0.2)
  text_fold TEXT,                  -- tr_fold(text_excerpt); +4 KB/dosya, ı katlaması için bilinçli çift depolama  (v0.2)
  page_count INTEGER,
  lang TEXT,                       -- whatlang ile tespit
  exif_json TEXT,
  phash BLOB,                      -- görseller için perceptual hash
  extracted_at INTEGER
);

-- Tam metin (FTS5, external content: view üzerinden → FTS kendi metin kopyasını tutmaz; snippet()/highlight() çalışır)
-- v0.2: v0.1'deki content='' tanımı "contentless" tabloydu; contentless tabloda snippet/highlight çalışmaz ve
-- external content ile karıştırılmıştı. Katlanmış sütunlar indekslenir; sorgu da aynı katlamadan geçer (§9.3).
CREATE VIEW fts_source AS
  SELECT f.id AS id, f.name_fold AS name, c.title_fold AS title, c.text_fold AS text_excerpt, f.path_fold AS path
  FROM files f LEFT JOIN content c ON c.file_id = f.id
  WHERE f.status <> 'deleted';
CREATE VIRTUAL TABLE content_fts USING fts5(
  name, title, text_excerpt, path,
  content='fts_source', content_rowid='id',
  tokenize = "unicode61 remove_diacritics 2 tokenchars '_-'"
);
-- files ve content üzerindeki INSERT/UPDATE/DELETE tetikleyicileri content_fts'i günceller
-- (external content deseni: önce 'delete' komutu ile eski satır, sonra yeni satır eklenir).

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

Notlar: Yollar her zaman NFC normalize edilir (macOS HFS+/APFS NFD döndürebilir; *v0.2:* Faz 0'da kullanıcının Downloads klasöründeki 3.029 dosyanın 118'i NFD adlıydı ve "Bilirkişilik" NFC sorguyla eşleşmedi — normalizasyon dosya sistemi sınırında, tek giriş noktasında yapılır: `dizin_core::text::nfc`). `content_hash` varsayılan olarak `blake3(ilk 1 MB) + size` ile hesaplanır; yinelenen adaylarında tam hash doğrulaması yapılır.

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
| PDF | PDFium ile ilk 5 sayfa + orta sayfa; metin yoksa `needs_ocr` işareti. *(v0.2: pdf-extract değil — Faz 0'da 53 PDF'in 5'i hata/panik, `Invalid cross-reference table`)* | 4.000 karakter |
| DOCX/PPTX | ZIP içinden `document.xml` / slide XML'leri, paragraf sırasıyla | 4.000 karakter |
| XLSX/CSV | Sayfa adları + ilk 20 satır | 2.000 karakter |
| TXT/MD/kod | Doğrudan; kodda dosya başındaki yorum + fonksiyon/sınıf adları | 4.000 karakter |
| Görsel | EXIF (tarih, kamera, GPS), boyut, pHash; OCR opsiyonel | — |
| Video/Ses | Süre, codec, EXIF; içerik yok (v2: Whisper) | — |
| Arşiv | Sadece dosya listesi (ilk 50 girdi) | — |

Çıkarma bir `spawn_blocking` havuzunda çalışır (CPU sayısı - 1 iş parçacığı); tek bir bozuk PDF'nin pipeline'ı kilitlememesi için dosya başına 10 sn timeout ve panik yakalama vardır.

### [3] Embed

- Toplu istek: 8-16 belge tek `/v1/embeddings` çağrısında (ubatch 512, alıntı ≤ 600 karakter; §6.5). *(v0.2)* Faz 0: M4 Pro/Metal'de **90 belge/sn** (200 belge 2,2 sn); 8 GB Windows dizüstünde CPU ile tahmini ~10-15 belge/sn (ölçülmedi). 10.000 dosyanın tamamı 2-15 dk; kullanıcı bu sırada aramayı kullanabilir (metadata + FTS zaten hazır).
- Öncelik: Kullanıcının o an baktığı klasör → son değiştirilenler → geri kalanı.
- Pil modunda veya CPU %70'in üzerindeyse kuyruk yavaşlar (adaptive throttling).

### [4] Label & Cluster

- Etiketleme: önce kural motoru (uzantı, ad kalıbı, klasör adı, MIME, EXIF); kural yoksa veya kural güveni < 0.8 ise LLM. İçeriksiz görseller kuralla kapanır, LLM'e gitmez. *(v0.2)* Faz 0: 200 dosyada kural kapsamı %55, LLM 90 çağrı, p50 1,2 sn (2B, Metal), 0 şema hatası. LLM'in `confidence` alanı eşik olarak kullanılmaz (§6.4a).
- Kümeleme, kullanıcı "Düzenle" dediğinde **isteğe bağlı** ve **klasör kapsamlı** çalışır (bütün diski kümelemek anlamsız). Algoritma:
  1. Kapsamdaki vektörler alınır (n ≤ 20.000; aşarsa örneklem + atama).
  2. HDBSCAN (`min_cluster_size = max(5, n/200)`) → gürültü noktaları "Diğer" kümesine. *(v0.2: Faz 0'da k-means++ ile doğrulandı — 200 dosya, k=10, 5,6 sn dahil isimlendirme; HDBSCAN Faz 4'te.)*
  3. Her küme için temsilciler (centroid'e en yakın 10, ad + varsa LLM/çıkarılmış başlık) → LLM isimlendirme (Lite/Plus); Ultralite'ta şablon ad (§6.4b).
  4. Zaman ve tür sinyalleri ile ikincil bölme: aynı kümede 2023 ve 2026 dosyaları varsa yıl alt kümeleri önerilir.
- Sonuç `clusters` tablosuna `proposed` olarak yazılır; UI'a event ile bildirilir.

---

## 9. Arama

### 9.1 Hibrit sıralama *(v0.2: v0.1'de ağırlıklı skor toplamı ile RRF karıştırılmıştı; cosine ve BM25 farklı ölçeklerde olduğundan skorlar değil sıralar birleştirilir)*

Vektör (cosine, sqlite-vec) ve FTS5 (BM25) sorguları paralel çalışır, her biri ilk 200 adayı **sıralı** verir. Birleştirme ağırlıklı Reciprocal Rank Fusion:

```
skor(d) = w_vec / (k + rank_vec(d)) + w_bm25 / (k + rank_bm25(d)) + bonus(d)

k = 60
w_vec = 0.65 · w_bm25 = 0.35              (uzun doğal dil sorgusu — varsayılan)
w_vec = 0.45 · w_bm25 = 0.55              (kısa sorgu ≤ 2 kelime, muhtemelen dosya adı)
bonus(d) = (0.10 · yenilik(d) + 0.05 · kullanım(d)) / k
   yenilik  = exp decay, yarı ömür 90 gün, 0-1
   kullanım = son açılma/tıklanma, 0-1
BM25 alan ağırlıkları: bm25(content_fts, 3.0, 2.0, 1.0, 1.0)  → name ×3, title ×2, text ×1, path ×1
```

- Yalnızca bir listede olan aday diğer terimden 0 alır; filtreler (tür, tarih, klasör, etiket) füzyondan **önce** iki sorguya da uygulanır (aday havuzu daralmasın diye).
- *(v0.2)* Faz 0'da yalnızca cosine ile hit@1 42-43/44, hit@5 44/44 ölçüldü; BM25 katkısı esas olarak tam ad/kısa sorgu ve embedding'in kaçırdığı nadir terimler içindir. Ağırlıklar Faz 2'de aynı fixture ile ayarlanır.
- Yazarken arama: 150 ms debounce; FTS önek araması anında, vektör araması sorgu embed'i (~7 ms sıcak) sonrası gelir ve sonuçları yumuşakça günceller.
- Hedef gecikme: 100k dosyada p95 < 300 ms.

### 9.2 Doğal dil filtreleri *(v0.2: yalnızca kural tabanlı)*

Sorgu kural tabanlı bir ayrıştırıcıdan geçer; yakalanan ifadeler sorgudan çıkarılıp filtreye çevrilir, **kalan metin olduğu gibi** embed'lenir ve FTS'e gider:

| İfade | Filtre |
|---|---|
| `pdf`, `docx`, `excel`, `xlsx`, `görsel`, `fotoğraf`, `video`… | `ext` / `kind` |
| `bugün`, `dün`, `bu hafta`, `geçen hafta`, `geçen ay`, `son 3 ay`, `2025`, `mart 2026`, `2025-2026` | `modified_after/before` (takvim ayı/yılı sınırları) |
| `>10mb`, `10 mb'den büyük`, `küçük dosyalar` | `size` |
| `Downloads'ta`, `Belgeler klasöründe` | `root/path` öneki |
| `sözleşme`, `fatura`, `ekran görüntüsü`… (etiket adları ve eş anlamlıları) | `category` (yalnızca kullanıcı etiket sözlüğüyle eşleşince) |

LLM bu adımda **kullanılmaz** (§6.4c: Faz 0'da anlamsal kısmı bozdu). Sonuç filtreler UI'da "çip" olarak gösterilir, kullanıcı tek tıkla kaldırabilir; kaldırınca ifade sorguya geri döner. Bu şeffaflık, ayrıştırıcı yanlış anladığında kullanıcının ne olduğunu görmesini sağlar.

### 9.3 Türkçe'ye özel

- FTS5 `remove_diacritics 2`: "sözleşme" ↔ "sozlesme" eşleşir. *(v0.2)* Ama **noktasız ı**'yı katlamaz (ı ayrı bir harftir, diakritiği yoktur): "ilik" ile "ılık" eşleşmez. Çözüm: indekslenen metin ve sorgu FTS'e girmeden `tr_fold` ile katlanır (NFC → Türkçe küçük harf → ı→i, ş→s, ğ→g, ü→u, ö→o, ç→c → kalan birleşik işaretler atılır); katlanmış metin `*_fold` sütunlarında tutulur (§7).
- Sorgu ve belge NFC normalize; `İ→i`, `I→ı` küçültme kuralı Türkçe locale ile (Rust'ta `dizin_core::text::tr_lowercase`; `str::to_lowercase()` `I`→`i` yapar). Embedding girdisi katlanmaz, yalnızca NFC'dir.
- Basit ek kırpma (suffix stripping) sadece BM25 tarafında, "sözleşmeler/sözleşmesi/sözleşmeyi" için hafif bir stemmer; anlamsal taraf zaten ek-bağımsız.

---

## 10. Gruplama ve düzenleme önerileri

### 10.1 Akış

```
Kullanıcı klasör seçer → "Düzenle"
   → Clusterer çalışır (ilerleme çubuğu, iptal edilebilir)
   → Öneri paneli: küme kartları (isim, sayı, örnek dosyalar, hedef klasör, gerekçe)  — isim: Lite/Plus LLM (2B), Ultralite şablon (v0.2)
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
| **Ayarlar** | Kökler ve hariç tutmalar · AI profili (Klasik/Ultralite/Lite/Plus) ve model durumu *(v0.2)* · İndeksleme davranışı (pil, saat aralığı, tray) · Gizlilik (telemetri kapalı varsayılan) · Hakkında. |
| **İlk kurulum** | 3 adım: klasör seç → model indir (ilerleme, atlanabilir → Klasik mod) → macOS'ta izinler. |

### İlerleme ve şeffaflık

Alt durum çubuğu her zaman ne olduğunu söyler. AI kaynaklı her öğe (etiket, küme adı, filtre) küçük bir ✦ işareti taşır ve üzerine gelince "neden" açıklaması gösterir. Bu, güven inşası için tasarım gereksinimidir, süs değil.

---

## 12. Platform notları

### macOS

- **TCC izinleri**: Downloads, Documents, Desktop klasörleri için sistem otomatik izin ister; tüm disk için "Full Disk Access" gerekir. Kullanıcıyı ilk kurulumda **sadece seçtiği klasörler** için yönlendir; FDA'yı isteğe bağlı sun.
- Sandbox: App Store dağıtımı için security-scoped bookmarks gerekir (kullanıcının seçtiği klasörlere kalıcı erişim). Doğrudan dağıtımda (notarized DMG) gerekmez. **v1: doğrudan dağıtım**, App Store v1.x'te.
- Dosya adları NFD gelir → NFC normalize (§7).
- Sidecar `llama-server` Metal ile derlenmiş, iki ayrı binary (`-aarch64-apple-darwin`, `-x86_64-apple-darwin` — Tauri sidecar adlandırması). *(v0.2 — Faz 0 paketleme reçetesi, `scripts/fetch-llama-server.sh`)*: resmi arşivde `llama-server` 51 KB'lık bir yükleyici, gerçek kod **10 dylib**'te (`libllama-server-impl`, `libllama-common.0`, `libllama.0`, `libmtmd.0`, `libggml*.0`); toplam **24 MB açık / 11 MB sıkıştırılmış**. Binary `@rpath/libX.0.dylib` ister, `LC_RPATH = @loader_path`. Arşivdeki sürüm symlink'leri (`libllama.0.dylib → libllama.0.3.0.dylib`) paketlemede sorun çıkardığından her bağımlılık **bağlantı adıyla gerçek dosya** olarak kopyalanır (`cp -L`). Pakette binary `Contents/MacOS/`, dylib'ler `Contents/Frameworks/` (`bundle.macOS.frameworks`); binary'ye `install_name_tool -add_rpath @executable_path/../Frameworks` eklenip yeniden imzalanır. Geliştirmede dylib'ler binary'nin yanındadır ve `DYLD_LIBRARY_PATH` ile de garanti edilir. Faz 0'da `tauri` uygulaması bu düzenle sidecar'ı 205 ms'de başlattı.
- Notarization: sidecar binary'si ve 10 dylib Developer ID ile imzalanmalı, hardened runtime ile uyumlu olmalı. Resmi binary'ler yalnızca ad-hoc "linker-signed" geliyor. *(v0.2: Faz 0'da Developer ID olmadığı için denenmedi; Faz 5'in ilk işi.)*
- Finder'da göster: `open -R`. Çöp kutusu: `trash` crate.

### Windows

- Uzun yol desteği: `\\?\` öneki; 260 karakter sınırı Downloads'ta bile aşılabiliyor.
- İzleme: `ReadDirectoryChangesW` buffer taşmasında (çok fazla olay) tam yeniden tarama tetiklenir.
- Sidecar: Vulkan build (çoğu iGPU'da çalışır) + CPU fallback; başlangıçta Vulkan yoksa otomatik CPU'ya düş. *(v0.2)* Vulkan zip **35 MB sıkıştırılmış** (CPU-only 18 MB): H5'teki 25 MB kurulum hedefi Windows'ta tutmaz → hedef 60 MB'a revize edildi; alternatif, sidecar'ı da modeller gibi ilk açılışta indirmek (installer ~10 MB kalır, offline kurumsal paket ayrı). Karar Faz 5'te ölçümle.
- WebView2 çoğu Windows 10/11'de var; yoksa bootstrapper installer'a gömülür.
- Defender/SmartScreen için EV veya standart kod imzalama sertifikası şart; aksi halde ilk indirmede uyarı.
- `İ/ı` dosya adları NTFS'te sorunsuz ama case-insensitive karşılaştırma Türkçe locale'de tuzaklı → tüm karşılaştırmalar NFC + kendi lowercase fonksiyonumuz.

### Linux

- AppImage + `.deb`; Flatpak v1.1. Vulkan tarball 34 MB sıkıştırılmış (CPU-only 17 MB); Windows ile aynı paketleme kararı *(v0.2)*.
- inotify watch limiti (`fs.inotify.max_user_watches`) düşükse uyarı ver ve polling'e düş.
- Çöp kutusu: XDG trash spec (`trash` crate destekler).
- WebKitGTK sürüm farkları: en düşük hedef Ubuntu 22.04.

---

## 13. Performans ve kaynak bütçesi

| Metrik | Hedef | Ölçüm yöntemi |
|---|---|---|
| Kurulum paketi | macOS ≤ 25 MB (sidecar 11 MB sıkıştırılmış dahil); Windows/Linux ≤ 60 MB veya sidecar ilk açılışta iner *(v0.2)* | CI artefakt boyutu |
| Model indirme | Lite ~1,6 GB · Ultralite ~870 MB *(v0.2)* | SHA-256 doğrulamalı, tek yazıcı |
| Boşta anonim bellek (sidecar durmuş) | ≤ 300 MB | 10 dk hareketsizlik sonrası; `footprint` / Private Bytes *(v0.2)* |
| Model yükleme | sıcak: embedding 0,5 sn, 2B 1,7 sn; ilk kurulum soğuk 13-14 sn *(v0.2, Faz 0)* | ilk istek gecikmesi |
| Aktif anonim bellek (Lite, indeksleme) | ≤ 2 GB — Faz 0: router 120 MB + embedding 630 MB (ubatch 512) + 2B 360 MB ≈ 1,1 GB; ağırlıklar (1,6 GB) mmap *(v0.2)* | 10k dosya indekslenirken tepe |
| Metadata taraması | 10k dosya < 5 sn, 100k < 60 sn | SSD, soğuk |
| İçerik + embedding | 10k dosya < 10 dk (M-serisi), < 30 dk (CPU) — Faz 0: çıkarma 4 paralelde 120 ms/dosya (pdf-extract ile; PDFium daha hızlı), embedding 90 belge/sn, LLM etiket 1,2 sn × dosyaların ~%45'i *(v0.2)* | — |
| Arama gecikmesi | p95 < 300 ms @100k dosya (sorgu embed'i 7 ms sıcak) | Yazarken |
| Küme önerisi | 1.000 dosyalık klasör < 20 sn — Faz 0: 200 dosya, 10 küme, isimlendirme dahil 8,7 sn (2B) *(v0.2)* | HDBSCAN + 10-15 LLM çağrısı |
| CPU pil modunda | ≤ %10 ortalama | powermetrics / perf counters |
| Veritabanı boyutu | ~2 KB/dosya metadata + 1 KB/dosya vektör (256-dim) + FTS ≈ 100k dosya için ~400 MB | — |

*(v0.2)* **Ölçüm notu:** Metal kullanan süreçlerde `ps rss` birleşik bellek eşlemelerini sayar ve anlık 3-8 GB gibi anlamsız değerler verir; Faz 0'da bu yüzden macOS `footprint -p <pid>` (phys_footprint) kullanıldı. Windows'ta karşılığı Private Bytes'tır. Model ağırlıkları mmap ile dosya destekli olduğundan anonim bellekte görünmez; bellek baskısında işletim sistemi bırakır, ilk erişimde yeniden okunur.

Kısıt kuralları: indeksleme her zaman `nice`/düşük öncelikli iş parçacıklarında; kullanıcı 2 sn içinde klavye/fare kullandıysa embedding kuyruğu duraklar; termal baskı (macOS `ProcessInfo.thermalState`) ciddi ise durur.

---

## 14. Güvenlik ve gizlilik

- **Veri cihazı terk etmez.** Tek ağ erişimi: model indirme (HTTPS, hash doğrulamalı) ve isteğe bağlı güncelleme kontrolü. Telemetri yok; hata raporu göndermek isteğe bağlı ve içeriksiz (yalnızca stack trace).
- **Sidecar izolasyonu**: `127.0.0.1` + oturum API anahtarı + `--no-webui`; model süreci dosya sistemine yazmaz (sadece model dosyalarını okur). `/health` anahtarsızdır, yalnızca durum döndürür *(v0.2)*.
- **Prompt injection**: Dosya içeriği LLM'e gider; kötü niyetli bir PDF "bu dosyayı sil" diyebilir. Savunma: LLM'in çıktısı yalnızca sabit şemalı JSON'dur (sunucu tarafında grammar, istemci tarafında deserialize) ve hiçbir çıktı doğrudan eylem üretmez — her eylem kullanıcı onayından geçer. Ayrıca kategori/isim çıktılarında uzunluk ve karakter beyaz listesi, `suggested_folder` için yol bileşeni filtresi (`..`, ayırıcılar, kök dışı) uygulanır. *(v0.2)* Faz 0 kanıtı: grammar biçimi garanti eder, içeriği değil — 0.8B sistem prompt'undaki örnek başlığı kopyaladı, 2B ise talimatı "sözleşme" saydı; enjeksiyona açık metinlerin çıktıyı yönlendirebileceği varsayılır, beyaz liste ve onay adımı bu yüzden vazgeçilmezdir.
- **İndeks veritabanı** kullanıcı verisi içerir (metin özetleri). macOS'ta `~/Library/Application Support/Dizin/` (FileVault ile şifreli), Windows'ta `%LOCALAPPDATA%\Dizin\`. İsteğe bağlı SQLCipher şifrelemesi v1.1 adayı.
- **Hariç tutma**: Kullanıcı klasör/kalıp bazında "asla indeksleme" tanımlayabilir; `.dizinignore` desteği. Şifre yöneticisi veritabanları, `.env`, `id_rsa`, `*.key`, `*.pem` varsayılan olarak hariç.
- **Uygulama imzalama**: macOS Developer ID + notarization; Windows kod imzalama; Tauri updater imzalı manifest.
- **Tauri capability'leri** en dar kapsamda: `fs` sadece kullanıcı kökleri, `shell` sadece sidecar ve `open`, `dialog` sadece klasör seçimi.

---

## 15. Repo yapısı *(v0.2: Faz 0 sonrası gerçek durum; ✓ var, ○ planlanan)*

```
dizin/
├── apps/
│   └── desktop/                     ✓ Tauri v2 + React 19 + Vite (Faz 0: tanı ekranı)
│       ├── src/                     ✓ App.tsx (Ortam + AI katmanı kartları); ○ app/, components/, stores/, i18n/
│       ├── src-tauri/
│       │   ├── src/lib.rs           ✓ app_info, ai_doctor komutları; DIZIN_AUTODOCTOR=1 ile etkileşimsiz doğrulama
│       │   ├── binaries/            ✓ llama-server-<triple> + 10 dylib (git'te yok; fetch-llama-server.sh doldurur)
│       │   ├── capabilities/        ✓ en dar kapsam
│       │   └── tauri.conf.json      ✓ externalBin + macOS frameworks (dylib listesi)
│       └── package.json
├── crates/
│   ├── dizin-core/                  ✓ Category (19 sınıf) + kural motoru, Profile (Klasik/Ultralite/Lite/Plus), paths, text (NFC, tr_lowercase, tr_fold, sanitize)
│   ├── dizin-models/                ✓ manifest.json (gömülü), SHA-256 doğrulama, Sidecar (presets.ini üretimi, spawn, /health, SIGTERM), host_triple
│   ├── dizin-ai/                    ✓ AiClient (embed prefix'leri, MRL kesme, json_schema chat, "too large" yeniden deneme), tasks (label, name_cluster; parse_query bayrak arkasında)
│   ├── dizin-extract/               ✓ Faz 0 sürümü: pdf-extract, docx/pptx (zip+quick-xml), xlsx (calamine), metin, EXIF; panik yakalama + 10 sn zaman aşımı  → Faz 1: PDFium
│   ├── dizin-cli/                   ✓ `dizin doctor | sample | bench` (Faz 0 kalite testi ve raporu)
│   ├── dizin-index/                 ○ SQLite şema, migration'lar, FTS5 external content, sqlite-vec
│   ├── dizin-scan/                  ○ jwalk tarama, .dizinignore, notify watcher
│   ├── dizin-cluster/               ○ HDBSCAN (Faz 0: k-means++ dizin-cli içinde)
│   ├── dizin-search/                ○ ağırlıklı RRF, kural tabanlı NL filtre ayrıştırıcı
│   └── dizin-actions/               ○ plan/apply/undo, trash, çakışma çözümü
├── models/
│   └── manifest.json                ✓ llama.cpp b-etiketi + platform asset adları; model id, URL, sha256, boyut, profil, preset ekleri
├── fixtures/
│   └── faz0-queries.json            ✓ 44 Türkçe sorgu (26 dosya adına yakın, 18 paraphrase) + beklenen dosya alt dizeleri
├── scripts/
│   └── fetch-llama-server.sh        ✓ manifest'teki etiketten indir, dylib'leri bağlantı adıyla kopyala, rpath ekle, ad-hoc imzala
├── docs/
│   ├── spec/                        ✓ bu döküman (v0.2) + v0.1
│   ├── adr/                         ✓ 0001 Tauri vs Electron · 0002 sidecar vs in-process (+ 0.8B vs 2B kararı)
│   └── faz0/                        ✓ README (sonuçlar), STATUS (devam noktası); report-*.md/json ve sample-*.txt git dışı (kişisel dosya adları)
├── .github/workflows/               ○ ci.yml, release.yml
└── CLAUDE.md                        ✓ proje kuralları
```

Crate'lerin Tauri'den bağımsız olması bilinçli: `dizin-*` crate'leri bir CLI (`dizin index ~/Downloads`, `dizin search "..."`) ile de çalıştırılabilir. Bu, pipeline'ı UI olmadan test etmeyi ve benchmark'lamayı kolaylaştırır; CLI ayrıca ilk haftalarda geliştirme aracı olarak kullanılır. *(v0.2: Faz 0 tamamen CLI ile koştu; `dizin bench` fixture'ı Faz 2'de arama ağırlıklarını ayarlamak için regresyon testi olarak kalır.)*

---

## 16. Yol haritası

Tek geliştirici + Claude Code varsayımıyla, haftalık dilimler. Her fazın sonunda çalışan, gösterilebilir bir şey olması hedeflenir.

### Faz 0 — Doğrulama ✓ (tamamlandı, 2 Eylül 2026 — 1 gün) *(v0.2)*
Yapılanlar: Tauri v2 iskeleti; `llama-server` router modunda sidecar, `/v1/embeddings` + `/v1/chat/completions` (macOS arm64; Windows/Linux **denenmedi**); `dizin-core/models/ai/extract/cli` crate'leri, 11 birim testi; 200 dosyalık gerçek Downloads'ta 44 sorguluk Türkçe kalite testi, 0.8B ve 2B ile beş koşu; `footprint` ile bellek ölçümü; Tauri uygulamasında uçtan uca doctor.
Çıktı: `docs/adr/0002`, `docs/faz0/README.md`, bu döküman (v0.2). **Karar: Lite = 2B** (§6.1). Yan bulgular: LLM sorgu ayrıştırma çıkarıldı, ubatch/alıntı bütçesi, taksonomi, NFD, FTS5 şeması, PDFium, paket boyutu — hepsi Değişiklik günlüğünde.

### Faz 1 — Çekirdek indeks + CLI (2 hafta)
`dizin-index` (WAL, migration'lar, FTS5 **external content + `*_fold` sütunları**, sqlite-vec), `dizin-scan` (jwalk, `.dizinignore`, notify), `dizin-extract`'te **PDFium'a geçiş** ve NFC'nin dosya sistemi sınırında uygulanması. `dizin index <klasör>` ve `dizin search <sorgu>` CLI komutları; FTS5 arama ı katlamasıyla çalışıyor. Watcher ile canlı güncelleme. Fixture klasörleri (NFD adlar, bozuk PDF'ler dahil) ve testler. *(v0.2)*
Çıktı: 10k dosyada metadata < 5 sn, FTS arama çalışıyor, AI yok.

### Faz 2 — AI katmanı (2 hafta)
`dizin-models`'a indirme UI'ı ve profil seçimi (sidecar/doğrulama Faz 0'da hazır), `dizin-ai`'ye iki parçalı embedding ortalaması ve Ultralite şablon adı (istemci, label, name Faz 0'da hazır; parse çıkarıldı). Embedding kuyruğu (ubatch 512, ≤ 16 belge/istek) ve sqlite-vec entegrasyonu. Hibrit arama: ağırlıklı RRF + **kural tabanlı NL filtre ayrıştırıcı** (§9.2); ağırlıklar `fixtures/faz0-queries.json` ile ayarlanır. Kural motoru + LLM etiketleme (19 sınıf).
Çıktı: `dizin search "geçen ay fatura pdf"` doğru sonuç veriyor; etiketler DB'de. *(v0.2: Faz 0 sayesinde bu fazın yaklaşık yarısı bitti; kalan süre 1-1,5 hafta.)*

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

**Toplam v1.0: ~12-13 hafta** *(v0.2: Faz 0 bir günde bitti ve Faz 2'nin bir kısmını kapsadı)*. Kalite kararı verildi; zaman çizelgesini artık en çok Faz 5'teki Windows/Linux doğrulaması (CPU gecikmesi, Vulkan, notarization) etkiler.

---

## 17. Riskler ve azaltma

| Risk | Olasılık | Etki | Azaltma |
|---|---|---|---|
| ~~0.8B model Türkçe küme adlarında yetersiz kalır~~ **Gerçekleşti ve çözüldü** *(v0.2)*: Faz 0'da 0.8B küme adı 4-5/10, 2B 8/10 → Lite = 2B, paket 1,6 GB. | — | — | Kalan alt risk: kategori isabeti iki modelde de ≈%60; darboğaz taksonomi (genişletildi, §6.4a). Yedek: kategori için EmbeddingGemma üstüne logistic regression (Faz 4'te değerlendir). |
| Windows'ta GPU yok/eski sürücü → CPU embedding ve 2B etiketleme yavaş *(v0.2: 2B ile risk büyüdü, ölçülmedi)* | Orta | Orta | 300M model CPU'da ~10 belge/sn yeterli; 2B etiket CPU'da tahmini 3-4 sn, arka planda ve dosyaların ~%45'i için. Kuyruk arka planda, arama metadata/FTS ile hemen çalışır. Çok yavaşsa profil otomatik Ultralite'a düşer. Faz 5'te 8 GB Windows'ta ölçülür. |
| `sqlite-vec` Rust crate'inin güncel `rusqlite` ile auto-extension kaydı uyumsuz (bilinen issue #206) | Yüksek | Düşük | `register_auto_extension` ile manuel kayıt; olmazsa vektörleri BLOB olarak tutup Rust'ta SIMD brute-force cosine (100k×256 için < 30 ms) — zaten v1 ölçeğinde yeterli. LanceDB (Rust, embedded) alternatif. |
| llama-server router modu bir sürümde kırılır / preset bayrakları değişir | Düşük | Düşük | Sidecar binary sürümü sabitlenir (pinned release); yedek: iki bağımsız sidecar, istemci arayüzü aynı. |
| macOS notarization sidecar binary'de takılır | Orta | Orta | Sidecar'ı kendi sertifikamızla yeniden imzala, hardened runtime + `com.apple.security.cs.allow-jit` gerekirse. Faz 0'da denenir. |
| Yanlış taşıma → kullanıcı güven kaybı | Düşük | Çok yüksek | Onay + önizleme + tam geri alma + kaynak kod/`.git`/`.app` hariç tutma + kök dışına taşımama. Beta'da "sadece öner, uygulama" modu varsayılan. |
| Büyük klasörlerde (500k+ dosya) indeks ve RAM şişer | Düşük | Orta | v1 hedefi 100k; üstünde uyarı. Vektör 256-dim ile sınırlı. Kısmi indeks (sadece seçili kökler). |
| Türkçe karakter/NFD/case sorunları arama isabetini düşürür *(v0.2: gerçek — Downloads'ta 118/3.029 NFD ad, Faz 0'da eşleşme kaçırdı)* | Yüksek | Orta | Normalize katmanı `dizin_core::text` (NFC + ı katlama) ilk günden var; fixture testleri (İ/ı/ş/ğ/ü, NFD adlar) Faz 1'de dosya sistemi sınırında. |
| Model lisansı (Gemma Terms) ticari dağıtımda soru işareti | Düşük | Orta | Gemma Terms ticari kullanıma açık, ama "prohibited use" ekini ürün metnine referansla. Yedek: `multilingual-e5-small` (MIT) veya `bge-m3` (MIT, 568M). |
| Tauri WebView farklılıkları (WebKitGTK/WebView2) UI hatası | Orta | Düşük | Playwright ile 3 OS smoke test; basit CSS, egzotik API yok. |
| *(v0.2)* Embedding örneğinin belleği batch ile büyür; ubatch/alıntı ayarı yanlışlıkla artırılırsa H5 bozulur | Orta | Orta | ubatch 512 + alıntı 600 karakter manifest'te sabit; `dizin bench` RSS/footprint satırı CI'da eşikle kontrol edilir. |
| *(v0.2)* Uzun/karmaşık belgede 600 karakterlik alıntı anlamı kaçırır | Orta | Düşük | İki parçalı ortalama (§6.5, Faz 2); ad + klasör + başlık zaten girdide. Faz 0'da 44/44 kaçırmadı. |
| *(v0.2)* PDFium dağıtımı: platform başına ~5 MB kütüphane, imzalama ve dylib yolu | Orta | Düşük | Sidecar ile aynı reçete (Frameworks + rpath); `pdfium-render` statik bağlama seçeneği değerlendirilir. |
| *(v0.2)* Sidecar boyutu (Windows/Linux Vulkan 35 MB) kurulum paketini şişirir | Yüksek | Düşük | H5 platforma göre revize; alternatif sidecar'ı ilk açılışta indirmek (Faz 5 kararı). |
| *(v0.2)* LLM, prompt'taki örnekleri veya dosya içindeki yönergeleri çıktıya taşır | Orta | Orta | Örnek başlık vermeyen prompt, beyaz liste, dosya adı geri dönüşü, onay adımı; Faz 0'da gözlendi ve kapatıldı. |

---

## 18. Açık sorular

1. **Ürün adı ve marka.** "Dizin" Türkçe pazarda anlamlı, globalde değil. Global ad + Türkçe alt başlık?
2. ~~**Lite profil için 0.8B mi 2B mi?**~~ **Yanıtlandı (v0.2): 2B.** "modeller ≤ 1 GB" hedefi 1,6 GB'a revize edildi; 0.8B Ultralite'ta.
3. **Dağıtım modeli.** Tek seferlik lisans (Gumroad/Paddle/LemonSqueezy), freemium (Klasik ücretsiz, AI ücretli) veya açık kaynak çekirdek + ücretli uygulama? Bu, telemetri ve lisans doğrulama gereksinimlerini etkiler.
4. **Kümelemede zaman boyutu.** Konu × zaman iki boyutlu öneri mi, yoksa yalnızca konu ve zamanı ikincil bölme olarak mı?
5. **Görsel içerik v1'de ne kadar?** OCR olmadan ekran görüntüleri sadece "ekran görüntüsü" kümesine düşer; kullanıcı beklentisi bunun ötesindeyse OCR v1'e çekilmeli (macOS'ta Vision ile ucuz, Windows'ta Windows.Media.Ocr ile ucuz; Linux'ta tesseract ağır).
6. **Otomatik kural öğrenme.** Kullanıcı bir öneriyi düzelttiğinde ("bunlar fatura değil dekont") bu, kalıcı bir kurala mı dönüşmeli? v1.1 için güçlü aday, ama UI'da nasıl gösterileceği düşünülmeli.
7. *(v0.2)* **Sidecar ilk açılışta mı insin?** Windows/Linux Vulkan sidecar 35 MB; installer'a gömmek H5'i zorluyor, indirmek "tek tıkla kur"u bir adım uzatıyor. Kurumsal offline paket her iki durumda ayrı.
8. *(v0.2)* **Taksonomi kullanıcı tarafından genişletilebilir mi?** 19 sınıf bile hukuk/muhasebe gibi alanlarda kaba kalıyor; kullanıcı etiketleri (`labels.source = user`) ile hibrit mi, yoksa sabit sınıf + serbest etiket mi?
9. *(v0.2)* **Plus profilinde 2B mi Gemma 4 E2B mi?** 16 GB+ makinelerde 3,1 GB'lık E2B küme adı ve başlıkta ne kadar fark yaratır? Faz 4'te aynı fixture ile ölçülür.
10. *(v0.2)* **Windows CPU'da 2B kabul edilebilir mi?** Ölçülmedi; kabul sınırı (ör. etiket ≤ 5 sn) ve otomatik Ultralite'a düşme eşiği Faz 5'te belirlenir.

---

## 19. Kaynaklar

Model ve araç sürümleri 2 Eylül 2026 itibarıyla doğrulanmıştır (Hugging Face API, crates.io, GitHub releases; llama.cpp b10763).

*(v0.2)* Faz 0 kaynakları: `docs/faz0/README.md` (sonuçlar, tablolar, bulgular) · `docs/faz0/report-*.md` (ham raporlar, git dışı) · `docs/adr/0002-sidecar-vs-inprocess.md` · `fixtures/faz0-queries.json` · `crates/dizin-cli/src/bench.rs` (ölçüm yöntemi).

- EmbeddingGemma model sayfası ve özellikleri — https://ai.google.dev/gemma/docs/embeddinggemma
- EmbeddingGemma resmi GGUF (Q8_0, 334 MB, `llama-server --embeddings`) — https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF
- Qwen3.5 küçük model serisi (0.8B/2B/4B/9B, Mart 2026, Apache 2.0) — https://artificialanalysis.ai/articles/qwen3-5-small-models
- Qwen3.5-0.8B GGUF boyutları (Q4_K_M 533 MB) — https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF
- Qwen3.5-2B GGUF boyutları (Q4_K_M 1.28 GB) — https://huggingface.co/unsloth/Qwen3.5-2B-GGUF
- Qwen3.5 yerel çalıştırma rehberi (düşünme modu, örnekleme ayarları) — https://unsloth.ai/docs/models/qwen3.5
- Gemma 4 E2B-it (Temmuz 2026, 2.3B efektif) — https://huggingface.co/google/gemma-4-E2B-it · GGUF: https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF
- Hafif model karşılaştırmaları — https://www.premai.io/blog/best-lightweight-language-models-worth-running/ · https://www.promptquorum.com/local-llms/small-local-llm-models
- llama-server router modu / model yönetimi (`--models-preset`, `--models-max`, preset `version = 1` biçimi, öncelik kuralları) — https://huggingface.co/blog/ggml-org/model-management-in-llamacpp · https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md ("Model presets", "Router mode")
- llama.cpp b-etiketli release'ler ve platform asset adları (`llama-<tag>-bin-macos-arm64.tar.gz`, `-win-vulkan-x64.zip`, `-ubuntu-vulkan-x64.tar.gz`) — https://github.com/ggml-org/llama.cpp/releases · *(v0.2: `releases/latest` binary içermeyen etiket döndürüyor)*
- macOS fiziksel bellek ölçümü: `footprint(1)` (Xcode Command Line Tools) — `ps rss` Metal süreçlerinde yanıltıcı *(v0.2)*
- EmbeddingGemma prompt biçimleri (`task: search result | query:` / `title: … | text: …`) — https://ai.google.dev/gemma/docs/embeddinggemma/model_card
- Tauri ekosistem sürümleri (2.11.x, plugin sürümleri) — https://v2.tauri.app/release/
- Tauri v2 sidecar deneyimleri — https://dev.to/chenxxpro/bundling-a-cli-binary-as-a-tauri-v2-sidecar-lessons-from-building-a-desktop-app-5po
- `llama-cpp-2` crate (in-process alternatif) — https://docs.rs/crate/llama-cpp-2/latest
- `sqlite-vec` crate ve rusqlite uyumluluk issue'su — https://docs.rs/crate/sqlite-vec/latest · https://github.com/asg017/sqlite-vec/issues/206
- `rusqlite` 0.38 — https://docs.rs/crate/rusqlite/latest
- `notify` 8.x (FSEvents / ReadDirectoryChangesW / inotify) — https://docs.rs/crate/notify/latest
- `ort` (ONNX Runtime Rust; embedding için alternatif runtime) — https://docs.rs/crate/ort/latest
- LanceDB Rust (vektör DB alternatifi) — https://docs.rs/crate/lancedb/latest
- Açık kaynak embedding modelleri genel bakış — https://www.bentoml.com/blog/a-guide-to-open-source-embedding-models
