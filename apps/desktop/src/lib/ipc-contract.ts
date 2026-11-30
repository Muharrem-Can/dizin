/**
 * Dizin IPC sözleşmesi (Faz 3). Rust tarafı (src-tauri/src/commands.rs) bu tiplere birebir uyar.
 * Tüm komutlar `invoke(name, args)`; tüm olaylar `listen(name, cb)`. Alan adları snake_case (serde varsayılanı).
 */

export type Profile = "klasik" | "ultralite" | "lite" | "plus";
export type FileKind = "document" | "image" | "video" | "audio" | "code" | "archive" | "installer" | "other";
export type LabelSource = "rule" | "llm" | "user";

export interface Root { id: number; path: string; enabled: boolean; added_at: number }

export interface FileRow {
  id: number; root_id: number; root_path: string; rel_path: string; name: string;
  ext: string | null; size: number; mtime_ms: number; kind: FileKind; status: string; error: string | null;
}

export interface Label { file_id: number; category: string; confidence: number; source: LabelSource; entities_json: string | null }

export interface Hit {
  file: FileRow;
  title: string | null;
  snippet: string | null;
  score: number;
  rank_fts: number | null;
  rank_vec: number | null;
  label: Label | null;          // effective: user > llm > rule
}

export type ChipKind = "ext" | "kind" | "date" | "size" | "path" | "category";
export interface Chip { kind: ChipKind; label: string; source: string }

export interface SearchResponse {
  query: string;
  text: string;            // filtre ifadeleri çıkarılmış anlamsal metin
  chips: Chip[];
  mode: "fts" | "hybrid" | "list";
  hits: Hit[];
  ms: number;
}

export interface SearchOpts {
  limit?: number;          // varsayılan 50
  mode?: "auto" | "fts" | "hybrid";   // auto: AI hazırsa hibrit, değilse fts
  typing?: boolean;        // true: son token önek eşleşir (yazma anı)
  exclude_chips?: number[]; // kullanıcının kaldırdığı çip indeksleri (source metni sorguya geri eklenir)
  category?: string | null; // kenar çubuğundan seçilen etiket: sorgu metninden bağımsız kesin filtre (metindeki kategori ipuçları sözcük olarak geri döner)
}

export interface ModelInfo { id: string; role: "embedding" | "chat"; file: string; size_mb: number; status: "Ok" | "Missing" | "SizeMismatch" | "HashMismatch" }

export type AiState = { state: "off" | "starting" | "ready" | "stopped" | "error"; profile: Profile; message: string | null };

export interface QueueCounts { extract: number; embed: number; label: number }

export interface Stats {
  roots: number; files_total: number; total_bytes: number; embeddings: number; labels: number;
  files_by_kind: [string, number][]; files_by_status: [string, number][]; db_bytes: number;
}

export interface AppState {
  version: string;
  first_run: boolean;         // kök yok
  roots: Root[];
  profile: Profile;
  profile_source: "auto" | "user";
  models: ModelInfo[];
  models_ready: boolean;      // profil için tüm modeller var
  sidecar_found: boolean;
  pdfium_found: boolean;
  ocr_found: boolean;         // dizin-ocr yardımcısı (yalnızca macOS)
  ai: AiState;
  stats: Stats;
  queue: QueueCounts;
  indexing: IndexProgress | null;
  removing_root_ids: number[];  // Kaldırılması istenmiş, henüz silinmemiş kökler
  default_ignore_globs: string[]; // Ayarlar › "Varsayılanlara dön" (Rust `DEFAULT_USER_IGNORE_GLOBS`)   // sürüyorsa
  settings: Settings;
}

export interface Settings {
  profile_override: Profile | null;   // null = otomatik
  ai_enabled: boolean;
  watch_enabled: boolean;
  extra_ignore_globs: string[];      // kullanıcı listesi; ilk açılışta DEFAULT_IGNORE_GLOBS tohumlanır, satır silinebilir
  language: "tr" | "en";
  battery_pause: boolean;
  ignore_seed: number;               // tohum sürümü (Rust `IGNORE_SEED`); UI dokunmaz
  ai_intensity: "low" | "balanced" | "high"; // AI yükü: eşzamanlılık + görev döngüsü
  ai_only_when_idle: boolean;        // 2 dk girdi yoksa çalışır, kullanıcı dönünce parti sonunda durur
  ocr_enabled: boolean;              // görsellerde yazı tanıma (macOS Apple Vision); metin arama + etiketlemeye girer
  ocr_seed: number;                  // var olan görseller bir kez kuyruğa alındı mı; UI dokunmaz
  remote_enabled: boolean;           // telefondan bağlanma (yerel ağ HTTP servisi); cihaz anahtarları ayarlarda değil (Rust meta)
  remote_port: number;
}

export interface Preview {
  file: FileRow;
  title: string | null;
  text_excerpt: string | null;
  lang: string | null;
  page_count: number | null;
  exif: Record<string, unknown> | null;
  labels: Label[];
  has_embedding: boolean;
  image_src: string | null;     // görselse asset URL (convertFileSrc), değilse null
}

export interface FolderEntry { name: string; rel_path: string; file_count: number }
export interface FolderListing { root: Root; prefix: string; dirs: FolderEntry[]; files: Hit[] }

// ---- olaylar ----
export interface IndexProgress {
  phase: "scan" | "extract" | "embed" | "label" | "remove" | "cleanup" | "paused" | "idle" | "error"; // remove: kök siliniyor; cleanup: depolama temizliği; paused: kullanıcı durdurdu
  root_id: number | null;
  done: number;
  total: number;
  message: string | null;
}
/** `cleanup-done` olayı: temizlik sonucu. */
export interface CleanupResult { purged: number; before_bytes: number; after_bytes: number }
/** Sohbet (Faz 6): soru → hibrit arama kaynakları → yerel LLM akışlı yanıt. */
export interface ChatTurn { role: "user" | "assistant"; text: string }
export interface ChatAnswer { answer: string; sources: Hit[]; mode: "answer" | "summary" | "no_ai"; ms: number; thread_id: number; chunks: number }
export interface ChatToken { request_id: number; delta: string }
export interface ChatProgress { request_id: number; step: number; total: number } // uzun belge: bölüm ilerlemesi
export interface ChatThread { id: number; title: string; created_at: number; updated_at: number }
export interface ChatMessageRow { id: number; role: "user" | "assistant"; text: string; sources_json: string | null; file_id: number | null; created_at: number }
/** Telefondan bağlanma (yerel ağ servisi). QR yalnızca adres; eşleşme bilgisayar ekranındaki 6 haneli kodla. */
export interface RemoteDeviceInfo { id: string; name: string; created_at: number; last_seen: number }
export interface RemotePairCode { code: string; name: string; expires_in: number }
export interface RemoteStatus { enabled: boolean; running: boolean; port: number; ips: string[]; url: string | null; devices: RemoteDeviceInfo[]; pair_code: RemotePairCode | null }
export interface RemotePairEvent { code: string; name: string; expires_in: number }
export interface ModelsProgress { id: string; downloaded: number; total: number | null; done: boolean; error: string | null }

export const EVENTS = {
  indexProgress: "index-progress",   // payload: IndexProgress
  aiStatus: "ai-status",             // payload: AiState
  modelsProgress: "models-progress", // payload: ModelsProgress
  rootsChanged: "roots-changed",     // payload: null
  statsChanged: "stats-changed",     // payload: Stats (indeksleme adımlarından sonra seyrek)
  organizeProgress: "organize-progress", // payload: OrganizeProgress (Düzenle/Yinelenenler uzun işleri)
  cleanupDone: "cleanup-done",       // payload: CleanupResult
  chatToken: "chat-token",           // payload: ChatToken (akışlı yanıt parçası)
  chatProgress: "chat-progress",     // payload: ChatProgress
  remotePair: "remote-pair",         // payload: RemotePairEvent (telefon eşleşme kodu; bilgisayar ekranında gösterilir)
  remoteDevicesChanged: "remote-devices-changed", // payload: null
} as const;

// ---- Faz 4: Düzenle / Yinelenenler / Geri al ----
export interface OrganizeProgress { phase: "cluster" | "name" | "hash" | "similar" | "done"; done: number; total: number }

/** Kümeleme önerisi (organize_propose sonucu; aynı zamanda clusters tablosuna 'proposed' yazılır). */
export interface Proposal {
  cluster_id: number;
  name: string;
  suggested_folder: string;     // köke göre; noise'da ""
  reason: string;
  size: number;
  reps: FileRow[];              // centroid'e en yakın ≤ 10 temsilci
  dominant_category: string | null;
  dominant_share: number;       // 0..1
  year_min: number | null;
  year_max: number | null;
  noise: boolean;               // "Diğer" kümesi: taşıma önerilmez
  named_by: "llm" | "template" | "rule";
}

export interface ClusterRow {
  id: number; scope_root_id: number | null; scope_path: string | null; name: string | null; suggested_folder: string | null;
  reason: string | null; created_at: number; state: "proposed" | "accepted" | "dismissed" | "applied"; size: number;
}
export interface ClusterDto extends ClusterRow { sample: FileRow[] }   // ilk 6 üye

export interface Selection { cluster_id: number; target_folder: string | null }  // null → kümenin önerisi
export interface PlanAction { kind: "move" | "rename" | "mkdir" | "trash"; src: string; dst: string | null }
export interface PlanSummary { batch_id: string; root: string; moves: number; mkdirs: number; actions: PlanAction[]; skipped: [string, string][] }
export interface ApplyOut { batch_id: string; applied: number; moved: number /* mkdir hariç */; skipped: [string, string][] }

export interface DupGroup { kind: "exact" | "near_doc"; files: FileRow[]; reason: string; wasted_bytes: number }  // files: exact → en eski önce; near_doc → en yeni önce
export interface Batch { batch_id: string; applied_at: number; count: number; undone: number; kinds: [string, number][]; sample: string[] }

// ---- komutlar (isim → (args, dönüş)) ----
export interface Commands {
  get_app_state: { args: Record<string, never>; result: AppState };
  add_root: { args: { path: string }; result: Root };              // arka planda tarama başlar
  remove_root: { args: { root_id: number }; result: null };
  rescan: { args: { root_id: number | null }; result: null };       // null = tüm kökler
  pause_indexing: { args: Record<string, never>; result: null };    // süren geçişi keser, otomatik işleri bekletir
  resume_indexing: { args: Record<string, never>; result: null };   // tam geçişle sürdürür
  db_cleanup: { args: Record<string, never>; result: null };
  chat_ask: { args: { request_id: number; question: string; history: ChatTurn[]; file_id: number | null; thread_id: number | null }; result: ChatAnswer }; // file_id: özet/belge sorusu; thread_id null = yeni konu
  chat_threads: { args: Record<string, never>; result: ChatThread[] };
  remote_status: { args: Record<string, never>; result: RemoteStatus };                       // telefondan bağlanma durumu (QR adresi, cihazlar, süren kod)
  remote_revoke_device: { args: { device_id: string | null }; result: RemoteStatus };         // cihazı çıkar (null = tümü)
  chat_thread_messages: { args: { thread_id: number }; result: ChatMessageRow[] };
  chat_thread_delete: { args: { thread_id: number }; result: null };
  chat_cancel: { args: { request_id: number }; result: null };        // silinmiş satırlar + FTS optimize + WAL + VACUUM; `cleanup-done` olayı
  search: { args: { query: string; opts: SearchOpts }; result: SearchResponse };
  get_preview: { args: { file_id: number }; result: Preview };
  open_file: { args: { path: string }; result: null };
  reveal_file: { args: { path: string }; result: null };
  list_folder: { args: { root_id: number; prefix: string }; result: FolderListing };
  label_counts: { args: Record<string, never>; result: [string, number][] };
  get_settings: { args: Record<string, never>; result: Settings };
  set_settings: { args: { settings: Settings }; result: null };
  models_download: { args: Record<string, never>; result: null };  // arka plan; models-progress olayları
  models_status: { args: Record<string, never>; result: ModelInfo[] };
  ai_restart: { args: Record<string, never>; result: null };
  set_user_label: { args: { file_id: number; category: string | null }; result: null }; // null = kullanıcı etiketini kaldır
  // Faz 4
  organize_propose: { args: { root_id: number; prefix: string; min_cluster_size: number | null }; result: Proposal[] }; // uzun: organize-progress olayları (cluster → name → done); eski proposed/dismissed öneriler silinir
  organize_plan: { args: { selections: Selection[] }; result: PlanSummary };     // önizleme; dosya taşımaz
  organize_apply: { args: { selections: Selection[] }; result: ApplyOut };      // plan + uygula; kümeler 'applied'; stats-changed
  clusters_list: { args: { root_id: number | null; cluster_state: string | null }; result: ClusterDto[] };
  cluster_update: { args: { cluster_id: number; name: string | null; suggested_folder: string | null }; result: null };
  cluster_set_state: { args: { cluster_id: number; cluster_state: "proposed" | "accepted" | "dismissed" }; result: null };
  cluster_remove_member: { args: { cluster_id: number; file_id: number }; result: null };
  cluster_members: { args: { cluster_id: number }; result: FileRow[] };   // tüm üyeler, centroid'e yakınlık sırasıyla
  dupes_find: { args: { root_id: number | null; near: boolean }; result: DupGroup[] };   // uzun: organize-progress (hash → similar → done)
  dupes_trash: { args: { paths: string[] }; result: ApplyOut };                           // mutlak yollar; çöp kutusuna; geri alma listesinde görünür (elle geri yükleme)
  undo_list: { args: { limit: number | null }; result: Batch[] };
  undo_apply: { args: { batch_id: string }; result: ApplyOut };
}

export type CommandName = keyof Commands;

/** Kategori adları (dizin_core::Category::as_str) ve görünen adları. */
export const CATEGORIES: { id: string; tr: string; en: string }[] = [
  { id: "sözleşme", tr: "Sözleşmeler", en: "Contracts" },
  { id: "mevzuat_talimat", tr: "Mevzuat ve Talimatlar", en: "Regulations" },
  { id: "dilekçe_yazışma", tr: "Dilekçe ve Yazışmalar", en: "Petitions & Letters" },
  { id: "fatura_dekont", tr: "Fatura ve Dekontlar", en: "Invoices & Receipts" },
  { id: "kimlik_resmi_belge", tr: "Kimlik ve Resmi Belgeler", en: "ID & Official Documents" },
  { id: "rapor", tr: "Raporlar", en: "Reports" },
  { id: "rehber_kılavuz", tr: "Rehber ve Kılavuzlar", en: "Guides" },
  { id: "sunum", tr: "Sunumlar", en: "Presentations" },
  { id: "tablo_veri", tr: "Tablo ve Veriler", en: "Spreadsheets & Data" },
  { id: "kaynak_kod", tr: "Kaynak Kod", en: "Source Code" },
  { id: "tasarım", tr: "Tasarım Dosyaları", en: "Design Files" },
  { id: "fotoğraf", tr: "Fotoğraflar", en: "Photos" },
  { id: "görsel", tr: "Görseller", en: "Images" },
  { id: "ekran_görüntüsü", tr: "Ekran Görüntüleri", en: "Screenshots" },
  { id: "kurulum_dosyası", tr: "Kurulum Dosyaları", en: "Installers" },
  { id: "arşiv", tr: "Arşivler", en: "Archives" },
  { id: "medya", tr: "Medya", en: "Media" },
  { id: "not_taslak", tr: "Not ve Taslaklar", en: "Notes & Drafts" },
  { id: "diğer", tr: "Diğer", en: "Other" },
];

/** Mock için Rust `dizin_scan::DEFAULT_USER_IGNORE_GLOBS` kopyası (kısaltılmış); gerçek uygulama listeyi `AppState.default_ignore_globs` ile verir. */
export const DEFAULT_IGNORE_GLOBS_MOCK = ["*.js", "*.mjs", "*.jsx", "*.ts", "*.tsx", "*.vue", "*.php", "*.py", "*.rb", "*.go", "*.rs", "*.java", "*.kt", "*.swift", "*.c", "*.h", "*.cpp", "*.cs", "*.sh", "*.css", "*.scss", "*.sql", "*.map", "*.yml", "*.yaml", "*.toml", "*.ini", "*.log", "Makefile", "Dockerfile"];
