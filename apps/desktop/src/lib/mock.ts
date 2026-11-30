/**
 * Tarayıcı mock'u: `window.__TAURI_INTERNALS__` yokken (pnpm dev) sözleşmedeki komutları
 * sahte veriyle karşılar ve olayları setInterval ile üretir. Rust tarafının davranışını taklit
 * eder — kural tabanlı çip ayrıştırma, FTS benzeri sıralama, AI hazırsa "hibrit" mod.
 *
 * URL parametreleri: `?firstrun=1` (kök yok, modeller inmemiş) · `?ai=off` (Klasik) · `?slow=1` (gecikme ×4)
 */
import type {
  AiState, AppState, ApplyOut, Batch, Chip, ClusterDto, CommandName, Commands, DupGroup, FileKind, FileRow, FolderListing, Hit, IndexProgress,
  Label, LabelSource, ModelInfo, ModelsProgress, OrganizeProgress, PlanAction, PlanSummary, Preview, Profile, Proposal, Root, SearchOpts, SearchResponse, Selection, Settings, Stats, ChatThread, ChatMessageRow, RemoteDeviceInfo } from "./ipc-contract";
import { DEFAULT_IGNORE_GLOBS_MOCK } from "./ipc-contract";
import { CATEGORIES } from "./ipc-contract";
import type { EventHandler, EventName, EventPayloads } from "./ipc";
import { fold } from "./text";

const params = new URLSearchParams(typeof location !== "undefined" ? location.search : "");
const FIRST_RUN = params.get("firstrun") === "1";
const AI_OFF = params.get("ai") === "off";
const SLOW = params.get("slow") === "1" ? 4 : 1;

const DAY = 86_400_000;
const NOW = Date.now();
const ago = (days: number, hours = 0) => NOW - days * DAY - hours * 3_600_000;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms * SLOW));
const jitter = (base: number) => base + Math.random() * base * 0.6;

// ---------------------------------------------------------------------------
// Veri
// ---------------------------------------------------------------------------

interface MockFile {
  row: FileRow;
  title: string | null;
  text: string;                 // FTS/alıntı metni
  base: Label | null;           // kural/LLM etiketi
  user: Label | null;           // kullanıcı etiketi (öncelikli)
  lang: string | null;
  pages: number | null;
  exif: Record<string, unknown> | null;
  semantic: string[];           // "anlamsal" eşleşme için gizli anahtar sözcükler
}

const roots: Root[] = FIRST_RUN
  ? []
  : [
      { id: 1, path: "/Users/demo/Downloads", enabled: true, added_at: ago(30) },
      { id: 2, path: "/Users/demo/Belgeler", enabled: true, added_at: ago(30) },
      { id: 3, path: "/Users/demo/Projeler", enabled: true, added_at: ago(12) },
    ];
let nextRootId = 4;
const rootPath = (id: number) => roots.find((r) => r.id === id)?.path ?? "";

let nextId = 1;
const files: MockFile[] = [];

function extOf(name: string): string | null {
  const i = name.lastIndexOf(".");
  return i > 0 ? name.slice(i + 1).toLowerCase() : null;
}

function add(
  root_id: number, rel_path: string, size: number, mtime: number, kind: FileKind,
  o: { title?: string; text?: string; cat?: string; conf?: number; src?: LabelSource; lang?: string; pages?: number; exif?: Record<string, unknown>; sem?: string[]; user?: string } = {},
) {
  const name = rel_path.split("/").pop()!;
  const id = nextId++;
  files.push({
    row: { id, root_id, root_path: rootPath(root_id), rel_path, name, ext: extOf(name), size, mtime_ms: mtime, kind, status: "ok", error: null },
    title: o.title ?? null,
    text: o.text ?? "",
    base: o.cat ? { file_id: id, category: o.cat, confidence: o.conf ?? 1, source: o.src ?? "rule", entities_json: null } : null,
    user: o.user ? { file_id: id, category: o.user, confidence: 1, source: "user", entities_json: null } : null,
    lang: o.lang ?? null,
    pages: o.pages ?? null,
    exif: o.exif ?? null,
    semantic: o.sem ?? [],
  });
}

const KB = 1024, MB = 1024 * 1024;

if (!FIRST_RUN) {
  // Downloads
  add(1, "kira_sozlesmesi_v3_final.pdf", 412 * KB, ago(32), "document", {
    title: "Kira Sözleşmesi — Kadıköy Konut", lang: "tr", pages: 6, cat: "sözleşme", conf: 0.91, src: "llm",
    text: "İşbu kira sözleşmesi kiraya veren Mehmet Yılmaz ile kiracı Ayşe Demir arasında aşağıdaki şartlarla akdedilmiştir. Aylık kira bedeli 18.500 TL olup her ayın 5'ine kadar ödenir. Depozito iki aylık kira bedeli tutarındadır. Sözleşme süresi 12 aydır.",
    sem: ["ev", "konut", "kiracı", "daire", "anlaşma"],
  });
  add(1, "Fatura_2026-08_Muhasebe.pdf", 96 * KB, ago(6), "document", {
    title: "e-Arşiv Fatura — Ağustos 2026", lang: "tr", pages: 1, cat: "fatura_dekont", conf: 0.88, src: "llm",
    text: "e-Arşiv Fatura. Alıcı: Çanka Group A.Ş. Fatura No: CGA2026000000418. Danışmanlık hizmeti Ağustos 2026. Toplam KDV dahil 42.000,00 TL. Muhasebe birimine iletilmiştir.",
    sem: ["ödeme", "para", "muhasebe", "vergi", "tahsilat"],
  });
  add(1, "Ekran Resmi 2026-08-28 14.32.11.png", 1.2 * MB, ago(6, 3), "image", { cat: "ekran_görüntüsü", conf: 1, src: "rule", exif: { width: 2880, height: 1800 }, sem: ["ekran", "screenshot"] });
  add(1, "Ekran Resmi 2026-09-01 09.05.44.png", 890 * KB, ago(2, 5), "image", { cat: "ekran_görüntüsü", conf: 1, src: "rule", exif: { width: 1440, height: 900 }, sem: ["ekran", "screenshot"] });
  add(1, "IMG_4821.HEIC", 3.4 * MB, ago(40), "image", { cat: "fotoğraf", conf: 1, src: "rule", exif: { Make: "Apple", Model: "iPhone 15 Pro", DateTimeOriginal: "2026-07-25 18:41:03", width: 4032, height: 3024, FNumber: 1.78, ISO: 64 }, sem: ["tatil", "deniz", "fotoğraf"] });
  add(1, "IMG_4822.HEIC", 3.1 * MB, ago(40), "image", { cat: "fotoğraf", conf: 1, src: "rule", exif: { Make: "Apple", Model: "iPhone 15 Pro", DateTimeOriginal: "2026-07-25 18:43:51", width: 4032, height: 3024, FNumber: 1.78, ISO: 80 }, sem: ["tatil", "deniz", "fotoğraf"] });
  add(1, "Docker.dmg", 620 * MB, ago(90), "installer", { cat: "kurulum_dosyası", src: "rule", sem: ["uygulama", "kurulum", "program"] });
  add(1, "node-v24.13.0.pkg", 71 * MB, ago(20), "installer", { cat: "kurulum_dosyası", src: "rule", sem: ["uygulama", "kurulum", "program", "javascript"] });
  add(1, "Zoom.pkg", 40 * MB, ago(60), "installer", { cat: "kurulum_dosyası", src: "rule", sem: ["uygulama", "kurulum", "toplantı"] });
  add(1, "Visual Studio Code.zip", 140 * MB, ago(120), "archive", { cat: "arşiv", src: "rule", sem: ["uygulama", "editör", "kod"] });
  add(1, "teklif_canka_group_rev2.docx", 1.1 * MB, ago(15), "document", {
    title: "Teklif — Çanka Group Depo Otomasyonu", lang: "tr", pages: 14, cat: "sözleşme", conf: 0.61, src: "llm",
    text: "Sayın Çanka Group yetkilileri, depo otomasyon projesi için hazırladığımız teklif ekte sunulmuştur. Kapsam: WMS entegrasyonu, barkod altyapısı, 3 aylık uygulama. Teklif bedeli ve ödeme planı bölüm 4'te yer almaktadır.",
    sem: ["proje", "iş", "müşteri", "anlaşma", "satış"],
  });
  add(1, "dekont_havale_2026-08-15.pdf", 44 * KB, ago(19), "document", {
    title: "Havale Dekontu", lang: "tr", pages: 1, cat: "fatura_dekont", conf: 0.94, src: "llm",
    text: "Havale dekontu. Gönderen: Ayşe Demir. Alıcı: Mehmet Yılmaz. Tutar: 18.500,00 TL. Açıklama: Ağustos kira. İşlem tarihi 15.08.2026.",
    sem: ["ödeme", "para", "banka", "kira", "transfer"],
  });
  add(1, "e-Devlet_Ikametgah_Belgesi.pdf", 120 * KB, ago(200), "document", {
    title: "Yerleşim Yeri (İkametgah) Belgesi", lang: "tr", pages: 1, cat: "kimlik_resmi_belge", conf: 0.96, src: "llm",
    text: "T.C. İçişleri Bakanlığı Nüfus ve Vatandaşlık İşleri Genel Müdürlüğü. Yerleşim yeri ve diğer adres belgesi. Adı Soyadı: Ayşe Demir. Adres: Caferağa Mah. Kadıköy / İstanbul.",
    sem: ["resmi", "belge", "adres", "devlet", "nüfus"],
  });
  add(1, "CV_Ayse_Demir_2026.pdf", 310 * KB, ago(50), "document", {
    title: "Ayşe Demir — Özgeçmiş", lang: "tr", pages: 2, cat: "diğer", conf: 0.55, src: "llm",
    text: "Ayşe Demir. Yazılım mühendisi, 8 yıl deneyim. Rust, TypeScript, dağıtık sistemler. İstanbul Teknik Üniversitesi, Bilgisayar Mühendisliği 2018.",
    sem: ["özgeçmiş", "iş", "kariyer", "başvuru"],
  });
  add(1, "toplanti_notlari_agustos.md", 8 * KB, ago(10), "document", {
    title: "Toplantı Notları — Ağustos", lang: "tr", cat: "not_taslak", conf: 0.83, src: "llm",
    text: "# Toplantı notları\n- Q3 hedefleri gözden geçirildi\n- Yatırımcı sunumu 25 Ağustos'a çekildi\n- Depo otomasyon teklifi revize edilecek (rev2)\n- Aksiyon: Ayşe → bütçe tablosunu güncelle",
    sem: ["toplantı", "not", "gündem", "aksiyon"],
  });
  add(1, "sunum_q3_yatirimci.pptx", 24 * MB, ago(25), "document", { title: "Q3 Yatırımcı Sunumu", lang: "tr", pages: 32, cat: "sunum", src: "rule", text: "Q3 2026 yatırımcı sunumu. Büyüme, gelir, müşteri kazanımı, yol haritası.", sem: ["yatırım", "slayt", "şirket", "gelir"] });
  add(1, "butce_2026.xlsx", 210 * KB, ago(12), "document", { title: "Bütçe 2026", lang: "tr", cat: "tablo_veri", src: "rule", text: "Bütçe 2026. Gelir, gider, personel, pazarlama, altyapı. Aylık kırılım.", sem: ["para", "finans", "tablo", "excel", "harcama"] });
  add(1, "kullanim_kilavuzu_klima.pdf", 5.6 * MB, ago(300), "document", {
    title: "Split Klima Kullanım Kılavuzu", lang: "tr", pages: 48, cat: "rehber_kılavuz", conf: 0.9, src: "llm",
    text: "Kullanım kılavuzu. Kurulum, uzaktan kumanda, filtre temizliği, hata kodları (E1, E4, F0), bakım takvimi. Garanti şartları.",
    sem: ["manuel", "cihaz", "ev", "bakım", "garanti"],
  });
  add(1, "tatil_video_bodrum.mp4", 480 * MB, ago(70), "video", { cat: "medya", src: "rule", sem: ["tatil", "deniz", "video", "yaz"] });
  add(1, "podcast_ep12.mp3", 55 * MB, ago(33), "audio", { cat: "medya", src: "rule", sem: ["ses", "müzik", "yayın"] });
  add(1, "KVKK_Aydinlatma_Metni.pdf", 180 * KB, ago(400), "document", {
    title: "KVKK Aydınlatma Metni", lang: "tr", pages: 3, cat: "mevzuat_talimat", conf: 0.87, src: "llm",
    text: "6698 sayılı Kişisel Verilerin Korunması Kanunu kapsamında veri sorumlusu sıfatıyla aydınlatma metni. İşlenen kişisel veriler, işleme amaçları, aktarım, haklarınız.",
    sem: ["yasa", "kanun", "gizlilik", "hukuk", "veri"],
  });
  add(1, "Ihtarname_Taslak.docx", 60 * KB, ago(45), "document", {
    title: "İhtarname (Taslak)", lang: "tr", pages: 2, cat: "dilekçe_yazışma", conf: 0.79, src: "llm",
    text: "İhtarname. Muhatap: XYZ Lojistik Ltd. Şti. Konu: 12.06.2026 tarihli sözleşmeden doğan alacağın ödenmesi ihtarı. 7 gün içinde ödenmediği takdirde yasal yollara başvurulacaktır.",
    sem: ["hukuk", "avukat", "alacak", "yazı", "noter"],
  });
  add(1, "logo_final_v7.svg", 30 * KB, ago(80), "image", { cat: "görsel", src: "rule", user: "tasarım", exif: { width: 512, height: 512 }, sem: ["logo", "marka", "vektör", "tasarım"] });
  add(1, "arxiv_2508.01234_retrieval.pdf", 2.1 * MB, ago(8), "document", {
    title: "Late Interaction Retrieval at Scale", lang: "en", pages: 18, cat: "rapor", conf: 0.72, src: "llm",
    text: "Abstract. We study late interaction retrieval models and propose a compression scheme that reduces index size by 6x while retaining 98% of nDCG@10 on BEIR benchmarks.",
    sem: ["makale", "araştırma", "arama", "embedding", "paper"],
  });
  // Belgeler
  add(2, "Sözleşmeler/is_sozlesmesi_2025.pdf", 300 * KB, ago(250), "document", {
    title: "Belirsiz Süreli İş Sözleşmesi", lang: "tr", pages: 5, cat: "sözleşme", conf: 0.95, src: "llm",
    text: "İşveren Acme Yazılım A.Ş. ile işçi Ayşe Demir arasında belirsiz süreli iş sözleşmesi. Ücret, çalışma saatleri, gizlilik, fesih şartları.",
    sem: ["iş", "maaş", "çalışan", "anlaşma", "işveren"],
  });
  add(2, "Sözleşmeler/gizlilik_sozlesmesi_NDA_Acme.docx", 90 * KB, ago(100), "document", {
    title: "Karşılıklı Gizlilik Sözleşmesi (NDA)", lang: "tr", pages: 4, cat: "sözleşme", conf: 0.93, src: "llm",
    text: "Taraflar arasında paylaşılacak gizli bilgilerin korunmasına ilişkin karşılıklı gizlilik sözleşmesi. Süre: 3 yıl. Cezai şart.",
    sem: ["gizlilik", "iş", "anlaşma", "nda", "hukuk"],
  });
  add(2, "Fatura/2026/Fatura_Elektrik_Temmuz.pdf", 80 * KB, ago(35), "document", { title: "Elektrik Faturası — Temmuz 2026", lang: "tr", pages: 2, cat: "fatura_dekont", conf: 0.9, src: "llm", text: "Elektrik faturası. Dönem: Temmuz 2026. Tüketim 312 kWh. Tutar 1.184,50 TL. Son ödeme tarihi 28.08.2026.", sem: ["ödeme", "para", "enerji", "ev", "abonelik"] });
  add(2, "Fatura/2026/Fatura_Dogalgaz_Agustos.pdf", 78 * KB, ago(4), "document", { title: "Doğalgaz Faturası — Ağustos 2026", lang: "tr", pages: 2, cat: "fatura_dekont", conf: 0.9, src: "llm", text: "Doğalgaz faturası. Dönem: Ağustos 2026. Tüketim 18 m³. Tutar 296,20 TL.", sem: ["ödeme", "para", "enerji", "ev", "abonelik"] });
  add(2, "Fatura/2025/Fatura_Internet_Aralik.pdf", 70 * KB, ago(260), "document", { title: "İnternet Faturası — Aralık 2025", lang: "tr", pages: 1, cat: "fatura_dekont", conf: 0.9, src: "llm", text: "Fiber internet faturası. Dönem: Aralık 2025. Tutar 549,00 TL.", sem: ["ödeme", "para", "abonelik"] });
  add(2, "Raporlar/yillik_faaliyet_raporu_2025.pdf", 8 * MB, ago(180), "document", { title: "2025 Yıllık Faaliyet Raporu", lang: "tr", pages: 96, cat: "rapor", conf: 0.9, src: "llm", text: "2025 yılı faaliyet raporu. Finansal özet, operasyonel göstergeler, sürdürülebilirlik, yönetim kurulu mesajı.", sem: ["şirket", "yıllık", "finans", "gelir", "yatırım"] });
  add(2, "Vergi/vergi_levhasi_2026.pdf", 50 * KB, ago(150), "document", { title: "Vergi Levhası 2026", lang: "tr", pages: 1, cat: "kimlik_resmi_belge", conf: 0.8, src: "llm", text: "Vergi levhası. Mükellef: Ayşe Demir. Vergi dairesi: Kadıköy. Faaliyet kodu 620100.", sem: ["resmi", "devlet", "vergi", "belge"] });
  add(2, "Notlar/proje_fikirleri.txt", 3 * KB, ago(1, 2), "document", { title: "Proje fikirleri", lang: "tr", cat: "not_taslak", conf: 0.85, src: "llm", text: "- Yerel AI dosya yöneticisi (Dizin)\n- Fatura OCR + otomatik kategorileme\n- Evde enerji tüketimi panosu", sem: ["fikir", "not", "taslak", "beyin fırtınası"] });
  add(2, "Fotoğraflar/2026-07_Kapadokya/DSC_0142.jpg", 6.2 * MB, ago(45), "image", { cat: "fotoğraf", src: "rule", exif: { Make: "Nikon", Model: "Z6 II", DateTimeOriginal: "2026-07-19 06:12:40", width: 6048, height: 4024, FNumber: 5.6, ISO: 200, FocalLength: "35mm" }, sem: ["tatil", "balon", "gezi", "fotoğraf", "kapadokya"] });
  add(2, "Fotoğraflar/2026-07_Kapadokya/DSC_0143.jpg", 5.9 * MB, ago(45), "image", { cat: "fotoğraf", src: "rule", exif: { Make: "Nikon", Model: "Z6 II", DateTimeOriginal: "2026-07-19 06:14:02", width: 6048, height: 4024, FNumber: 5.6, ISO: 200, FocalLength: "35mm" }, sem: ["tatil", "balon", "gezi", "fotoğraf", "kapadokya"] });
  add(2, "Fotoğraflar/2026-07_Kapadokya/DSC_0150_pano.jpg", 14.8 * MB, ago(45), "image", { cat: "fotoğraf", src: "rule", exif: { Make: "Nikon", Model: "Z6 II", DateTimeOriginal: "2026-07-19 06:30:11", width: 14200, height: 4024 }, sem: ["tatil", "manzara", "gezi", "panorama"] });
  // Projeler
  add(3, "dizin/crates/dizin-core/src/text.rs", 12 * KB, ago(0, 2), "code", { cat: "kaynak_kod", src: "rule", lang: "rust", text: "//! Türkçe metin normalizasyonu: NFC, tr_lowercase, fold_stem.\npub fn tr_lowercase(s: &str) -> String { ... }\npub fn fold_stem(s: &str) -> String { ... }", sem: ["kod", "rust", "türkçe", "metin", "normalizasyon"] });
  add(3, "dizin/apps/desktop/src/App.tsx", 4 * KB, ago(0, 1), "code", { cat: "kaynak_kod", src: "rule", lang: "typescript", text: "export default function App() { return <Shell /> }", sem: ["kod", "react", "arayüz", "typescript"] });
  add(3, "dizin/README.md", 3 * KB, ago(1), "document", { title: "Dizin — yerel AI destekli dosya yöneticisi", lang: "tr", cat: "rehber_kılavuz", conf: 0.6, src: "llm", text: "Dizin, dosyalarınızı yerel modellerle etiketler, anlamsal arama yapar ve düzenleme önerir. Veriler cihazdan çıkmaz.", sem: ["proje", "okubeni", "kurulum", "dokümantasyon"] });
  add(3, "website/src/index.ts", 6 * KB, ago(3), "code", { cat: "kaynak_kod", src: "rule", lang: "typescript", text: "import { createServer } from 'http';\nconst server = createServer(handler);", sem: ["kod", "web", "sunucu", "typescript"] });
  add(3, "analiz/veri_temizleme.py", 9 * KB, ago(14), "code", { cat: "kaynak_kod", src: "rule", lang: "python", text: "import pandas as pd\ndf = pd.read_csv('satis_verisi_2026.csv')\ndf = df.dropna()", sem: ["kod", "python", "veri", "analiz", "pandas"] });
  add(3, "analiz/satis_verisi_2026.csv", 1.8 * MB, ago(14), "document", { title: "satis_verisi_2026", cat: "tablo_veri", src: "rule", text: "tarih,müşteri,ürün,adet,tutar\n2026-01-03,Çanka Group,WMS Lisans,1,120000", sem: ["veri", "tablo", "satış", "excel", "csv"] });
  add(3, "analiz/rapor_satis_q2.docx", 640 * KB, ago(48), "document", { title: "Q2 Satış Analizi", lang: "tr", pages: 9, cat: "rapor", conf: 0.84, src: "llm", text: "Q2 2026 satış analizi. Bölgesel kırılım, ürün bazlı gelir, müşteri kaybı. Öneriler.", sem: ["satış", "analiz", "gelir", "şirket", "rapor"] });
  add(3, "tasarim/dizin_app_icon.fig", 2.4 * MB, ago(22), "other", { cat: "tasarım", src: "rule", sem: ["tasarım", "ikon", "figma", "logo"] });
}

// ---------------------------------------------------------------------------
// Uygulama durumu ve olaylar
// ---------------------------------------------------------------------------

const listeners = new Map<EventName, Set<(p: unknown) => void>>();
function emit<E extends EventName>(event: E, payload: EventPayloads[E]) {
  listeners.get(event)?.forEach((cb) => cb(payload));
}
export function onMock<E extends EventName>(event: E, cb: EventHandler<E>): () => void {
  if (!listeners.has(event)) listeners.set(event, new Set());
  const set = listeners.get(event)!;
  const h = cb as (p: unknown) => void;
  set.add(h);
  return () => { set.delete(h); };
}

const MODEL_DEFS: Array<Omit<ModelInfo, "status"> & { profiles: Profile[] }> = [
  { id: "embeddinggemma-300m", role: "embedding", file: "embeddinggemma-300M-Q8_0.gguf", size_mb: 318, profiles: ["ultralite", "lite", "plus"] },
  { id: "qwen3.5-0.8b", role: "chat", file: "Qwen3.5-0.8B-Q4_K_M.gguf", size_mb: 508, profiles: ["ultralite"] },
  { id: "qwen3.5-2b", role: "chat", file: "Qwen3.5-2B-Q4_K_M.gguf", size_mb: 1221, profiles: ["lite", "plus"] },
];
const modelStatus = new Map<string, ModelInfo["status"]>(MODEL_DEFS.map((m) => [m.id, FIRST_RUN ? "Missing" : "Ok"]));

const settings: Settings = {
  profile_override: AI_OFF ? "klasik" : null,
  ai_enabled: !AI_OFF,
  watch_enabled: true,
  extra_ignore_globs: [...DEFAULT_IGNORE_GLOBS_MOCK],
  ignore_seed: 1,
  ai_intensity: "balanced",
  ai_only_when_idle: false,
  ocr_enabled: true,
  ocr_seed: 1,
  remote_enabled: false,
  remote_port: 7474,
  language: "tr",
  battery_pause: true,
};

function effectiveProfile(): Profile {
  if (settings.profile_override) return settings.profile_override;
  if (!settings.ai_enabled) return "klasik";
  return "lite";
}
function modelsForProfile(p: Profile): ModelInfo[] {
  return MODEL_DEFS.filter((m) => m.profiles.includes(p)).map(({ profiles: _p, ...m }) => ({ ...m, status: modelStatus.get(m.id)! }));
}
function modelsReady(p: Profile): boolean {
  return p === "klasik" ? true : modelsForProfile(p).every((m) => m.status === "Ok");
}

let ai: AiState = { state: AI_OFF ? "off" : "starting", profile: effectiveProfile(), message: null };
let indexing: IndexProgress | null = null;
let cancelledChat = 0;
const mockDevices: RemoteDeviceInfo[] = [{ id: "d1", name: "iPhone", created_at: Date.now() - 86_400_000, last_seen: Date.now() - 3_600_000 }];
const mockThreads: ChatThread[] = [];
const mockThreadMsgs = new Map<number, ChatMessageRow[]>();
let mockThreadSeq = 1;
let deletedRows = 1_284;
const removing = new Set<number>();
let queue = { extract: 0, embed: 0, label: 0 };
let embeddings = FIRST_RUN ? 0 : files.length - 5;
let labelsCount = FIRST_RUN ? 0 : files.length;
let aiTimer: ReturnType<typeof setTimeout> | null = null;
let indexTimer: ReturnType<typeof setInterval> | null = null;

function setAi(next: Partial<AiState>) {
  ai = { ...ai, ...next, profile: effectiveProfile() };
  emit("ai-status", ai);
}

function startAi() {
  if (aiTimer) clearTimeout(aiTimer);
  const p = effectiveProfile();
  if (p === "klasik" || !settings.ai_enabled) { setAi({ state: "off", message: null }); return; }
  if (!modelsReady(p)) { setAi({ state: "off", message: "Modeller inmemiş" }); return; }
  setAi({ state: "starting", message: "llama-server başlatılıyor" });
  aiTimer = setTimeout(() => setAi({ state: "ready", message: null }), 2500 * SLOW);
}

function stats(): Stats {
  const byKind = new Map<string, number>();
  for (const f of files) byKind.set(f.row.kind, (byKind.get(f.row.kind) ?? 0) + 1);
  return {
    roots: roots.length,
    files_total: files.length,
    total_bytes: files.reduce((a, f) => a + f.row.size, 0),
    embeddings,
    labels: labelsCount,
    files_by_kind: Array.from(byKind.entries()),
    files_by_status: [["extracted", files.length], ["deleted", deletedRows]],
    db_bytes: 12.4 * MB + files.length * 3 * KB,
  };
}

/** Sahte indeksleme: scan → extract → embed → label → idle; 400 ms'de bir ilerleme. */
function startIndexing(root_id: number | null, total = 10_220) {
  if (indexTimer) clearInterval(indexTimer);
  const phases: IndexProgress["phase"][] = ["scan", "extract", "embed", "label"];
  let pi = 0;
  let done = 0;
  const startedAt = Date.now();
  indexing = { phase: "scan", root_id, done: 0, total: 0, message: null };
  queue = { extract: 0, embed: 0, label: 0 };
  emit("index-progress", indexing);
  indexTimer = setInterval(() => {
    const phase = phases[pi];
    if (phase === "scan") {
      done = Math.min(total, Math.round((Date.now() - startedAt) / (2500 * SLOW) * total));
      indexing = { phase, root_id, done, total: done, message: null };
      if (done >= total) { pi++; done = 0; queue = { extract: total, embed: total, label: Math.round(total * 0.4) }; }
    } else {
      const step = phase === "extract" ? 260 : phase === "embed" ? 140 : 90;
      done = Math.min(total, done + Math.round(step + Math.random() * step));
      const q = { ...queue };
      if (phase === "extract") q.extract = total - done;
      if (phase === "embed") q.embed = total - done;
      if (phase === "label") q.label = Math.max(0, Math.round(total * 0.4) - done);
      queue = q;
      indexing = { phase, root_id, done, total, message: null };
      if (done >= total) { pi++; done = 0; emit("stats-changed", stats()); }
    }
    emit("index-progress", indexing!);
    if (pi >= phases.length) {
      clearInterval(indexTimer!);
      indexTimer = null;
      indexing = null;
      queue = { extract: 0, embed: 0, label: 0 };
      embeddings = files.length;
      labelsCount = files.length;
      emit("index-progress", { phase: "idle", root_id, done: total, total, message: null });
      emit("stats-changed", stats());
    }
  }, 400 * SLOW);
}

let booted = false;
function boot() {
  if (booted) return;
  booted = true;
  setTimeout(startAi, 300);
  if (roots.length) setTimeout(() => startIndexing(null), 1200);
}

// ---------------------------------------------------------------------------
// Sorgu ayrıştırma (kural tabanlı, §9.2) — sahte
// ---------------------------------------------------------------------------

type Pred = (f: MockFile) => boolean;
interface ParsedChip { chip: Chip; pred: Pred }

const EXT_WORDS: Record<string, string[]> = {
  pdf: ["pdf"], docx: ["docx", "doc", "word"], xlsx: ["xlsx", "xls", "excel"], pptx: ["pptx", "powerpoint"],
  png: ["png"], jpg: ["jpg", "jpeg"], heic: ["heic"], svg: ["svg"], mp4: ["mp4"], mp3: ["mp3"], zip: ["zip"],
  dmg: ["dmg"], pkg: ["pkg"], md: ["md", "markdown"], txt: ["txt"], csv: ["csv"], rs: ["rs", "rust"], py: ["py", "python"], ts: ["ts", "tsx"],
};
const KIND_WORDS: Record<FileKind, string[]> = {
  image: ["görsel", "görseller", "resim", "resimler", "fotoğraf", "fotoğraflar", "foto", "image", "images", "photo", "photos"],
  video: ["video", "videolar", "videos"],
  audio: ["ses", "müzik", "audio", "music"],
  code: ["kod", "kodlar", "code"],
  archive: ["arşiv", "arşivler", "archive", "zip"],
  installer: ["kurulum", "installer", "installers"],
  document: ["belge", "belgeler", "doküman", "document", "documents"],
  other: [],
};
const CAT_WORDS: Record<string, string[]> = {
  "sözleşme": ["sözleşme", "sözleşmeler", "sözleşmesi", "kontrat", "contract", "contracts"],
  "fatura_dekont": ["fatura", "faturalar", "dekont", "dekontlar", "invoice", "invoices", "receipt"],
  "ekran_görüntüsü": ["ekran görüntüsü", "ekran görüntüleri", "ekran resmi", "screenshot", "screenshots"],
  "rapor": ["rapor", "raporlar", "report", "reports"],
  "sunum": ["sunum", "sunumlar", "presentation", "slides"],
  "kaynak_kod": ["kaynak kod", "source code"],
  "kimlik_resmi_belge": ["kimlik", "resmi belge", "resmi belgeler", "official"],
  "dilekçe_yazışma": ["dilekçe", "dilekçeler", "yazışma", "ihtarname", "petition"],
  "tablo_veri": ["tablo", "tablolar", "spreadsheet"],
  "tasarım": ["tasarım", "tasarımlar", "design"],
  "mevzuat_talimat": ["mevzuat", "talimat", "yönetmelik", "regulation"],
  "rehber_kılavuz": ["kılavuz", "rehber", "manuel", "guide", "manual"],
  "not_taslak": ["not", "notlar", "taslak", "notes", "draft"],
  "kurulum_dosyası": ["kurulum dosyası", "kurulum dosyaları"],
  "fotoğraf": [],
  "görsel": [],
  "medya": ["medya", "media"],
  "arşiv": [],
  "diğer": [],
};
const MONTHS = ["ocak", "şubat", "mart", "nisan", "mayıs", "haziran", "temmuz", "ağustos", "eylül", "ekim", "kasım", "aralık"];
const MONTHS_EN = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

function catLabel(id: string) { return CATEGORIES.find((c) => c.id === id)?.[settings.language] ?? id; }
function effectiveLabel(f: MockFile): Label | null { return f.user ?? f.base; }

function parseQuery(query: string): { text: string; chips: ParsedChip[] } {
  const chips: ParsedChip[] = [];
  let q = query.normalize("NFC");
  const consume = (re: RegExp, make: (m: RegExpMatchArray) => ParsedChip | null) => {
    const m = q.match(re);
    if (!m) return;
    const c = make(m);
    if (!c) return;
    chips.push(c);
    q = q.replace(m[0], " ");
  };
  // tarih
  const now = new Date(NOW);
  const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const dateChip = (label: string, source: string, from: number, to: number): ParsedChip => ({
    chip: { kind: "date", label, source }, pred: (f) => f.row.mtime_ms >= from && f.row.mtime_ms < to,
  });
  consume(/\b(bugün(?:kü|ün)?|today)\b/iu, (m) => dateChip(settings.language === "tr" ? "bugün" : "today", m[0], startOfDay(now), NOW + DAY));
  consume(/\b(dün(?:kü|ün)?|yesterday)\b/iu, (m) => dateChip(settings.language === "tr" ? "dün" : "yesterday", m[0], startOfDay(now) - DAY, startOfDay(now)));
  consume(/\b(bu hafta(?:ki|nın)?|this week)\b/iu, (m) => dateChip(m[0].toLowerCase().replace(/(ki|nın)$/u, ""), m[0], NOW - 7 * DAY, NOW + DAY));
  consume(/\b(geçen hafta(?:ki|nın)?|last week)\b/iu, (m) => dateChip(m[0].toLowerCase().replace(/(ki|nın)$/u, ""), m[0], NOW - 14 * DAY, NOW - 7 * DAY));
  consume(/\b(bu ay(?:ki|ın)?|this month)\b/iu, (m) => dateChip(m[0].toLowerCase().replace(/(ki|ın)$/u, ""), m[0], new Date(now.getFullYear(), now.getMonth(), 1).getTime(), NOW + DAY));
  consume(/\b(geçen ay(?:ki|ın)?|last month)\b/iu, (m) => dateChip(m[0].toLowerCase().replace(/(ki|ın)$/u, ""), m[0], new Date(now.getFullYear(), now.getMonth() - 1, 1).getTime(), new Date(now.getFullYear(), now.getMonth(), 1).getTime()));
  consume(/\bson (\d+) (gün|hafta|ay)\b/iu, (m) => {
    const n = parseInt(m[1], 10);
    const mult = m[2].toLowerCase() === "gün" ? 1 : m[2].toLowerCase() === "hafta" ? 7 : 30;
    return dateChip(`son ${n} ${m[2].toLowerCase()}`, m[0], NOW - n * mult * DAY, NOW + DAY);
  });
  consume(new RegExp(`\\b(${[...MONTHS, ...MONTHS_EN].join("|")}) (20\\d\\d)\\b`, "iu"), (m) => {
    const mi = Math.max(MONTHS.indexOf(m[1].toLowerCase()), MONTHS_EN.indexOf(m[1].toLowerCase()));
    const y = parseInt(m[2], 10);
    return dateChip(`${m[1].toLowerCase()} ${y}`, m[0], new Date(y, mi, 1).getTime(), new Date(y, mi + 1, 1).getTime());
  });
  // Çıplak ay adı (ek toleranslı): en son o ay — "haziran faturaları", "haziranda"
  consume(new RegExp(`\\b(${[...MONTHS, ...MONTHS_EN].join("|")})(?:da|de|ta|te|daki|deki|taki|teki|ki|ın|in|un|ün|nın|nin|nun|nün)?\\b`, "iu"), (m) => {
    const mi = Math.max(MONTHS.indexOf(m[1].toLowerCase()), MONTHS_EN.indexOf(m[1].toLowerCase()));
    if (mi < 0) return null;
    const y = mi <= now.getMonth() ? now.getFullYear() : now.getFullYear() - 1;
    return dateChip(`${MONTHS[mi] ?? m[1].toLowerCase()} ${y}`, m[0], new Date(y, mi, 1).getTime(), new Date(y, mi + 1, 1).getTime());
  });
  consume(/\b(20\d\d)\b/u, (m) => {
    const y = parseInt(m[1], 10);
    return dateChip(String(y), m[0], new Date(y, 0, 1).getTime(), new Date(y + 1, 0, 1).getTime());
  });
  // boyut
  consume(/(>|büyük(?:ten)?\s*)?(\d+)\s*(mb|gb|kb)(?:'?[dt][ae]n büyük)?/iu, (m) => {
    if (!m[1] && !/büyük/iu.test(m[0])) return null;
    const n = parseInt(m[2], 10);
    const mult = m[3].toLowerCase() === "gb" ? 1024 * MB : m[3].toLowerCase() === "mb" ? MB : KB;
    return { chip: { kind: "size", label: `> ${n} ${m[3].toUpperCase()}`, source: m[0].trim() }, pred: (f) => f.row.size > n * mult };
  });
  consume(/\b(büyük dosyalar|large files)\b/iu, (m) => ({ chip: { kind: "size", label: "> 50 MB", source: m[0] }, pred: (f) => f.row.size > 50 * MB }));
  consume(/\b(küçük dosyalar|small files)\b/iu, (m) => ({ chip: { kind: "size", label: "< 1 MB", source: m[0] }, pred: (f) => f.row.size < MB }));
  // yol
  consume(/\b([\p{L}\d_-]+)(?:'[dt][ae]|'?ndeki| klasöründe| folder)\b/iu, (m) => {
    const name = m[1];
    const root = roots.find((r) => fold(r.path.split("/").pop()!) === fold(name));
    if (!root) return null;
    return { chip: { kind: "path", label: root.path.split("/").pop()!, source: m[0] }, pred: (f) => f.row.root_id === root.id };
  });
  // kategori (uzun ifadeler önce)
  const catEntries = Object.entries(CAT_WORDS).flatMap(([id, ws]) => ws.map((w) => [id, w] as const)).sort((a, b) => b[1].length - a[1].length);
  for (const [id, w] of catEntries) {
    const re = new RegExp(`(^|[^\\p{L}])(${w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")})(?=$|[^\\p{L}])`, "iu");
    const m = q.match(re);
    if (m) {
      chips.push({ chip: { kind: "category", label: catLabel(id), source: m[2] }, pred: (f) => effectiveLabel(f)?.category === id });
      q = q.replace(m[2], " ");
      break;
    }
  }
  // uzantı / tür
  for (const [ext, ws] of Object.entries(EXT_WORDS)) {
    for (const w of ws) {
      const re = new RegExp(`(^|[^\\p{L}])(${w})(?=$|[^\\p{L}])`, "iu");
      const m = q.match(re);
      if (m) {
        chips.push({ chip: { kind: "ext", label: ext, source: m[2] }, pred: (f) => f.row.ext === ext || (ext === "jpg" && f.row.ext === "jpeg") || (ext === "docx" && f.row.ext === "doc") });
        q = q.replace(m[2], " ");
      }
    }
  }
  for (const [kind, ws] of Object.entries(KIND_WORDS) as [FileKind, string[]][]) {
    for (const w of ws) {
      const re = new RegExp(`(^|[^\\p{L}])(${w})(?=$|[^\\p{L}])`, "iu");
      const m = q.match(re);
      if (m) {
        chips.push({ chip: { kind: "kind", label: settings.language === "tr" ? w : kind, source: m[2] }, pred: (f) => f.row.kind === kind });
        q = q.replace(m[2], " ");
        break;
      }
    }
  }
  return { text: q.replace(/\s+/g, " ").trim(), chips };
}

// ---------------------------------------------------------------------------
// Arama
// ---------------------------------------------------------------------------

function toHit(f: MockFile, extra: Partial<Hit> = {}): Hit {
  return { file: f.row, title: f.title, snippet: null, score: 0, rank_fts: null, rank_vec: null, label: effectiveLabel(f), ...extra };
}

function snippetFor(f: MockFile, terms: string[]): string | null {
  if (!f.text) return null;
  const foldedText = fold(f.text);
  let at = -1;
  for (const t of terms) { at = foldedText.indexOf(t); if (at >= 0) break; }
  const start = Math.max(0, (at < 0 ? 0 : at) - 60);
  const s = f.text.slice(start, start + 180).replace(/\s+/g, " ");
  return (start > 0 ? "…" : "") + s + (start + 180 < f.text.length ? "…" : "");
}

async function search(query: string, opts: SearchOpts): Promise<SearchResponse> {
  const t0 = performance.now();
  const limit = opts.limit ?? 50;
  const { text: rawText, chips: all } = parseQuery(query);
  const excluded = new Set(opts.exclude_chips ?? []);
  const applied = all.filter((_, i) => !excluded.has(i));
  // Kaldırılan çiplerin kaynak metni sorguya geri döner
  const text = [rawText, ...all.filter((_, i) => excluded.has(i)).map((c) => c.chip.source)].filter(Boolean).join(" ");
  const category = opts.category?.trim() || null;
  // Etiket filtresi seçiliyse metindeki kategori çipleri düşer (kaynağı metne döner), filtre kesin
  const appliedNoCat = category ? applied.filter((c) => c.chip.kind !== "category") : applied;
  const backWords = category ? applied.filter((c) => c.chip.kind === "category").map((c) => c.chip.source) : [];
  const chips = appliedNoCat.map((c) => c.chip);
  const inCategory = (f: MockFile) => !category || (f.user ?? f.base)?.category === category;
  let pool = files.filter((f) => inCategory(f) && appliedNoCat.every((c) => c.pred(f)));

  if (!query.trim()) {
    await sleep(jitter(25));
    if (category) {
      pool = pool.sort((a, b) => b.row.mtime_ms - a.row.mtime_ms).slice(0, limit);
      return { query, text: "", chips, mode: "fts", hits: pool.map((f) => toHit(f)), ms: Math.round(performance.now() - t0) };
    }
    pool = [...files].sort((a, b) => b.row.mtime_ms - a.row.mtime_ms).slice(0, limit);
    return { query, text: "", chips: [], mode: "list", hits: pool.map((f) => toHit(f)), ms: Math.round(performance.now() - t0) };
  }

  const terms = fold([text, ...backWords].filter(Boolean).join(" ")).split(/[^\p{L}\p{N}]+/u).filter((t) => t.length >= 2);
  const last = terms[terms.length - 1];
  const ftsScore = (f: MockFile): number => {
    let s = 0;
    const name = fold(f.row.name), title = fold(f.title ?? ""), body = fold(f.text), path = fold(f.row.rel_path);
    for (const t of terms) {
      const prefix = opts.typing && t === last;
      const hit = (h: string) => (prefix ? h.split(/[^\p{L}\p{N}]+/u).some((w) => w.startsWith(t)) : h.includes(t));
      if (hit(name)) s += 3;
      if (hit(title)) s += 2.2;
      if (hit(body)) s += 1;
      if (hit(path)) s += 0.6;
    }
    return s;
  };

  let ranked: Array<{ f: MockFile; fts: number | null; vec: number | null }>;
  if (!terms.length) {
    await sleep(jitter(30));
    ranked = pool.sort((a, b) => b.row.mtime_ms - a.row.mtime_ms).map((f) => ({ f, fts: null, vec: null }));
    return { query, text, chips, mode: "fts", hits: ranked.slice(0, limit).map(({ f }) => toHit(f)), ms: Math.round(performance.now() - t0) };
  }

  const ftsList = pool.map((f) => ({ f, s: ftsScore(f) })).filter((x) => x.s > 0).sort((a, b) => b.s - a.s || b.f.row.mtime_ms - a.f.row.mtime_ms);
  const wantHybrid = (opts.mode === "hybrid" || opts.mode === "auto") && ai.state === "ready";
  if (!wantHybrid) {
    await sleep(jitter(opts.typing ? 35 : 55));
    ranked = ftsList.map((x, i) => ({ f: x.f, fts: i + 1, vec: null }));
  } else {
    await sleep(jitter(220));
    // "Anlamsal": gizli anahtar sözcükler + kategori adı eşleşmesi; FTS sonuçları da hafif desteklenir
    const vecList = pool
      .map((f) => {
        let s = 0;
        const sem = f.semantic.map(fold);
        const cat = fold(catLabel(effectiveLabel(f)?.category ?? ""));
        for (const t of terms) {
          if (sem.some((w) => w.startsWith(t) || t.startsWith(w))) s += 1;
          if (cat.includes(t)) s += 0.5;
          if (fold(f.title ?? "").includes(t)) s += 0.4;
        }
        return { f, s };
      })
      .filter((x) => x.s > 0)
      .sort((a, b) => b.s - a.s || b.f.row.mtime_ms - a.f.row.mtime_ms);
    const byId = new Map<number, { f: MockFile; fts: number | null; vec: number | null }>();
    ftsList.forEach((x, i) => byId.set(x.f.row.id, { f: x.f, fts: i + 1, vec: null }));
    vecList.forEach((x, i) => {
      const e = byId.get(x.f.row.id);
      if (e) e.vec = i + 1; else byId.set(x.f.row.id, { f: x.f, fts: null, vec: i + 1 });
    });
    const rrf = (r: number | null) => (r == null ? 0 : 1 / (60 + r));
    ranked = Array.from(byId.values()).sort((a, b) => rrf(b.fts) + rrf(b.vec) - (rrf(a.fts) + rrf(a.vec)));
  }
  const hits = ranked.slice(0, limit).map(({ f, fts, vec }, i) =>
    toHit(f, { rank_fts: fts, rank_vec: vec, score: Math.max(0.05, 1 - i * 0.03), snippet: snippetFor(f, terms) }),
  );
  return { query, text, chips, mode: wantHybrid ? "hybrid" : "fts", hits, ms: Math.round(performance.now() - t0) };
}

// ---------------------------------------------------------------------------
// Önizleme görseli: SVG data URI (dosya adı + degrade)
// ---------------------------------------------------------------------------

function fakeImage(f: MockFile): string {
  const hue = (f.row.id * 47) % 360;
  const w = 640, h = f.row.name.includes("pano") ? 200 : 420;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue},55%,62%)"/><stop offset="1" stop-color="hsl(${(hue + 60) % 360},60%,38%)"/></linearGradient></defs>
  <rect width="${w}" height="${h}" fill="url(#g)"/>
  <circle cx="${w * 0.72}" cy="${h * 0.3}" r="${h * 0.12}" fill="rgba(255,255,255,0.35)"/>
  <path d="M0 ${h} L${w * 0.3} ${h * 0.55} L${w * 0.5} ${h * 0.75} L${w * 0.7} ${h * 0.5} L${w} ${h * 0.7} L${w} ${h} Z" fill="rgba(0,0,0,0.25)"/>
  <text x="16" y="${h - 16}" font-family="-apple-system,Helvetica,Arial" font-size="14" fill="rgba(255,255,255,0.85)">${f.row.name.replace(/&/g, "&amp;").replace(/</g, "&lt;")}</text>
</svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

// ---------------------------------------------------------------------------
// Faz 4: Düzenle / Yinelenenler / Geri al — sahte kümeler, plan, batch'ler
// ---------------------------------------------------------------------------

let nextOrgFileId = 10_000;
/** Kümelere özel sentetik dosya satırı (ana `files` listesinde değil; arama sonuçlarına karışmaz). */
function orgRow(root_id: number, rel_path: string, size: number, mtime: number, kind: FileKind): FileRow {
  const name = rel_path.split("/").pop()!;
  return { id: nextOrgFileId++, root_id, root_path: rootPath(root_id), rel_path, name, ext: extOf(name), size, mtime_ms: mtime, kind, status: "ok", error: null };
}

interface MockCluster {
  id: number;
  root_id: number;
  prefix: string;
  name: string;
  folder: string;                // köke göre; noise'da ""
  reason: string;
  members: FileRow[];            // tüm üyeler (centroid'e yakınlık sırasıyla; ilk 10 temsilci)
  dominant: string | null;
  share: number;
  year_min: number | null;
  year_max: number | null;
  noise: boolean;
  named_by: Proposal["named_by"];
  state: ClusterDto["state"];
  created_at: number;
}

/** Küme tanımı: temsilciler elle, kalan üyeler `filler` ile sayıya tamamlanır. */
interface ClusterDef {
  name: string; folder: string; reason: string; size: number; dominant: string | null; share: number;
  years: [number, number] | null; named_by: Proposal["named_by"]; noise?: boolean;
  reps: Array<[string, number, number, FileKind]>;            // [rel_path, boyut, gün önce, tür]
  filler: (i: number) => [string, number, number, FileKind];
}

const pad2 = (n: number) => String(n).padStart(2, "0");
const CLUSTER_DEFS: ClusterDef[] = [
  {
    name: "Fatura ve Dekontlar", folder: "Fatura ve Dekontlar", size: 84, dominant: "fatura_dekont", share: 0.93, years: [2024, 2026], named_by: "llm",
    reason: "Temsilci dosyaların tamamı e-Arşiv fatura ya da banka dekontu; adlarda 'Fatura_' / 'dekont_' kalıbı ve dönem tarihi.",
    reps: [
      ["Fatura_2026-08_Muhasebe.pdf", 96 * KB, 6, "document"], ["dekont_havale_2026-08-15.pdf", 44 * KB, 19, "document"],
      ["e-Fatura_CGA2026000000391.pdf", 102 * KB, 41, "document"], ["dekont_kira_2026-07.pdf", 43 * KB, 48, "document"],
      ["Fatura_Turkcell_2026-06.pdf", 88 * KB, 70, "document"], ["Fatura_Elektrik_Mayis_2026.pdf", 81 * KB, 100, "document"],
      ["dekont_havale_2026-05-15.pdf", 44 * KB, 110, "document"], ["e-Arsiv_Fatura_2025-12.pdf", 95 * KB, 260, "document"],
    ],
    filler: (i) => [`Fatura_${2024 + (i % 3)}-${pad2(1 + (i % 12))}_${1000 + i}.pdf`, (60 + (i % 40)) * KB, 30 + i * 9, "document"],
  },
  {
    name: "Ekran Görüntüleri", folder: "Ekran Görüntüleri", size: 412, dominant: "ekran_görüntüsü", share: 1, years: [2025, 2026], named_by: "rule",
    reason: "Adları 'Ekran Resmi <tarih> <saat>' kalıbında; kural etiketi %100 ekran görüntüsü.",
    reps: [
      ["Ekran Resmi 2026-08-28 14.32.11.png", 1.2 * MB, 6, "image"], ["Ekran Resmi 2026-09-01 09.05.44.png", 890 * KB, 2, "image"],
      ["Ekran Resmi 2026-08-30 17.48.02.png", 640 * KB, 4, "image"], ["Ekran Resmi 2026-08-27 11.20.36.png", 1.6 * MB, 7, "image"],
      ["Ekran Resmi 2026-08-25 16.02.19.png", 720 * KB, 9, "image"], ["Ekran Resmi 2026-08-21 10.11.53.png", 980 * KB, 13, "image"],
    ],
    filler: (i) => {
      const d = new Date(NOW - (14 + i) * DAY);
      return [`Ekran Resmi ${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(8 + (i % 12))}.${pad2(i % 60)}.${pad2((i * 7) % 60)}.png`, (300 + (i % 900)) * KB, 14 + i, "image"];
    },
  },
  {
    name: "Uygulama Kurulum Dosyaları", folder: "Kurulum Dosyaları", size: 31, dominant: "kurulum_dosyası", share: 0.97, years: [2023, 2026], named_by: "template",
    reason: "31 dosyanın %97'si kurulum dosyası (.dmg / .pkg); 2023–2026.",
    reps: [["Docker.dmg", 620 * MB, 90, "installer"], ["node-v24.13.0.pkg", 71 * MB, 20, "installer"], ["Zoom.pkg", 40 * MB, 60, "installer"], ["Figma.dmg", 130 * MB, 140, "installer"], ["Slack-4.41.dmg", 110 * MB, 200, "installer"]],
    filler: (i) => [`${["Notion", "Spotify", "Arc", "Raycast", "iTerm2", "Blender", "OBS", "Postman", "TablePlus", "Rectangle"][i % 10]}-${1 + (i % 6)}.${i % 10}.${i % 2 ? "dmg" : "pkg"}`, (30 + (i % 300)) * MB, 100 + i * 25, "installer"],
  },
  {
    name: "Çanka Group — Arazi Bilgi Formları", folder: "Tablo ve Veriler/Çanka Group — Arazi Bilgi Formları", size: 57, dominant: "tablo_veri", share: 0.71, years: [2025, 2026], named_by: "llm",
    reason: "Dosya adlarında 'CG_ABF' öneki ve parsel numaraları; içerikler arazi bilgi formu tabloları (Çanka Group projesi).",
    reps: [
      ["CG_ABF_Parsel_1042.xlsx", 210 * KB, 12, "document"], ["CG_ABF_Parsel_1043.xlsx", 215 * KB, 12, "document"],
      ["CG_ABF_Ozet_2026Q2.xlsx", 480 * KB, 30, "document"], ["canka_arazi_bilgi_formu_sablon.docx", 96 * KB, 120, "document"],
      ["CG_ABF_Parsel_1107_rev.xlsx", 220 * KB, 5, "document"], ["CG_ABF_Parsel_0988.xlsx", 205 * KB, 200, "document"],
      ["CG_ABF_Saha_Notlari_Haziran.docx", 140 * KB, 70, "document"],
    ],
    filler: (i) => [`CG_ABF_Parsel_${1000 + i * 3}.xlsx`, (180 + (i % 80)) * KB, 10 + i * 6, "document"],
  },
  {
    name: "Kira ve Konut Belgeleri", folder: "Sözleşmeler/Kira ve Konut Belgeleri", size: 12, dominant: "sözleşme", share: 0.58, years: [2024, 2026], named_by: "llm",
    reason: "Kira sözleşmesi sürümleri, ikametgah belgesi ve depozito dekontu aynı konutla ilgili.",
    reps: [
      ["kira_sozlesmesi_v3_final.pdf", 412 * KB, 32, "document"], ["kira_sozlesmesi_v2.pdf", 398 * KB, 60, "document"],
      ["kira_sozlesmesi_v1_taslak.docx", 120 * KB, 75, "document"], ["e-Devlet_Ikametgah_Belgesi.pdf", 120 * KB, 200, "document"],
      ["depozito_dekontu.pdf", 41 * KB, 58, "document"], ["ev_teslim_tutanagi.pdf", 380 * KB, 55, "document"],
    ],
    filler: (i) => [`konut_belge_${i + 1}.pdf`, (50 + i * 10) * KB, 300 + i * 40, "document"],
  },
  {
    name: "iPhone Fotoğrafları — Yaz 2026", folder: "Fotoğraflar/iPhone Fotoğrafları — Yaz 2026", size: 203, dominant: "fotoğraf", share: 1, years: [2026, 2026], named_by: "llm",
    reason: "IMG_ önekli HEIC dosyaları; EXIF tarihleri Temmuz–Ağustos 2026, tamamı iPhone 15 Pro.",
    reps: [["IMG_4821.HEIC", 3.4 * MB, 40, "image"], ["IMG_4822.HEIC", 3.1 * MB, 40, "image"], ["IMG_4850.HEIC", 2.9 * MB, 38, "image"], ["IMG_4903.HEIC", 3.6 * MB, 31, "image"], ["IMG_5010.HEIC", 3.2 * MB, 22, "image"]],
    filler: (i) => [`IMG_${4830 + i}.HEIC`, (2.5 + (i % 10) / 8) * MB, 20 + (i % 45), "image"],
  },
  {
    name: "Akademik Makaleler — Bilgi Erişimi", folder: "Raporlar/Akademik Makaleler — Bilgi Erişimi", size: 23, dominant: "rapor", share: 0.65, years: [2023, 2026], named_by: "llm",
    reason: "arXiv adlandırması; başlıklar retrieval / embedding / reranking konulu İngilizce makaleler.",
    reps: [["arxiv_2508.01234_retrieval.pdf", 2.1 * MB, 8, "document"], ["arxiv_2504.09876_colbert_v3.pdf", 1.8 * MB, 90, "document"], ["arxiv_2311.00112_embeddings_survey.pdf", 4.2 * MB, 400, "document"], ["rerankers_benchmark_2026.pdf", 1.1 * MB, 45, "document"]],
    filler: (i) => [`arxiv_${2301 + i * 13}.${String(1000 + i * 37).slice(0, 5)}.pdf`, (900 + (i % 5) * 400) * KB, 60 + i * 30, "document"],
  },
  {
    name: "Toplantı Notları ve Taslaklar", folder: "Not ve Taslaklar/Toplantı Notları ve Taslaklar", size: 19, dominant: "not_taslak", share: 0.84, years: [2026, 2026], named_by: "llm",
    reason: "Markdown ve metin notları; 'toplantı', 'gündem', 'aksiyon' sözcükleri baskın.",
    reps: [["toplanti_notlari_agustos.md", 8 * KB, 10, "document"], ["toplanti_notlari_temmuz.md", 7 * KB, 40, "document"], ["gundem_yatirimci_sunumu.md", 3 * KB, 26, "document"], ["aksiyonlar_q3.txt", 2 * KB, 12, "document"]],
    filler: (i) => [`not_${pad2(i + 1)}.md`, (1 + (i % 6)) * KB, 5 + i * 8, "document"],
  },
  {
    name: "Bodrum Tatil Videoları", folder: "Medya/Bodrum Tatil Videoları", size: 9, dominant: "medya", share: 1, years: [2026, 2026], named_by: "template",
    reason: "9 dosyanın tamamı video; adlarda 'bodrum' / 'tatil'.",
    reps: [["tatil_video_bodrum.mp4", 480 * MB, 70, "video"], ["bodrum_tekne_turu.mov", 820 * MB, 69, "video"], ["bodrum_gunbatimi.mp4", 210 * MB, 68, "video"]],
    filler: (i) => [`bodrum_${i + 1}.mp4`, (150 + i * 40) * MB, 66 + i, "video"],
  },
  {
    name: "Diğer", folder: "", size: 350, dominant: null, share: 0, years: null, named_by: "rule", noise: true,
    reason: "Belirgin bir kümeye girmeyen 350 dosya",
    reps: [["CV_Ayse_Demir_2026.pdf", 310 * KB, 50, "document"], ["logo_final_v7.svg", 30 * KB, 80, "image"], ["podcast_ep12.mp3", 55 * MB, 33, "audio"], ["Visual Studio Code.zip", 140 * MB, 120, "archive"], ["butce_2026.xlsx", 210 * KB, 12, "document"]],
    filler: (i) => [`dosya_${i + 1}.${["pdf", "zip", "txt", "csv", "jpg"][i % 5]}`, (10 + (i % 500)) * KB, 30 + i * 2, ["document", "archive", "document", "document", "image"][i % 5] as FileKind],
  },
];

let nextClusterId = 1;
const clusters: MockCluster[] = [];
/** Kökte zaten var olan klasörler (mkdir gerekmez). */
const EXISTING_DIRS = new Set(["Ekran Görüntüleri", "Sözleşmeler", "Fatura", "Raporlar", "Notlar", "Fotoğraflar"]);

/** Kümeleme: kök + kapsam için eski proposed/dismissed önerileri sil, yeni üret. */
function buildClusters(root_id: number, prefix: string): MockCluster[] {
  const p = prefix.replace(/^\/+|\/+$/g, "");
  for (let k = clusters.length - 1; k >= 0; k--) {
    if (clusters[k].root_id === root_id && (clusters[k].state === "proposed" || clusters[k].state === "dismissed")) clusters.splice(k, 1);
  }
  const base = p ? p + "/" : "";
  const out: MockCluster[] = [];
  for (const d of CLUSTER_DEFS) {
    const members: FileRow[] = d.reps.map(([rel, size, days, kind]) => orgRow(root_id, base + rel, size, ago(days), kind));
    for (let i = members.length; i < d.size; i++) {
      const [rel, size, days, kind] = d.filler(i);
      members.push(orgRow(root_id, base + rel, size, ago(days), kind));
    }
    out.push({
      id: nextClusterId++, root_id, prefix: p, name: d.name,
      folder: d.noise ? "" : (p ? `${p}/${d.folder}` : d.folder),
      reason: d.reason, members, dominant: d.dominant, share: d.share,
      year_min: d.years?.[0] ?? null, year_max: d.years?.[1] ?? null,
      noise: !!d.noise, named_by: d.named_by, state: "proposed", created_at: Date.now(),
    });
  }
  clusters.push(...out);
  return out;
}

function toProposal(c: MockCluster): Proposal {
  return {
    cluster_id: c.id, name: c.name, suggested_folder: c.folder, reason: c.reason, size: c.members.length,
    reps: c.members.slice(0, 10), dominant_category: c.dominant, dominant_share: c.share,
    year_min: c.year_min, year_max: c.year_max, noise: c.noise, named_by: c.named_by,
  };
}
function toClusterDto(c: MockCluster): ClusterDto {
  return {
    id: c.id, scope_root_id: c.root_id, scope_path: c.prefix || null, name: c.name, suggested_folder: c.folder || null,
    reason: c.reason, created_at: c.created_at, state: c.state, size: c.members.length, sample: c.members.slice(0, 6),
  };
}

/** İlerleme olaylarını setTimeout zinciriyle yayınla; son adım yayınlanınca çözülür. */
function emitProgress(steps: OrganizeProgress[], stepMs: number): Promise<void> {
  return new Promise((resolve) => {
    let i = 0;
    const tick = () => {
      if (i >= steps.length) { resolve(); return; }
      emit("organize-progress", steps[i++]);
      setTimeout(tick, stepMs * SLOW);
    };
    tick();
  });
}

const absPath = (f: FileRow) => `${f.root_path}/${f.rel_path}`;
let nextBatchSeq = 1;
const newBatchId = () => `b${Date.now()}-${(nextBatchSeq++).toString(36).padStart(4, "0")}`;

interface MockAction { id: number; kind: PlanAction["kind"]; src: string; dst: string | null; undone: boolean }
interface MockBatch { batch_id: string; applied_at: number; actions: MockAction[] }
let nextActionId = 1;
const batches: MockBatch[] = [];

function recordBatch(batch_id: string, applied_at: number, acts: Array<Pick<MockAction, "kind" | "src" | "dst"> & { undone?: boolean }>) {
  batches.push({ batch_id, applied_at, actions: acts.map((a) => ({ id: nextActionId++, kind: a.kind, src: a.src, dst: a.dst, undone: !!a.undone })) });
}

// Başlangıç batch'leri: taşıma (geri alınabilir), çöp (elle geri yükleme), kısmen ve tamamen geri alınmış
if (!FIRST_RUN) {
  const dl = "/Users/demo/Downloads";
  recordBatch("b1756400000000-0a1z", ago(2, 3), [
    { kind: "mkdir", src: `${dl}/Tablo ve Veriler`, dst: null },
    { kind: "mkdir", src: `${dl}/Tablo ve Veriler/Çanka Group — Arazi Bilgi Formları`, dst: null },
    ...Array.from({ length: 57 }, (_, i) => ({ kind: "move" as const, src: `${dl}/CG_ABF_Parsel_${1000 + i * 3}.xlsx`, dst: `${dl}/Tablo ve Veriler/Çanka Group — Arazi Bilgi Formları/CG_ABF_Parsel_${1000 + i * 3}.xlsx` })),
  ]);
  recordBatch("b1756050000000-7k2q", ago(6, 5), [
    { kind: "trash", src: `${dl}/IMG_4821 kopya.HEIC`, dst: null },
    { kind: "trash", src: `${dl}/Docker (1).dmg`, dst: null },
    { kind: "trash", src: `/Users/demo/Belgeler/KVKK_Aydinlatma_Metni kopya.pdf`, dst: null },
    { kind: "trash", src: `${dl}/Ekran Resmi 2026-08-28 14.32.11 (1).png`, dst: null },
  ]);
  recordBatch("b1755800000000-m3x8", ago(9, 1), [
    { kind: "mkdir", src: `${dl}/Fotoğraflar/iPhone Fotoğrafları — Yaz 2026`, dst: null },
    ...Array.from({ length: 30 }, (_, i) => ({ kind: "move" as const, src: `${dl}/IMG_${4700 + i}.HEIC`, dst: `${dl}/Fotoğraflar/iPhone Fotoğrafları — Yaz 2026/IMG_${4700 + i}.HEIC`, undone: i >= 18 })),
  ]);
  recordBatch("b1754850000000-q9r1", ago(20, 6), [
    { kind: "mkdir", src: `${dl}/Kurulum Dosyaları`, dst: null, undone: true },
    ...Array.from({ length: 12 }, (_, i) => ({ kind: "move" as const, src: `${dl}/app_${i}.dmg`, dst: `${dl}/Kurulum Dosyaları/app_${i}.dmg`, undone: true })),
  ]);
}

function toBatch(b: MockBatch): Batch {
  const kinds = new Map<string, number>();
  for (const a of b.actions) kinds.set(a.kind, (kinds.get(a.kind) ?? 0) + 1);
  return {
    batch_id: b.batch_id, applied_at: b.applied_at, count: b.actions.length, undone: b.actions.filter((a) => a.undone).length,
    kinds: Array.from(kinds.entries()), sample: b.actions.filter((a) => a.kind !== "mkdir").slice(0, 3).map((a) => a.src.split("/").pop()!),
  };
}

/** Plan: mkdir + move satırları; ad çakışmasında "(2)"; 1-2 atlanan. */
function buildPlan(selections: Selection[]): PlanSummary {
  const actions: PlanAction[] = [];
  const skipped: [string, string][] = [];
  const mkdirs = new Set<string>();
  const taken = new Set<string>();
  let root = "";
  for (const s of selections) {
    const c = clusters.find((x) => x.id === s.cluster_id);
    if (!c) throw new Error(`küme yok: ${s.cluster_id}`);
    const folder = (s.target_folder?.trim() || c.folder).replace(/^\/+|\/+$/g, "");
    if (!folder) throw new Error(`küme ${c.id} için hedef klasör boş`);
    root ||= rootPath(c.root_id);
    const dstDir = `${root}/${folder}`;
    for (const f of c.members) {
      const src = absPath(f);
      const srcDir = src.slice(0, src.lastIndexOf("/"));
      if (srcDir === dstDir) { skipped.push([src, "zaten hedef klasörde"]); continue; }
      // Gerçekçi atlamalar: plan doğrulaması sırasında değişmiş / kaybolmuş dosya
      if (f.name === "Docker.dmg") { skipped.push([src, "dosya yok"]); continue; }
      if (f.name === "CG_ABF_Parsel_1107_rev.xlsx") { skipped.push([src, "plan sonrası değişmiş"]); continue; }
      // Eksik ara dizinler için mkdir (köke kadar)
      const parts = folder.split("/");
      for (let i = 1; i <= parts.length; i++) {
        const rel = parts.slice(0, i).join("/");
        const dir = `${root}/${rel}`;
        if (EXISTING_DIRS.has(rel) || mkdirs.has(dir)) continue;
        mkdirs.add(dir);
        actions.push({ kind: "mkdir", src: dir, dst: null });
      }
      // Ad çakışması: "(2)" eki
      let dst = `${dstDir}/${f.name}`;
      const conflict = f.name === "Fatura_2026-08_Muhasebe.pdf" || f.name === "IMG_4821.HEIC";
      if (conflict || taken.has(dst)) {
        const dot = f.name.lastIndexOf(".");
        const stem = dot > 0 ? f.name.slice(0, dot) : f.name;
        const ext = dot > 0 ? f.name.slice(dot) : "";
        let n = 2;
        do { dst = `${dstDir}/${stem} (${n})${ext}`; n++; } while (taken.has(dst));
      }
      taken.add(dst);
      actions.push({ kind: "move", src, dst });
    }
  }
  if (!root) throw new Error("seçilen kümelerde dosya yok");
  return { batch_id: newBatchId(), root, moves: actions.filter((a) => a.kind === "move").length, mkdirs: mkdirs.size, actions, skipped };
}

// Yinelenen gruplar: birebir (hash) + sürüm aileleri (embedding + ad benzerliği)
let dupGroups: DupGroup[] | null = null;
function buildDupGroups(root_id: number | null, near: boolean): DupGroup[] {
  const dl = 1, bel = 2, prj = 3;
  const g = (kind: DupGroup["kind"], reason: string, rows: Array<[number, string, number, number, FileKind]>): DupGroup => {
    const files = rows.map(([r, rel, size, days, kind]) => orgRow(r, rel, size, ago(days), kind));
    const sorted = kind === "exact" ? files.sort((a, b) => a.mtime_ms - b.mtime_ms) : files.sort((a, b) => b.mtime_ms - a.mtime_ms);
    const total = sorted.reduce((a, f) => a + f.size, 0);
    const wasted = kind === "exact" ? total - sorted[0].size : total - Math.max(...sorted.map((f) => f.size));
    return { kind, files: sorted, reason, wasted_bytes: Math.round(wasted) };
  };
  const all: DupGroup[] = [
    g("exact", "blake3 karması birebir aynı (3,4 MB)", [[dl, "IMG_4821.HEIC", 3.4 * MB, 40, "image"], [dl, "IMG_4821 kopya.HEIC", 3.4 * MB, 12, "image"], [bel, "Fotoğraflar/2026-07_Kapadokya/IMG_4821.HEIC", 3.4 * MB, 45, "image"]]),
    g("exact", "blake3 karması birebir aynı (620 MB)", [[dl, "Docker.dmg", 620 * MB, 90, "installer"], [dl, "Docker (1).dmg", 620 * MB, 30, "installer"]]),
    g("exact", "blake3 karması birebir aynı (1,2 MB)", [[dl, "Ekran Resmi 2026-08-28 14.32.11.png", 1.2 * MB, 6, "image"], [dl, "Ekran Resmi 2026-08-28 14.32.11 (1).png", 1.2 * MB, 5, "image"], [bel, "Notlar/ekran.png", 1.2 * MB, 3, "image"]]),
    g("exact", "blake3 karması birebir aynı (180 KB)", [[dl, "KVKK_Aydinlatma_Metni.pdf", 180 * KB, 400, "document"], [bel, "Sözleşmeler/KVKK_Aydinlatma_Metni.pdf", 180 * KB, 380, "document"]]),
    g("exact", "blake3 karması birebir aynı (24 MB)", [[dl, "sunum_q3_yatirimci.pptx", 24 * MB, 25, "document"], [prj, "sunumlar/sunum_q3_yatirimci.pptx", 24 * MB, 24, "document"]]),
  ];
  if (near) {
    all.push(
      g("near_doc", "İçerik benzerliği 0,98 · ad benzerliği 0,91 (v1 / v2 / v3_final)", [[dl, "kira_sozlesmesi_v3_final.pdf", 412 * KB, 32, "document"], [dl, "kira_sozlesmesi_v2.pdf", 398 * KB, 60, "document"], [dl, "kira_sozlesmesi_v1_taslak.docx", 120 * KB, 75, "document"]]),
      g("near_doc", "İçerik benzerliği 0,97 · ad benzerliği 0,88 (rev1 / rev2 / final)", [[dl, "teklif_canka_group_rev2.docx", 1.1 * MB, 15, "document"], [dl, "teklif_canka_group_rev1.docx", 1.0 * MB, 28, "document"], [bel, "Teklifler/teklif_canka_group_final.docx", 1.15 * MB, 9, "document"]]),
      g("near_doc", "İçerik benzerliği 0,96 · ad benzerliği 0,84 (taslak / son)", [[prj, "analiz/rapor_satis_q2.docx", 640 * KB, 48, "document"], [prj, "analiz/rapor_satis_q2_taslak.docx", 590 * KB, 62, "document"]]),
    );
  }
  return all.filter((grp) => root_id == null || grp.files.some((f) => f.root_id === root_id));
}

const FAKE_DIRS =["/Users/demo/Masaüstü", "/Users/demo/Resimler", "/Volumes/Arşiv/2024", "/Users/demo/Müzik"];
let fakeDirIdx = 0;
export async function pickDirectoryMock(): Promise<string | null> {
  await sleep(250);
  const p = FAKE_DIRS[fakeDirIdx % FAKE_DIRS.length];
  fakeDirIdx++;
  return p;
}

type Handlers = { [K in CommandName]: (args: Commands[K]["args"]) => Promise<Commands[K]["result"]> | Commands[K]["result"] };

const handlers: Handlers = {
  async get_app_state(): Promise<AppState> {
    boot();
    await sleep(jitter(40));
    const profile = effectiveProfile();
    return {
      version: "0.1.0-mock",
      first_run: roots.length === 0,
      roots: [...roots],
      removing_root_ids: [...removing],
      default_ignore_globs: [...DEFAULT_IGNORE_GLOBS_MOCK],
      profile,
      profile_source: settings.profile_override ? "user" : "auto",
      models: modelsForProfile(profile === "klasik" ? "lite" : profile),
      models_ready: modelsReady(profile),
      sidecar_found: true,
      pdfium_found: !FIRST_RUN,
      ocr_found: true,
      ai,
      stats: stats(),
      queue: { ...queue },
      indexing,
      settings: { ...settings, extra_ignore_globs: [...settings.extra_ignore_globs] },
    };
  },
  async add_root({ path }): Promise<Root> {
    await sleep(120);
    const existing = roots.find((r) => r.path === path);
    if (existing) return existing;
    const root: Root = { id: nextRootId++, path, enabled: true, added_at: Date.now() };
    roots.push(root);
    emit("roots-changed", null);
    setTimeout(() => startIndexing(root.id, 1_200 + Math.round(Math.random() * 3000)), 400);
    return root;
  },
  async remove_root({ root_id }) {
    // Gerçek uygulama: süren tarama kesilir, kaldırma öne alınır; UI bu arada "Kaldırılıyor…" gösterir
    removing.add(root_id);
    if (indexTimer) { clearInterval(indexTimer); indexTimer = null; indexing = null; }
    emit("roots-changed", null);
    emit("index-progress", { phase: "remove", root_id, done: 0, total: 0, message: null });
    setTimeout(() => {
      const i = roots.findIndex((r) => r.id === root_id);
      if (i >= 0) roots.splice(i, 1);
      for (let k = files.length - 1; k >= 0; k--) if (files[k].row.root_id === root_id) files.splice(k, 1);
      removing.delete(root_id);
      emit("roots-changed", null);
      emit("stats-changed", stats());
      emit("index-progress", { phase: "idle", root_id: null, done: 0, total: 0, message: null });
    }, 1500 * SLOW);
    return null;
  },
  async db_cleanup() {
    indexing = { phase: "cleanup", root_id: null, done: 0, total: 0, message: null };
    emit("index-progress", indexing);
    setTimeout(() => {
      const purged = deletedRows;
      deletedRows = 0;
      indexing = null;
      emit("cleanup-done", { purged, before_bytes: 697 * MB, after_bytes: 310 * MB });
      emit("stats-changed", stats());
      emit("index-progress", { phase: "idle", root_id: null, done: 0, total: 0, message: null });
    }, 1800 * SLOW);
    return null;
  },
  async remote_status() { return { enabled: settings.remote_enabled, running: settings.remote_enabled, port: 7474, ips: ["192.168.1.20"], url: settings.remote_enabled ? "http://192.168.1.20:7474/#pair=mockqr" : null, devices: mockDevices, pair_code: settings.remote_enabled ? { code: "482913", name: "iPhone", expires_in: 95 } : null }; },
  async remote_revoke_device({ device_id }) { if (device_id == null) mockDevices.length = 0; else { const i = mockDevices.findIndex((d) => d.id === device_id); if (i >= 0) mockDevices.splice(i, 1); } return { enabled: settings.remote_enabled, running: settings.remote_enabled, port: 7474, ips: ["192.168.1.20"], url: "http://192.168.1.20:7474/", devices: mockDevices, pair_code: null }; },
  async chat_threads() { return [...mockThreads].sort((a, b) => b.updated_at - a.updated_at); },
  async chat_thread_messages({ thread_id }) { return [...(mockThreadMsgs.get(thread_id) ?? [])]; },
  async chat_thread_delete({ thread_id }) { const i = mockThreads.findIndex((t) => t.id === thread_id); if (i >= 0) mockThreads.splice(i, 1); mockThreadMsgs.delete(thread_id); return null; },
  async chat_ask({ request_id, question, file_id, thread_id }) {
    const t0 = performance.now();
    let sources: Hit[] = [];
    let text: string;
    if (file_id != null) {
      const f = files.find((x) => x.row.id === file_id);
      text = `${f?.title ?? f?.row.name ?? "Belge"} — kısa özet.\n• Belge ${f?.row.name} hakkında ana noktalar.\n• Tarih, taraf ve tutar bilgileri metinden.\n• Bu bir mock özetidir.`;
    } else {
      const r = await search(question, { limit: 4, mode: "fts" });
      sources = r.hits;
      text = sources.length
        ? `Bulduğum dosyalara göre: ${sources[0].file.name} en yakın kaynak [1]. ${sources[1] ? `Ayrıca ${sources[1].file.name} de ilgili görünüyor [2].` : ""} Ayrıntı için kaynak kartına tıkla.`
        : "Bu bilgiyi dosyalarda bulamadım.";
    }
    const words = text.split(" ");
    for (let i = 0; i < words.length; i++) {
      await sleep(35 * SLOW);
      if (cancelledChat === request_id) break;
      emit("chat-token", { request_id, delta: (i ? " " : "") + words[i] });
    }
    let tid = thread_id ?? 0;
    if (!tid) { tid = mockThreadSeq++; mockThreads.push({ id: tid, title: (question || "Özet").slice(0, 60), created_at: Date.now(), updated_at: Date.now() }); mockThreadMsgs.set(tid, []); }
    const th = mockThreads.find((t) => t.id === tid); if (th) th.updated_at = Date.now();
    const rows = mockThreadMsgs.get(tid) ?? [];
    rows.push({ id: rows.length + 1, role: "user", text: question || "Özetle", sources_json: null, file_id, created_at: Date.now() }, { id: rows.length + 2, role: "assistant", text, sources_json: sources.length ? JSON.stringify(sources) : null, file_id, created_at: Date.now() });
    mockThreadMsgs.set(tid, rows);
    return { answer: text, sources, mode: file_id != null ? "summary" : "answer", ms: Math.round(performance.now() - t0), thread_id: tid, chunks: 0 };
  },
  async chat_cancel({ request_id }) { cancelledChat = request_id; return null; },
  async pause_indexing() {
    if (indexTimer) { clearInterval(indexTimer); indexTimer = null; }
    indexing = { phase: "paused", root_id: null, done: 0, total: 0, message: null };
    emit("index-progress", indexing);
    return null;
  },
  async resume_indexing() {
    startIndexing(null, 3_000);
    return null;
  },
  async rescan({ root_id }) {
    await sleep(60);
    startIndexing(root_id, root_id == null ? 10_220 : 2_400);
    return null;
  },
  search: ({ query, opts }) => search(query, opts),
  async get_preview({ file_id }): Promise<Preview> {
    await sleep(jitter(45));
    const f = files.find((x) => x.row.id === file_id);
    if (!f) throw new Error(`Dosya bulunamadı: ${file_id}`);
    const labels: Label[] = [];
    if (f.user) labels.push(f.user);
    if (f.base) labels.push(f.base);
    return {
      file: f.row,
      title: f.title,
      text_excerpt: f.text ? f.text.slice(0, 600) : null,
      lang: f.lang,
      page_count: f.pages,
      exif: f.exif,
      labels,
      has_embedding: f.row.id % 7 !== 0,
      image_src: f.row.kind === "image" ? fakeImage(f) : null,
    };
  },
  async open_file({ path }) { console.info("[mock] open_file", path); return null; },
  async reveal_file({ path }) { console.info("[mock] reveal_file", path); return null; },
  async list_folder({ root_id, prefix }): Promise<FolderListing> {
    await sleep(jitter(40));
    const root = roots.find((r) => r.id === root_id);
    if (!root) throw new Error(`Kök bulunamadı: ${root_id}`);
    const p = prefix.replace(/^\/+|\/+$/g, "");
    const base = p ? p + "/" : "";
    const dirs = new Map<string, number>();
    const under: MockFile[] = [];
    for (const f of files) {
      if (f.row.root_id !== root_id) continue;
      if (!f.row.rel_path.startsWith(base)) continue;
      const rest = f.row.rel_path.slice(base.length);
      const slash = rest.indexOf("/");
      if (slash < 0) under.push(f);
      else { const d = rest.slice(0, slash); dirs.set(d, (dirs.get(d) ?? 0) + 1); }
    }
    return {
      root, prefix: p,
      dirs: Array.from(dirs.entries()).sort((a, b) => a[0].localeCompare(b[0], "tr")).map(([name, n]) => ({ name, rel_path: base + name, file_count: n })),
      files: under.sort((a, b) => a.row.name.localeCompare(b.row.name, "tr")).map((f) => toHit(f)),
    };
  },
  async label_counts(): Promise<[string, number][]> {
    await sleep(jitter(20));
    const m = new Map<string, number>();
    for (const f of files) { const l = effectiveLabel(f); if (l) m.set(l.category, (m.get(l.category) ?? 0) + 1); }
    return Array.from(m.entries()).sort((a, b) => b[1] - a[1]);
  },
  async get_settings(): Promise<Settings> { await sleep(20); return { ...settings, extra_ignore_globs: [...settings.extra_ignore_globs] }; },
  async set_settings({ settings: s }) {
    await sleep(30);
    const profileChanged = s.profile_override !== settings.profile_override || s.ai_enabled !== settings.ai_enabled;
    Object.assign(settings, s, { extra_ignore_globs: [...s.extra_ignore_globs] });
    if (profileChanged) startAi();
    return null;
  },
  async models_download() {
    const profile = effectiveProfile() === "klasik" ? "lite" : effectiveProfile();
    const missing = MODEL_DEFS.filter((m) => m.profiles.includes(profile) && modelStatus.get(m.id) !== "Ok");
    (async () => {
      for (const m of missing) {
        const total = m.size_mb * MB;
        let downloaded = 0;
        while (downloaded < total) {
          await sleep(180);
          downloaded = Math.min(total, downloaded + total * (0.06 + Math.random() * 0.06));
          const p: ModelsProgress = { id: m.id, downloaded: Math.round(downloaded), total, done: downloaded >= total, error: null };
          emit("models-progress", p);
        }
        modelStatus.set(m.id, "Ok");
      }
      startAi();
    })();
    return null;
  },
  async models_status(): Promise<ModelInfo[]> { await sleep(30); return modelsForProfile(effectiveProfile() === "klasik" ? "lite" : effectiveProfile()); },
  async ai_restart() { await sleep(60); startAi(); return null; },
  async set_user_label({ file_id, category }) {
    await sleep(40);
    const f = files.find((x) => x.row.id === file_id);
    if (!f) throw new Error(`Dosya bulunamadı: ${file_id}`);
    f.user = category ? { file_id, category, confidence: 1, source: "user", entities_json: null } : null;
    emit("stats-changed", stats());
    return null;
  },

  // ---- Faz 4: Düzenle ----
  async organize_propose({ root_id, prefix }): Promise<Proposal[]> {
    if (!roots.some((r) => r.id === root_id)) throw new Error(`Kök bulunamadı: ${root_id}`);
    if (embeddings === 0) throw new Error("Embedding yok: önce indeksleme ve AI aşaması gerekli");
    // cluster: 120'lik adımlarla; name: küme başına (LLM varsa yavaş); done
    const total = CLUSTER_DEFS.reduce((a, d) => a + d.size, 0);
    const steps: OrganizeProgress[] = [];
    for (let d = 0; d < total; d += 120) steps.push({ phase: "cluster", done: d, total });
    steps.push({ phase: "cluster", done: total, total });
    await emitProgress(steps, 150);
    const built = buildClusters(root_id, prefix);
    const llmNames = ai.state === "ready" && effectiveProfile() !== "ultralite";
    if (!llmNames) for (const c of built) if (c.named_by === "llm") c.named_by = "template";
    const named = built.filter((c) => !c.noise).length;
    const nameSteps: OrganizeProgress[] = [];
    for (let i = 0; i <= named; i++) nameSteps.push({ phase: "name", done: i, total: named });
    await emitProgress(nameSteps, llmNames ? 300 : 30);
    emit("organize-progress", { phase: "done", done: built.length, total: built.length });
    return built.map(toProposal);
  },
  async organize_plan({ selections }): Promise<PlanSummary> {
    await sleep(jitter(140));
    return buildPlan(selections);
  },
  async organize_apply({ selections }): Promise<ApplyOut> {
    await sleep(jitter(500));
    const plan = buildPlan(selections);
    const skipped: [string, string][] = [...plan.skipped];
    // Uygulama sırasında bir satır daha düşsün (hedef dolu)
    const acts = plan.actions.filter((a) => {
      if (a.kind === "move" && a.src.endsWith("bodrum_tekne_turu.mov")) { skipped.push([a.src, "hedef geçersiz veya dolu"]); return false; }
      return true;
    });
    recordBatch(plan.batch_id, Date.now(), acts);
    for (const s of selections) { const c = clusters.find((x) => x.id === s.cluster_id); if (c) c.state = "applied"; }
    emit("stats-changed", stats());
    return { batch_id: plan.batch_id, applied: acts.length, moved: acts.length, skipped };
  },
  async clusters_list({ root_id, cluster_state }): Promise<ClusterDto[]> {
    await sleep(jitter(40));
    return clusters.filter((c) => (root_id == null || c.root_id === root_id) && (cluster_state == null || c.state === cluster_state)).map(toClusterDto);
  },
  async cluster_update({ cluster_id, name, suggested_folder }) {
    await sleep(30);
    const c = clusters.find((x) => x.id === cluster_id);
    if (!c) throw new Error(`küme yok: ${cluster_id}`);
    if (name != null && name.trim()) c.name = name.trim();
    if (suggested_folder != null) c.folder = suggested_folder.split(/[/\\]/).map((s) => s.trim()).filter((s) => s && s !== "." && s !== "..").join("/");
    return null;
  },
  async cluster_set_state({ cluster_id, cluster_state }) {
    await sleep(30);
    const c = clusters.find((x) => x.id === cluster_id);
    if (!c) throw new Error(`küme yok: ${cluster_id}`);
    c.state = cluster_state;
    return null;
  },
  async cluster_members({ cluster_id }: { cluster_id: number }): Promise<FileRow[]> {
    const c = (await this.clusters_list({ root_id: null, cluster_state: null })).find((x) => x.id === cluster_id);
    return c ? c.sample : [];
  },
  async cluster_remove_member({ cluster_id, file_id }) {
    await sleep(30);
    const c = clusters.find((x) => x.id === cluster_id);
    if (!c) throw new Error(`küme yok: ${cluster_id}`);
    c.members = c.members.filter((f) => f.id !== file_id);
    return null;
  },

  // ---- Faz 4: Yinelenenler ----
  async dupes_find({ root_id, near }): Promise<DupGroup[]> {
    const total = files.filter((f) => root_id == null || f.row.root_id === root_id).length * 40 + 800;
    const hashSteps: OrganizeProgress[] = [];
    for (let d = 0; d < total; d += Math.round(total / 9)) hashSteps.push({ phase: "hash", done: d, total });
    hashSteps.push({ phase: "hash", done: total, total });
    await emitProgress(hashSteps, 170);
    if (near) {
      const docs = Math.round(total / 6);
      const simSteps: OrganizeProgress[] = [];
      for (let d = 0; d < docs; d += Math.round(docs / 5)) simSteps.push({ phase: "similar", done: d, total: docs });
      simSteps.push({ phase: "similar", done: docs, total: docs });
      await emitProgress(simSteps, 220);
    }
    dupGroups = buildDupGroups(root_id, near);
    emit("organize-progress", { phase: "done", done: dupGroups.length, total: dupGroups.length });
    return dupGroups.map((g) => ({ ...g, files: [...g.files] }));
  },
  async dupes_trash({ paths }): Promise<ApplyOut> {
    await sleep(jitter(300));
    if (!paths.length) throw new Error("dosya seçilmedi");
    const skipped: [string, string][] = [];
    const acts: Array<Pick<MockAction, "kind" | "src" | "dst">> = [];
    for (const p of paths) {
      if (p.endsWith("Docker (1).dmg")) { skipped.push([p, "dosya artık yok"]); continue; }
      acts.push({ kind: "trash", src: p, dst: null });
    }
    const batch_id = newBatchId();
    recordBatch(batch_id, Date.now(), acts);
    const gone = new Set(paths.filter((p) => !skipped.some(([s]) => s === p)));
    if (dupGroups) dupGroups = dupGroups.map((g) => ({ ...g, files: g.files.filter((f) => !gone.has(absPath(f))) })).filter((g) => g.files.length > 1);
    emit("stats-changed", stats());
    return { batch_id, applied: acts.length, moved: acts.length, skipped };
  },

  // ---- Faz 4: Geri al ----
  async undo_list({ limit }): Promise<Batch[]> {
    await sleep(jitter(40));
    return [...batches].sort((a, b) => b.applied_at - a.applied_at).slice(0, limit ?? 50).map(toBatch);
  },
  async undo_apply({ batch_id }): Promise<ApplyOut> {
    await sleep(jitter(400));
    const b = batches.find((x) => x.batch_id === batch_id);
    if (!b) throw new Error(`batch yok: ${batch_id}`);
    const pending = b.actions.filter((a) => !a.undone);
    if (!pending.length) throw new Error(`geri alınacak işlem yok: ${batch_id}`);
    const skipped: [string, string][] = [];
    let applied = 0;
    for (const a of [...pending].reverse()) {
      if (a.kind === "trash") { skipped.push([a.src, "çöp kutusundan elle geri yükleyin"]); continue; }
      if (a.kind === "move" && a.dst?.endsWith("CG_ABF_Parsel_1042.xlsx")) { skipped.push([a.dst, "kaynakta başka dosya var"]); continue; }
      a.undone = true;
      applied++;
    }
    emit("stats-changed", stats());
    return { batch_id, applied, moved: applied, skipped };
  },
};

export async function callMock<K extends CommandName>(name: K, args: Commands[K]["args"]): Promise<Commands[K]["result"]> {
  const h = handlers[name] as (a: Commands[K]["args"]) => Promise<Commands[K]["result"]> | Commands[K]["result"];
  return h(args);
}
