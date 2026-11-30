<p align="center">
  <img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="96" alt="Dizin simgesi">
</p>

<h1 align="center">Dizin</h1>

<p align="center">
  Dosyalarınızın içinde ne olduğunu anlayan ve tamamen kendi bilgisayarınızda çalışan dosya yöneticisi.
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Türkçe</b>
</p>

<p align="center">
  <a href="https://github.com/Muharrem-Can/dizin-releases/releases/latest"><img alt="Son sürüm" src="https://img.shields.io/github/v/release/Muharrem-Can/dizin-releases?label=s%C3%BCr%C3%BCm"></a>
  <img alt="Platform" src="https://img.shields.io/badge/macOS-12%2B%20·%20Apple%20Silicon-black">
  <img alt="Teknoloji" src="https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React-orange">
  <img alt="Yapay zekâ" src="https://img.shields.io/badge/AI-%25100%20cihaz%20%C3%BCzerinde-6b4dff">
  <img alt="Lisans" src="https://img.shields.io/badge/lisans-Apache--2.0-blue">
</p>

![Dizin arama ekranı](docs/screenshots/search.png)

Dizin, seçtiğiniz klasörleri indeksler, belgelerin ve görsellerin içindeki metni okur; dosyalarınızı gündelik dille bulmanızı, etiketlemenizi, onlara soru sormanızı ve düzenlemenizi sağlar. Bütün hesap, yaklaşık 1,6 GB'lık küçük bir model paketiyle yerelde yapılır. Hiçbir dosya, sorgu ya da yanıt cihazdan çıkmaz.

## İçindekiler

- [Ne yapar](#ne-yapar)
- [Kurulum](#kurulum)
- [Nasıl çalışır](#nasıl-çalışır)
- [AI profilleri ve modeller](#ai-profilleri-ve-modeller)
- [Gizlilik ve güvenlik](#gizlilik-ve-güvenlik)
- [Ölçülen performans](#ölçülen-performans)
- [Geliştirme](#geliştirme)
- [Depo yapısı](#depo-yapısı)
- [Durum ve yol haritası](#durum-ve-yol-haritası)
- [Katkı](#katkı)
- [Lisans](#lisans)

## Ne yapar

**Ada göre değil, anlama göre arama.** `geçen ay fatura pdf` yazın; Dizin zaman, tür ve kategori sözcüklerini kaldırılabilir filtre çiplerine çevirir, kalanını hibrit aramayla sıralar: tam metin (SQLite FTS5) ile vektör benzerliği, ağırlıklı Reciprocal Rank Fusion ile birleştirilir. Türkçe ekler hem indeks hem sorgu tarafında işlenir; ı/İ ayrımı ve `dünkü`, `2025 haziranındaki` gibi çekimli tarihler de tanınır.

**Gerekçesiyle otomatik etiket.** Her dosya 19 kategoriden birini alır: Fatura ve Dekontlar, Sözleşmeler, Dilekçe ve Yazışmalar, Ekran Görüntüleri, Kaynak Kod gibi. Kural motoru ad, tür ve yoldan çıkarabildiğini etiketler. Yerel dil modeline yalnızca geri kalan belgeler gider. Her AI etiketi güven oranını ve neden seçildiğini gösterir; istediğiniz zaman kendiniz değiştirebilirsiniz.

**Dosyalarınızla sohbet.** Soru sorun; yanıt akarak gelir ve önizlemede açılan numaralı kaynaklara dayanır. Dizin tek bir dosyayı özetleyebilir, uzun PDF'leri bölüm bölüm okuyabilir ve sohbet geçmişini kalıcı tutar.

**Hesap gerektiren sorular.** "Haziran faturalarının toplamı ne?" sorusu modele bırakılmaz. Dizin niyeti saptar (toplam, sayı, liste, en büyük, en küçük), her belgeden satıcı, tarih, tutar ve para birimini bir kez çıkarıp önbelleğe alır, hesabı Rust tarafında yapar.

**Görsellerin içindeki yazı.** macOS'ta küçük bir Apple Vision yardımcısı ekran görüntülerinde, taramalarda ve fotoğraflarda OCR çalıştırır; böylece içlerindeki metin aranabilir, gömülebilir ve etiketlenebilir olur.

**Geri alınabilir düzenleme.** Dizin benzer dosyaları kümeler (HDBSCAN), modelden yalnızca klasör adı ve gerekçe ister, size bir taşıma planı gösterir. Siz onaylamadan hiçbir şey olmaz ve uygulanan her plan geri alınabilir.

**Yinelenenler.** Birebir kopyaları ve `rapor.pdf`, `rapor (1).pdf`, `rapor_son.pdf` gibi "sürüm ailelerini" bulur.

**Telefonunuz ikinci ekran.** "Telefondan bağlan" anahtarını açın; aynı arayüz yerel ağınız üzerinden telefonun tarayıcısında açılır. Arama, önizleme, sohbet, indirme ve belge ya da fotoğraf yükleme yapabilirsiniz. Eşleşme için hem QR kodun içindeki gizli parça hem de bilgisayar ekranında beliren 6 haneli kod gerekir.

<p align="center">
  <img src="docs/screenshots/phone.png" width="260" alt="Telefonda Dizin">
</p>

**Arka planda sessiz.** Dosya izleyici indeksi güncel tutar. İndekslemeyi durdurabilir, yapay zekânın ne kadar yük bindireceğini seçebilir (düşük, dengeli, yüksek), yalnızca bilgisayar boştayken çalışmasını ya da pilde beklemesini isteyebilirsiniz. Kaynak kod varsayılan olarak indekslenmez, toplu veri klasörleri AI kuyruğuna girmez; hariç tutma listesi sizin elinizdedir.

Arayüz Türkçe ve İngilizce, açık ve koyu temayla kullanılabilir.

## Kurulum

Dizin şu anda **macOS 12 ve üzeri, Apple Silicon** için yayımlanıyor.

1. Son `.dmg` dosyasını [dizin-releases](https://github.com/Muharrem-Can/dizin-releases/releases/latest) sayfasından indirin.
2. Dizin'i Uygulamalar klasörüne sürükleyip açın. Uygulama Developer ID ile imzalı ve Apple tarafından onaylıdır (notarized).
3. İndekslenecek klasörleri seçin. İlk açılışta Dizin AI modellerini indirmeyi önerir (varsayılan profilde yaklaşık 1,6 GB); indirme SHA-256 ile doğrulanır.

Güncellemeler açılışta denetlenir ve Ayarlar'dan tek tıkla kurulur.

Klavye kısayolları:

| Kısayol | İşlev |
|---|---|
| `⌘K` | Aramaya odaklan |
| `⌘1` … `⌘7` | Arama, Klasörler, Ayarlar, Düzenle, Yinelenenler, Geri al, Sohbet |
| `↑` `↓` | Seçimi taşı |
| `↩` / `⌘↩` | Dosyayı aç / Finder'da göster |
| `Esc` | Sorguyu temizle ya da önizlemeyi kapat |

## Nasıl çalışır

```mermaid
flowchart LR
  subgraph App["Dizin.app (Tauri v2)"]
    UI["React arayüz"]
    CMD["Tauri komutları"]
    IDX["Arka plan indeksleyici"]
    REM["Telefon servisi (axum, isteğe bağlı)"]
  end
  subgraph Core["Rust crate'leri (dizin-*)"]
    SCAN["tarama + izleme"]
    EXT["çıkarma: PDFium, Office, metin, OCR"]
    DB[("SQLite: FTS5 + sqlite-vec + iş kuyruğu")]
    SEARCH["hibrit arama (RRF)"]
    ACT["eylemler: planla, uygula, geri al"]
  end
  LLM["llama-server sidecar<br/>yalnızca 127.0.0.1"]
  PHONE["Telefon tarayıcısı"]

  UI <--> CMD
  CMD --> SEARCH --> DB
  IDX --> SCAN --> EXT --> DB
  IDX -- "embedding, etiket" --> LLM
  CMD -- "sohbet, küme adları" --> LLM
  CMD --> ACT
  PHONE <-- "yerel ağ, cihaz anahtarı" --> REM --> CMD
```

1. **Tarama.** Seçilen kökler paralel gezilir; `.dizinignore`, varsayılan hariç tutmalar ve güvenlik kuralları uygulanır.
2. **Çıkarma.** PDF (PDFium), DOCX, PPTX, XLSX/ODS, düz metin türleri ve görsellerden (OCR) metin alınır; zaman aşımı ve panik yalıtımı vardır.
3. **İndeks.** Metadata ve metin SQLite'a (WAL) ve FTS5 indeksine yazılır. Bu aşama hiç AI gerektirmez.
4. **Anlama.** İş kuyruğu, embedding (EmbeddingGemma) ve etiket (Qwen3.5) işlerini router modundaki yerel `llama-server` sidecar'ına verir. Sidecar beş dakika boşta kalınca kapanır.
5. **Yanıt.** Arama, FTS ve vektör sonuçlarını birleştirir. Sohbet önce kaynakları bulur, sonra modelden yalnızca onlara dayanarak yanıt ister.

Çekirdek, arayüz çatısından bağımsız crate'lerde durur. Masaüstü uygulaması bunların üstünde ince bir katmandır; `dizin` komut satırı aracı da aynı işlem hattını arayüzsüz çalıştırır.

## AI profilleri ve modeller

Profil, kurulu belleğe göre otomatik seçilir ve Ayarlar'dan değiştirilebilir.

| Profil | Bellek | Embedding | Dil modeli | İndirme |
|---|---|---|---|---|
| Klasik | fark etmez | yok | yok | 0 |
| Ultralite | 6 GB+ | EmbeddingGemma-300M, 256 boyut | Qwen3.5-0.8B (Q4_K_M) | ~0,9 GB |
| Lite | 8 GB+ | EmbeddingGemma-300M, 256 boyut | Qwen3.5-2B (Q4_K_M) | ~1,6 GB |
| Plus | 16 GB+ | EmbeddingGemma-300M, 768 boyut | Qwen3.5-2B (Q4_K_M) | ~1,6 GB |

Klasik mod aynı zamanda güvenli iniştir: modeller ya da sidecar yoksa metadata ve tam metin arama çalışmaya devam eder, hata verilmez. Model ve sidecar sürümlerinin tek kaynağı [`models/manifest.json`](models/manifest.json) dosyasıdır.

## Gizlilik ve güvenlik

- **Tasarım gereği yerel.** İndeksleme, embedding, etiketleme, sohbet ve OCR cihazda çalışır. Telemetri ve hesap yoktur.
- **Ağ yalnızca şunlar için kullanılır:** modellerin ve yardımcı ikili dosyaların indirilmesi (Hugging Face, GitHub) ve uygulama güncellemesinin denetlenmesi (GitHub Releases).
- **Model dosya sistemine dokunmaz.** Yalnızca şema doğrulamalı JSON üretir. Taşıma ve yeniden adlandırma, sizin onayınızla ve geri alma günlüğüyle, ayrı bir eylem katmanından geçer.
- **Sidecar yalnızca `127.0.0.1` adresini dinler**; oturum başına API anahtarı kullanır, web arayüzü kapalıdır.
- **Gizli bilgiler indekse girmez.** Bulut servis hesabı anahtarları ve jeton içeren dosyalar atlanır; silinen dosyaların içeriği veritabanından temizlenir.
- **Telefon erişimi varsayılan olarak kapalıdır** ve yerel ağla sınırlıdır. Eşleşme QR'daki gizli parçayı ve 6 haneli kodu ister (2 dakika, 5 deneme). Her cihaz kendi iptal edilebilir anahtarını alır, dosya erişimi indekslenen köklerle sınırlıdır ve yıkıcı komutlar uzaktan çalışmaz.

## Ölçülen performans

Ölçümler 24 GB bellekli MacBook Pro M4 Pro üzerinde yapıldı. Ayrıntılar [`docs/`](docs) altındaki faz raporlarında.

| Ölçüm | Sonuç |
|---|---|
| 128.003 dosyanın (19,7 GB) ilk taraması | 5,0 sn |
| Aynı 128 bin dosyada metin çıkarma | 91 sn |
| Tam metin arama, 128 bin dosya | p95 26 ms |
| Hibrit arama kalitesi, 2.871 gerçek dosyada 44 Türkçe sorgu | hit@5 44/44, hit@1 42/44 |
| Sorgu embedding'i | 22 ms |
| Gerçek bir İndirilenler klasöründe yalnızca kuralla etiketlenen dosyalar | %81 |
| LLM etiketi, Qwen3.5-2B, 2 paralel | dosya başına 757 ms |
| Kaynaklı sohbet yanıtı | 1,4 sn |
| Isınmadan sonra görsel başına OCR | 0,3 ile 1 sn |
| 256 boyutlu 4.000 vektörde HDBSCAN | 175 ms |

## Geliştirme

Gerekenler: Rust (stable), Node.js ve pnpm; macOS'ta OCR yardımcısı için Xcode komut satırı araçları.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
scripts/fetch-llama-server.sh          # sidecar ikili dosyası ve kütüphaneleri
scripts/fetch-pdfium.sh                # PDFium kütüphanesi
pnpm --dir apps/desktop install

scripts/dev.sh app                     # masaüstü uygulaması, depo içi model ve ikili dosyalarla
scripts/dev.sh autotest <klasör>       # arayüzsüz uçtan uca doğrulama
pnpm --dir apps/desktop dev            # yalnızca arayüz, tarayıcıda sahte veriyle

cargo test --workspace --exclude dizin-desktop
cargo clippy --workspace --exclude dizin-desktop --all-targets
```

Komut satırı aracı aynı işlem hattını kullanır:

```bash
export DIZIN_BIN_DIR="$PWD/apps/desktop/src-tauri/binaries"
export DIZIN_MODELS_DIR="$PWD/models/cache"

cargo run --release -p dizin-cli -- models download --profile lite
cargo run --release -p dizin-cli -- index ~/Downloads --ai --profile lite
cargo run --release -p dizin-cli -- search "geçen ay fatura pdf"
cargo run --release -p dizin-cli -- eval --profile lite     # örnek sorgularda hit@1 / hit@5
cargo run --release -p dizin-cli -- doctor
```

Diğer alt komutlar: `watch`, `stats`, `organize`, `dupes`, `undo`, `bench`.

İmzalı ve onaylı macOS paketi `scripts/release-macos.sh` ile üretilir. Betik bir Developer ID sertifikası, notarytool anahtarlık profili ve güncelleme imza anahtarı ister; bunların hiçbiri depoda değildir.

Katkı verenler ve kod ajanları için proje kuralları [`CLAUDE.md`](CLAUDE.md) dosyasındadır. Yorumlar ve iç belgeler Türkçe, tanımlayıcılar İngilizce yazılır.

## Depo yapısı

```
apps/desktop           Tauri v2 uygulaması: sidecar yaşam döngüsü, arka plan indeksleyici, IPC komutları,
                       telefon servisi, React + TypeScript arayüz (Tailwind v4, Zustand)
crates/dizin-core      kategoriler, kural motoru, profiller, Türkçe metin işleme, yollar
crates/dizin-scan      paralel tarayıcı, hariç tutma kuralları, dosya izleyici
crates/dizin-extract   PDFium, DOCX, PPTX, XLSX, metin, EXIF, OCR köprüsü
crates/dizin-index     SQLite şeması ve migration'lar, FTS5, sqlite-vec, iş kuyruğu
crates/dizin-search    kural tabanlı sorgu ayrıştırıcı ve ağırlıklı RRF hibrit arama
crates/dizin-models    manifest, doğrulamalı indirme, llama-server sidecar yaşam döngüsü
crates/dizin-ai        OpenAI uyumlu istemci: embedding, etiket, adlandırma, olgu çıkarma, sohbet akışı
crates/dizin-cluster   saf Rust HDBSCAN ve k-means
crates/dizin-actions   taşıma, yeniden adlandırma ve çöp için planla, uygula, geri al
crates/dizin-pipeline  CLI ve uygulamanın ortak orkestrasyon katmanı
crates/dizin-cli       `dizin` komutu
tools/dizin-ocr        Apple Vision üzerine Swift yardımcısı
models/manifest.json   model, sidecar ve PDFium sürümleri
fixtures/              44 Türkçe değerlendirme sorgusu
docs/                  teknik spec, faz raporları (faz0 - faz5), mimari karar kayıtları
```

Daha fazlası: [teknik spec](docs/spec/dizin-teknik-spec.md), [mimari kararlar](docs/adr), [değişiklik günlüğü](CHANGELOG.md).

## Durum ve yol haritası

Güncel sürüm: **0.4.0**. Arama, etiketleme, sohbet, OCR, düzenleme, yinelenenler, telefon erişimi ve otomatik güncelleme macOS'ta çalışıyor.

Sırada:

- Ev ağı dışından erişim (Tailscale) ve HTTPS seçeneği
- Windows ve Linux: derlemeler CI'da geçiyor; çalışma zamanı testi ve kod imzası açık. OCR şimdilik yalnızca macOS'ta.
- Önizlemeden tek bir belgeye doğrudan soru sorma
- Teknik spec v0.3

## Katkı

Hata bildirimleri ve değişiklik istekleri (pull request) memnuniyetle karşılanır. Değişiklik göndermeden önce yukarıdaki test ve clippy komutlarını çalıştırın; "model dosya sistemine dokunmaz" ve "AI olmadan da çalışır" gibi bozulmaması gereken proje kuralları için [`CLAUDE.md`](CLAUDE.md) dosyasını okuyun.

## Lisans

Dizin, [Apache Lisansı 2.0](LICENSE) ile yayımlanır.

llama.cpp sidecar'ı, PDFium kütüphanesi ve AI modelleri ayrıca indirilir ve kendi lisanslarına tabidir. Ayrıntı için [`NOTICE`](NOTICE) dosyasına ve [`models/manifest.json`](models/manifest.json) içindeki model sayfalarına bakın.
