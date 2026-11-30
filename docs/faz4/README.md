# Faz 4 — Düzenle ve Geri Al (3 Eylül 2026)

Spec v0.2 §16 Faz 4: `dizin-cluster` (HDBSCAN), küme isimlendirme, öneri paneli, `dizin-actions` (plan/önizleme/uygula/undo), yinelenenler. Çıktı: Downloads klasörü güvenle düzenlenebiliyor; her şey geri alınabiliyor.

## Yapılanlar (backend)

| Bileşen | Durum |
|---|---|
| `dizin-cluster` | Saf Rust HDBSCAN (core distance → Prim MST O(n) bellek → tek bağlantı → yoğunlaştırılmış ağaç → EOM kararlılık seçimi → etiket/olasılık); n > 4000'de örneklem + centroid atama; `centroid`, `representatives`, `cosine_distance`; k-means++ modülü (Faz 0 bench'i buna geçti). 4.000×256: **175 ms**, 20.000: 174 ms (örneklem). 13 test |
| `dizin-actions` | `plan_moves` / `plan_renames` / `plan_trash` → `Plan` (mkdir zinciri, `ad (2).ext` çakışma adı, kök dışı/korumalı dizin/`..` reddi, plan anı boyut+mtime), `apply` (yeniden doğrulama, `actions` günlüğü, indeks `rename_file` senkronu, farklı bölüm → kopyala+sil), `undo` (ters sıra; boş klasör silme; çöp → elle geri yükleme notu), `list_batches`. 4 test |
| `dizin-pipeline::organize` | kapsam (kök + önek, korumalı dizinler hariç, embedding'li) → HDBSCAN (`min_cluster_size = max(5, n/200)`) → **gürültü ataması** (95. yüzdelik yarıçap × 1,25, 0,05–0,35) → temsilciler (centroid'e en yakın 10) → ad: 2B `name_cluster` veya Ultralite/Klasik `template_cluster_name` → `clusters`/`cluster_members` (`proposed`) → `plan` / `apply` |
| `dizin-pipeline::dupes` | birebir (boyut grubu → tam blake3) + sürüm aileleri (KNN cosine ≥ 0,96 ∧ Jaro-Winkler ad gövdesi ≥ 0,8, birleşik bileşenler) |
| `dizin-index` | `clusters`/`cluster_members` API'si, `rename_file`, `find_by_abs_path`, `size_groups`, `get_embedding`, `ids_with_embedding` |
| CLI | `organize [--plan ids --apply]`, `dupes [--near]`, `undo [batch]` |
| Tauri | `organize_propose/plan/apply`, `clusters_list/update/set_state/remove_member`, `dupes_find/trash`, `undo_list/apply`; `organize-progress` olayı; uzun işler ayrı bağlantı + `spawn_blocking` |
| Güvenlik | **Bulgu:** Downloads'ta Firebase servis hesabı ve `gcp-key.json` dosyaları indekslenmişti → `NEVER_INDEX_FILES` genişletildi (`*firebase-adminsdk*.json`, `*service-account*.json`, `gcp-key*.json`, `*credentials*.json`, `*.p8/.jks/.keystore`, `.netrc/.npmrc/.pypirc`, `secrets.*`) ve içerik koruması eklendi: `PRIVATE KEY-----`, `"private_key"`, AWS/GitHub/Slack/OpenAI jeton kalıpları → alıntı ve başlık saklanmaz, `meta.secret = true` |

## Ölçümler (Downloads üst düzey, 2.857 embedding'li dosya, lite)

| | Sonuç |
|---|---|
| `organize` (HDBSCAN + 14 LLM adı) | **14 sn** toplam; HDBSCAN + atama 240 ms |
| Küme adları (2B) | "Gemini Generated Images", "WhatsApp Bildirimleri", "Üretim ve Müşteri Verileri", "Logo ve İkon Dosyaları", "Kira Sözleşmeleri", "e-Faturalar", "MySQL Veri Dumps", "Firebase Servis Değerlendirmeleri"… — 14'ün ≈11'i mantıklı; önerilen klasör adları daha zayıf ("Arxivler", "Belgeler/DosyaYönelik/Resimler") |
| Gürültü ("Diğer") | HDBSCAN ham %65 → yarıçap ataması ile **%41** (1.165/2.857); `min_cluster_size` 5 → 95 küme (çok), 8 → 31 |
| `dupes` | 171 birebir grup (308 MB kazanılabilir) 0,6 sn; 8 sürüm ailesi 0,5 sn (hepsi "(1)" kopyaları / küçük farklı kayıtlar) |

## Bulgular
1. **Heterojen Downloads'ta gürültü kaçınılmaz.** HDBSCAN tek başına dosyaların %65'ini "Diğer"e atıyor; yarıçap ataması %41'e indiriyor. Daha fazlası yanlış öneri riski (güven). H3 ölçütü "mantıklı küme oranı"dır, kapsama değil; UI'da "Diğer" bilgilendirici kart olarak kalır.
2. **Küme adı iyi, hedef klasör adı zayıf → klasör şablondan.** 2B hedef klasörde tutarsızdı ("Kapsam/Klasorlar/…", "Arxivler", İngilizce/Türkçe karışık). Uygulandı: klasör = `[{önek}/][{Baskın kategori (≥ %60)}/]{küme adı}`; LLM yalnızca ad + gerekçe (v0.3 §6.4b). Sonuç: "Görseller/ChatGPT …", "Fotoğraflar/WhatsApp …", "Tablo ve Veriler/Müşteri ve Öğrenci Verileri", "Kaynak Kod/SQL Dumps". Kalan sorun: 2B'nin Türkçe yazım hataları ("Bildileri", "Görüntileri") — kullanıcı kartta düzenleyebilir; Plus profilinde büyük model adayı.
3. **Güvenlik hariç tutmaları ad kalıbıyla yetmiyor**; içerik koruması şart (servis hesabı JSON'ları rastgele adla gelebilir).
4. **Birebir kopya taraması ucuz** (boyut ön filtresi); sürüm aileleri KNN ile 0,5 sn.
5. **Geri alma tam:** taşıma/mkdir ters sırayla; çöp kutusuna gönderilenler işletim sistemi çöpünden elle döner (`trash` crate geri yükleme sunmuyor).

### Uygulama içi uçtan uca (`DIZIN_AUTOTEST`, 19 dosyalık 3 konulu klasör, lite)
kök ekle → 19 dosya çıkar/embed/etiket 5,7 sn → `organize_propose` 3 küme (fatura 8, sözleşme 6, tarif 6; 2B adları) → `organize_plan` 13 taşıma + 7 mkdir, 0 atlanan → `organize_apply` 20 işlem → `undo_apply` 20 geri (boş klasörler silindi, ağaç aynen) → `dupes_find` 1 birebir grup. Sidecar temiz kapandı.

## Arayüz (Düzenle / Yinelenenler / Geri al — ⌘4/5/6)

- **Düzenle:** kapsam (kök + isteğe bağlı alt klasör; klasör görünümünden "Bu klasörü düzenle"), Kümele → ilerleme (kümeleniyor → adlandırılıyor), küme kartları (düzenlenebilir ad, sayı, kategori ve yıl rozetleri, 4 örnek + temsilciler, düzenlenebilir hedef klasör, gerekçe, ✦ LLM adı), Onayla/Atla/üye kaldır, "Diğer" bilgi kartı, alt çubuk "N kümede M dosya seçildi · Önizle · Uygula", **önce/sonra ağaç önizlemesi** (yeni klasörler yeşil, "(2)" çakışmaları sarı, atlanacaklar nedenleriyle), onay diyaloğu → uygula → toast "K dosya taşındı · Geri al".
- **Yinelenenler:** kök + "Sürüm ailelerini de bul" + Tara (karma → benzerlik ilerlemesi), grup kartları (Birebir / Sürüm ailesi, gerekçe, kazanılacak alan), tut işaretleri, hızlı seçimler (en yeni / en büyük / en kısa yol; grup ve tümü), onay → çöp kutusu → toast; elle geri yükleme notu.
- **Geri al:** batch listesi (tarih, işlem sayısı ve türleri, örnek adlar, kısmen/tamamen geri alınmış), yalnızca-çöp batch'lerde düğme devre dışı, onay → geri al → satır içi sonuç.
- Ortak: global toast (eylemli), modal (Esc, odak tuzağı), durum çubuğunda "Kümeleniyor…/Karma hesaplanıyor… n/N", tr/en. Tarayıcı mock'unda üç ekran görsel olarak doğrulandı (kart grid'i, önizleme modalı 615 taşıma · 1 yeni klasör, tarama ilerlemesi, batch listesi).
- Sözleşme ekleri (ajan notlarından): `cluster_members(cluster_id)` komutu ve `ApplyOut.moved` (mkdir hariç) eklendi. Kalan: `ClusterDto`'da kategori/yıl/`named_by` yok (DB'den yüklenen kartlarda rozet yok), "kümeyi böl" yok, `organize_propose` iptal edilemiyor, "geri al 7 gün" sınırı yok.

**Faz 4 sonucu:** spec çıktısı "Downloads klasörü güvenle düzenlenebiliyor; her şey geri alınabiliyor" — uygulama içi uçtan uca testte kümele → 13 taşıma + 4 klasör → uygula → geri al (ağaç aynen) geçti; gerçek Downloads'ta yalnızca öneri ve plan önizlemesi çalıştırıldı, dosya taşınmadı (kullanıcı kararı).
