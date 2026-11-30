//! Dizin indeks deposu: SQLite (WAL) + FTS5 external content + sqlite-vec (spec v0.2 §7).
//! Tek yazıcı bağlantı; okuma için `Index::open` ile ek bağlantılar açılabilir (WAL).

pub mod snippet;

use anyhow::{Context, Result, bail};
use dizin_core::text::{fold_stem, nfc, tr_fold, truncate_chars};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const MIGRATIONS: &[(i32, &str)] = &[(1, include_str!("../migrations/0001_init.sql")), (2, include_str!("../migrations/0002_jobs_file_id.sql")), (3, include_str!("../migrations/0003_chat.sql")), (4, include_str!("../migrations/0004_doc_facts.sql"))];
pub const EXCERPT_MAX_CHARS: usize = 4000;
pub const JOB_LEASE_MS: i64 = 60_000;
pub const JOB_MAX_ATTEMPTS: i64 = 3;
/// AND sorgusu bu kadar sonuçtan azını bulursa OR ile tamamlanır (1 = yalnızca hiç sonuç yoksa).
pub const OR_FALLBACK_MIN_HITS: usize = 1;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

static VEC_REGISTERED: OnceLock<bool> = OnceLock::new();

/// sqlite-vec'i süreç genelinde bir kez auto-extension olarak kaydeder (rusqlite bundled ile).
fn register_sqlite_vec() -> bool {
    *VEC_REGISTERED.get_or_init(|| {
        // SAFETY: sqlite-vec README'deki resmi kayıt biçimi; işaretçi tipi sqlite3_auto_extension imzasına dönüştürülür.
        #[allow(clippy::missing_transmute_annotations)]
        unsafe {
            rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ()))) == rusqlite::ffi::SQLITE_OK
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Root {
    pub id: i64,
    pub path: String,
    pub enabled: bool,
    pub added_at: i64,
}

/// Tarayıcıdan gelen dosya bilgisi (dizin-scan::FileMeta ile birebir; katman bağımlılığı olmasın diye ayrı tip).
#[derive(Debug, Clone)]
pub struct FileInput<'a> {
    pub rel_path: &'a str,
    pub name: &'a str,
    pub ext: Option<&'a str>,
    pub size: u64,
    pub mtime_ms: i64,
    pub ctime_ms: Option<i64>,
    pub inode: Option<u64>,
    pub kind: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upsert {
    Inserted(i64),
    Changed(i64),
    Unchanged(i64),
}

impl Upsert {
    pub fn id(self) -> i64 {
        match self {
            Upsert::Inserted(i) | Upsert::Changed(i) | Upsert::Unchanged(i) => i,
        }
    }
    pub fn needs_extract(self) -> bool {
        !matches!(self, Upsert::Unchanged(_))
    }
}

#[derive(Debug, Clone, Default)]
pub struct ContentInput {
    pub title: Option<String>,
    pub text_excerpt: Option<String>,
    pub page_count: Option<i64>,
    pub lang: Option<String>,
    pub exif_json: Option<String>,
    pub phash: Option<Vec<u8>>,
    pub content_hash: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileRow {
    pub id: i64,
    pub root_id: i64,
    pub root_path: String,
    pub rel_path: String,
    pub name: String,
    pub ext: Option<String>,
    pub size: u64,
    pub mtime_ms: i64,
    pub kind: String,
    pub status: String,
    pub error: Option<String>,
}

impl FileRow {
    /// Mutlak yol. Windows'ta 240 karakteri aşan yollara `\\?\` öneki eklenir (spec §12: Downloads'ta bile 260 sınırı aşılıyor).
    pub fn abs_path(&self) -> PathBuf {
        let p = Path::new(&self.root_path).join(&self.rel_path);
        #[cfg(windows)]
        {
            let s = p.to_string_lossy();
            if s.len() > 240 && !s.starts_with("\\\\?\\") {
                return PathBuf::from(format!("\\\\?\\{}", s.replace('/', "\\")));
            }
        }
        p
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchFilters {
    pub ext: Vec<String>,
    pub kinds: Vec<String>,
    pub modified_after_ms: Option<i64>,
    pub modified_before_ms: Option<i64>,
    pub size_min: Option<u64>,
    pub size_max: Option<u64>,
    /// Katlanmış yol öneki (tr_fold), örn. "belgeler/faturalar"
    pub path_prefix_fold: Option<String>,
    pub root_id: Option<i64>,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
#[derive(Default)]
pub struct SearchOptions {
    /// Son token önek eşleşsin (yazma anı). Tam sorguda false.
    pub prefix_last: bool,
    /// AND sonuç vermezse en uzun 3 kökle OR (Klasik profil için).
    pub or_fallback: bool,
}


#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub file: FileRow,
    pub title: Option<String>,
    /// FTS5 bm25: küçük = iyi (negatif). Filtre-only listelemede 0.
    pub bm25: f64,
    pub snippet: Option<String>,
}

/// `cleanup` sonucu (UI toast: "312 MB boşaltıldı, 94.082 kayıt silindi").
#[derive(Debug, Clone, Serialize)]
pub struct CleanupReport {
    pub purged: usize,
    pub before_bytes: u64,
    pub after_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatThread {
    pub id: i64,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessageRow {
    pub id: i64,
    pub role: String,
    pub text: String,
    pub sources_json: Option<String>,
    pub file_id: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Stats {
    pub roots: i64,
    pub files_total: i64,
    pub files_by_status: Vec<(String, i64)>,
    pub files_by_kind: Vec<(String, i64)>,
    pub total_bytes: i64,
    pub jobs_pending: Vec<(String, i64)>,
    pub db_bytes: u64,
    /// `file_vec` satır sayısı (vektör tablosu yoksa 0).
    pub embeddings: i64,
    /// `labels` satır sayısı (tüm kaynaklar).
    pub labels: i64,
}

/// Etiket satırı (`labels` tablosu): aynı dosya için kaynak başına (rule|llm|user) en fazla bir kayıt.
#[derive(Debug, Clone, Serialize)]
pub struct Label {
    pub file_id: i64,
    pub category: String,
    pub confidence: f32,
    pub source: String,
    pub entities_json: Option<String>,
}

/// Embedding girdisi için dosya özeti (spec §6.4: ad + klasör + başlık + alıntı; metin katlanmaz, yalnızca NFC).
#[derive(Debug, Clone)]
pub struct DocForEmbedding {
    pub file_id: i64,
    pub name: String,
    /// `rel_path`'in son 2 dizin bileşeni ('/' ile); kök seviyesindeki dosyada "".
    pub folder_tail: String,
    pub title: Option<String>,
    /// `content.text_excerpt`
    pub excerpt: Option<String>,
    pub kind: String,
    pub ext: Option<String>,
    pub exif_json: Option<String>,
}

/// Etiket kaynağı önceliği: user > llm > rule (spec §6.4).
const LABEL_SOURCE_ORDER_SQL: &str = "CASE source WHEN 'user' THEN 0 WHEN 'llm' THEN 1 WHEN 'rule' THEN 2 ELSE 3 END";

/// f32 dilimini sqlite-vec'in `float[N]` olarak doğrudan kabul ettiği little-endian blob'a çevirir.
fn vec_to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// `rel_path`'in son 2 dizin bileşeni ("a/b/c/x.pdf" → "b/c", "a/x.pdf" → "a", "x.pdf" → "").
fn folder_tail(rel_path: &str) -> String {
    let parts: Vec<&str> = rel_path.split('/').filter(|p| !p.is_empty()).collect();
    let dirs = &parts[..parts.len().saturating_sub(1)];
    dirs[dirs.len().saturating_sub(2)..].join("/")
}

/// (alt klasör adı, dosya sayısı) listesi ve doğrudan dosyalar.
pub type FolderListing = (Vec<(String, i64)>, Vec<FileRow>);

/// Yeni küme kaydı girdisi.
pub struct NewCluster<'a> {
    pub scope_root_id: i64,
    pub scope_path: &'a str,
    pub name: &'a str,
    pub suggested_folder: &'a str,
    pub reason: &'a str,
    pub centroid: Option<&'a [f32]>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClusterRow {
    pub id: i64,
    pub scope_root_id: Option<i64>,
    pub scope_path: Option<String>,
    pub name: Option<String>,
    pub suggested_folder: Option<String>,
    pub reason: Option<String>,
    pub created_at: i64,
    /// proposed | accepted | dismissed | applied
    pub state: String,
    pub size: i64,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: i64,
    pub kind: String,
    pub file_id: i64,
}

pub struct Index {
    conn: Connection,
    path: Option<PathBuf>,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let vec_ok = register_sqlite_vec();
        let conn = Connection::open(path).with_context(|| format!("veritabanı açılamadı: {}", path.display()))?;
        let mut idx = Self { conn, path: Some(path.to_path_buf()) };
        idx.init(vec_ok)?;
        Ok(idx)
    }

    pub fn open_in_memory() -> Result<Self> {
        let vec_ok = register_sqlite_vec();
        let conn = Connection::open_in_memory()?;
        let mut idx = Self { conn, path: None };
        idx.init(vec_ok)?;
        Ok(idx)
    }

    fn init(&mut self, vec_ok: bool) -> Result<()> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -32000;
             PRAGMA busy_timeout = 5000;",
        )?;
        self.migrate()?;
        if !vec_ok {
            tracing::warn!("sqlite-vec kaydedilemedi; vektör tablosu kullanılamaz");
        }
        Ok(())
    }

    fn migrate(&mut self) -> Result<()> {
        let current: i32 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (version, sql) in MIGRATIONS {
            if *version > current {
                let tx = self.conn.transaction()?;
                tx.execute_batch(sql).with_context(|| format!("migration {version} başarısız"))?;
                tx.execute_batch(&format!("PRAGMA user_version = {version}"))?;
                tx.commit()?;
                tracing::info!("migration {version} uygulandı");
            }
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i32> {
        Ok(self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn vec_available(&self) -> bool {
        self.conn.query_row("SELECT vec_version()", [], |r| r.get::<_, String>(0)).is_ok()
    }

    // ---------- meta ----------

    pub fn get_meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute("INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value])?;
        Ok(())
    }

    /// Vektör tablosunu (yoksa) verilen boyutla oluşturur; boyut değişirse `bail` (yeniden indeksleme gerekir, spec §6.2).
    pub fn ensure_vec_table(&self, dim: usize) -> Result<()> {
        if let Some(existing) = self.get_meta("embed_dim")? {
            let existing: usize = existing.parse().unwrap_or(0);
            if existing != dim {
                bail!("embedding boyutu değişti ({existing} → {dim}); yeniden indeksleme gerekir");
            }
            return Ok(());
        }
        if !self.vec_available() {
            bail!("sqlite-vec kullanılamıyor");
        }
        self.conn.execute_batch(&format!("CREATE VIRTUAL TABLE IF NOT EXISTS file_vec USING vec0(file_id INTEGER PRIMARY KEY, embedding float[{dim}]);"))?;
        self.set_meta("embed_dim", &dim.to_string())
    }

    /// Profil değişince (Lite 256 ↔ Plus 768) vektör tablosunu yeni boyutla sıfırlar: eski vektörler, bekleyen embedding
    /// işleri ve öneri kümeleri (eski boyutlu merkezler) silinir; metadata/FTS/etiketler kalır. Çağıran embedding'leri
    /// yeniden kuyruklar (`backfill_ai_jobs`). 3 Eyl 2026: Plus'a geçince `ensure_vec_table` sessizce hata veriyor, AI aşaması
    /// hiç çalışmıyordu.
    pub fn reset_vec_table(&self, dim: usize) -> Result<()> {
        self.conn.execute_batch("DROP TABLE IF EXISTS file_vec;")?;
        self.conn.execute("DELETE FROM meta WHERE key = 'embed_dim'", [])?;
        self.conn.execute("DELETE FROM jobs WHERE kind = 'embed'", [])?;
        // Eski boyutlu merkezlerle üretilmiş öneri kümeleri (uygulananlar tarihçe olarak kalır)
        let _ = self.conn.execute("DELETE FROM clusters WHERE state = 'proposed'", []);
        self.ensure_vec_table(dim)
    }

    // ---------- belge olguları ----------

    /// Önbellekteki olgu (içerik karması eşleşiyorsa).
    pub fn get_fact(&self, file_id: i64, kind: &str) -> Result<Option<String>> {
        let row: Option<(String, Option<Vec<u8>>)> = self
            .conn
            .query_row("SELECT json, content_hash FROM doc_facts WHERE file_id = ?1 AND kind = ?2", params![file_id, kind], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((json, hash)) = row else { return Ok(None) };
        let cur: Option<Vec<u8>> = self.conn.query_row("SELECT content_hash FROM files WHERE id = ?1", [file_id], |r| r.get(0)).optional()?.flatten();
        Ok(if hash.is_none() || hash == cur { Some(json) } else { None })
    }

    pub fn set_fact(&self, file_id: i64, kind: &str, json: &str) -> Result<()> {
        let cur: Option<Vec<u8>> = self.conn.query_row("SELECT content_hash FROM files WHERE id = ?1", [file_id], |r| r.get(0)).optional()?.flatten();
        self.conn.execute(
            "INSERT INTO doc_facts(file_id, kind, json, content_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(file_id, kind) DO UPDATE SET json = excluded.json, content_hash = excluded.content_hash, created_at = excluded.created_at",
            params![file_id, kind, json, cur, now_ms()],
        )?;
        Ok(())
    }

    // ---------- sohbet ----------

    pub fn chat_threads(&self, limit: usize) -> Result<Vec<ChatThread>> {
        let mut st = self.conn.prepare("SELECT id, title, created_at, updated_at FROM chat_threads ORDER BY updated_at DESC LIMIT ?1")?;
        let rows = st.query_map([limit as i64], |r| Ok(ChatThread { id: r.get(0)?, title: r.get(1)?, created_at: r.get(2)?, updated_at: r.get(3)? }))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn chat_thread_create(&self, title: &str) -> Result<i64> {
        let now = now_ms();
        self.conn.execute("INSERT INTO chat_threads(title, created_at, updated_at) VALUES (?1, ?2, ?2)", params![truncate_chars(title.trim(), 80), now])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn chat_thread_delete(&self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM chat_threads WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn chat_messages(&self, thread_id: i64) -> Result<Vec<ChatMessageRow>> {
        let mut st = self.conn.prepare("SELECT id, role, text, sources_json, file_id, created_at FROM chat_messages WHERE thread_id = ?1 ORDER BY id")?;
        let rows = st.query_map([thread_id], |r| Ok(ChatMessageRow { id: r.get(0)?, role: r.get(1)?, text: r.get(2)?, sources_json: r.get(3)?, file_id: r.get(4)?, created_at: r.get(5)? }))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn chat_message_add(&self, thread_id: i64, role: &str, text: &str, sources_json: Option<&str>, file_id: Option<i64>) -> Result<i64> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO chat_messages(thread_id, role, text, sources_json, file_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![thread_id, role, text, sources_json, file_id, now],
        )?;
        self.conn.execute("UPDATE chat_threads SET updated_at = ?1 WHERE id = ?2", params![now, thread_id])?;
        Ok(self.conn.last_insert_rowid())
    }

    // ---------- roots ----------

    pub fn add_root(&self, path: &Path) -> Result<Root> {
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let p = nfc(&abs.to_string_lossy());
        self.conn.execute("INSERT OR IGNORE INTO roots(path, enabled, added_at) VALUES (?1, 1, ?2)", params![p, now_ms()])?;
        Ok(self.conn.query_row("SELECT id, path, enabled, added_at FROM roots WHERE path = ?1", [&p], |r| {
            Ok(Root { id: r.get(0)?, path: r.get(1)?, enabled: r.get::<_, i64>(2)? != 0, added_at: r.get(3)? })
        })?)
    }

    pub fn roots(&self) -> Result<Vec<Root>> {
        let mut st = self.conn.prepare("SELECT id, path, enabled, added_at FROM roots ORDER BY id")?;
        let rows = st.query_map([], |r| Ok(Root { id: r.get(0)?, path: r.get(1)?, enabled: r.get::<_, i64>(2)? != 0, added_at: r.get(3)? }))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // ---------- FTS senkron ----------

    /// İndekste duran satırı (view'daki güncel değerlerle) siler. Değerler indekslenenle aynı olmalı; bu yüzden
    /// files/content değişmeden ÖNCE çağrılır.
    fn fts_delete(&self, file_id: i64) -> Result<()> {
        let row: Option<(String, Option<String>, Option<String>, String)> = self
            .conn
            .query_row("SELECT name, title, text_excerpt, path FROM fts_source WHERE id = ?1", [file_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?;
        if let Some((name, title, text, path)) = row {
            self.conn.execute(
                "INSERT INTO content_fts(content_fts, rowid, name, title, text_excerpt, path) VALUES ('delete', ?1, ?2, ?3, ?4, ?5)",
                params![file_id, name, title, text, path],
            )?;
        }
        Ok(())
    }

    fn fts_insert(&self, file_id: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO content_fts(rowid, name, title, text_excerpt, path) SELECT id, name, title, text_excerpt, path FROM fts_source WHERE id = ?1",
            [file_id],
        )?;
        Ok(())
    }

    /// FTS indeksini view'dan sıfırdan kurar (onarım); silinmiş dosyalar da girer, arama zaten status ile filtreler.
    pub fn rebuild_fts(&self) -> Result<()> {
        self.conn.execute("INSERT INTO content_fts(content_fts) VALUES ('rebuild')", [])?;
        Ok(())
    }

    // ---------- files ----------

    pub fn upsert_file(&self, root_id: i64, f: &FileInput<'_>, seen_at_ms: i64) -> Result<Upsert> {
        let rel = nfc(f.rel_path);
        let name = nfc(f.name);
        let existing: Option<(i64, i64, i64, String)> = self
            .conn
            .query_row("SELECT id, size, mtime, status FROM files WHERE root_id = ?1 AND path = ?2", params![root_id, rel], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?;
        match existing {
            None => {
                self.conn.execute(
                    "INSERT INTO files(root_id, path, name, name_fold, path_fold, path_stem, ext, size, mtime, ctime, inode, kind, status, seen_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'new', ?13)",
                    params![root_id, rel, name, fold_stem(&name), tr_fold(&rel), fold_stem(&rel), f.ext, f.size as i64, f.mtime_ms, f.ctime_ms, f.inode.map(|i| i as i64), f.kind, seen_at_ms],
                )?;
                let id = self.conn.last_insert_rowid();
                self.fts_insert(id)?;
                self.enqueue("extract", id, 5)?;
                Ok(Upsert::Inserted(id))
            }
            Some((id, size, mtime, status)) => {
                if size == f.size as i64 && mtime == f.mtime_ms && status != "deleted" {
                    self.conn.execute("UPDATE files SET seen_at = ?1 WHERE id = ?2", params![seen_at_ms, id])?;
                    return Ok(Upsert::Unchanged(id));
                }
                self.fts_delete(id)?;
                self.conn.execute(
                    "UPDATE files SET name = ?1, name_fold = ?2, path_fold = ?3, path_stem = ?4, ext = ?5, size = ?6, mtime = ?7, ctime = ?8, inode = ?9, kind = ?10,
                     status = 'new', error = NULL, content_hash = NULL, seen_at = ?11 WHERE id = ?12",
                    params![name, fold_stem(&name), tr_fold(&rel), fold_stem(&rel), f.ext, f.size as i64, f.mtime_ms, f.ctime_ms, f.inode.map(|i| i as i64), f.kind, seen_at_ms, id],
                )?;
                self.conn.execute("DELETE FROM content WHERE file_id = ?1", [id])?;
                // İçerik değişti: eski vektör ve otomatik etiketler geçersiz (kullanıcı etiketi kalır).
                self.delete_embedding(id)?;
                self.clear_auto_labels(id)?;
                self.fts_insert(id)?;
                self.enqueue("extract", id, 5)?;
                Ok(Upsert::Changed(id))
            }
        }
    }

    /// Taramada görülmeyenleri `deleted` yapar (fiziksel silme yok); FTS'ten düşer. Dönüş: işaretlenen sayısı.
    pub fn mark_unseen_deleted(&self, root_id: i64, scan_start_ms: i64) -> Result<usize> {
        let ids = self.unseen_ids(root_id, scan_start_ms)?;
        self.mark_deleted_batch(&ids)?;
        Ok(ids.len())
    }

    /// Taramada görülmeyen (seen_at < tarama başlangıcı) ve henüz silinmemiş dosyalar. Çağıran parçalar hâlinde,
    /// iptal kontrolüyle [`Self::mark_deleted_batch`] uygular (büyük hariç tutma değişikliklerinde on binlerce olabilir).
    pub fn unseen_ids(&self, root_id: i64, scan_start_ms: i64) -> Result<Vec<i64>> {
        let mut st = self.conn.prepare("SELECT id FROM files WHERE root_id = ?1 AND seen_at < ?2 AND status <> 'deleted'")?;
        let rows = st.query_map(params![root_id, scan_start_ms], |r| r.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Verilen dosyaları silinmiş işaretler (FTS, içerik, vektör, iş, otomatik etiket temizliği). Transaction çağıranındır.
    pub fn mark_deleted_batch(&self, ids: &[i64]) -> Result<()> {
        for id in ids {
            self.mark_deleted_by_id(*id)?;
        }
        Ok(())
    }

    /// Ortak silme adımı: FTS'ten düşür, `deleted` işaretle, işleri, vektörü ve otomatik etiketleri temizle.
    fn mark_deleted_by_id(&self, id: i64) -> Result<()> {
        self.fts_delete(id)?;
        self.conn.execute("UPDATE files SET status = 'deleted' WHERE id = ?1", [id])?;
        self.conn.execute("DELETE FROM jobs WHERE file_id = ?1", [id])?;
        // Gizlilik: silinen/hariç tutulan dosyanın metin alıntısı DB'de kalmaz (geri gelirse yeniden çıkarılır)
        self.conn.execute("DELETE FROM content WHERE file_id = ?1", [id])?;
        self.delete_embedding(id)?;
        self.clear_auto_labels(id)?;
        Ok(())
    }

    /// Belirli bir yol için (watcher) dosyayı silinmiş işaretler.
    pub fn mark_deleted_by_path(&self, root_id: i64, rel_path: &str) -> Result<bool> {
        let rel = nfc(rel_path);
        let id: Option<i64> = self.conn.query_row("SELECT id FROM files WHERE root_id = ?1 AND path = ?2 AND status <> 'deleted'", params![root_id, rel], |r| r.get(0)).optional()?;
        if let Some(id) = id {
            self.mark_deleted_by_id(id)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn set_content(&self, file_id: i64, c: &ContentInput) -> Result<()> {
        let title = c.title.as_deref().map(|t| truncate_chars(t.trim(), 200).to_string()).filter(|t| !t.is_empty());
        let text = c.text_excerpt.as_deref().map(|t| truncate_chars(t, EXCERPT_MAX_CHARS).to_string()).filter(|t| !t.trim().is_empty());
        self.fts_delete(file_id)?;
        self.conn.execute(
            "INSERT INTO content(file_id, title, text_excerpt, title_fold, text_fold, page_count, lang, exif_json, phash, extracted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(file_id) DO UPDATE SET title = excluded.title, text_excerpt = excluded.text_excerpt, title_fold = excluded.title_fold,
               text_fold = excluded.text_fold, page_count = excluded.page_count, lang = excluded.lang, exif_json = excluded.exif_json,
               phash = excluded.phash, extracted_at = excluded.extracted_at",
            params![file_id, title, text, title.as_deref().map(fold_stem), text.as_deref().map(fold_stem), c.page_count, c.lang, c.exif_json, c.phash, now_ms()],
        )?;
        self.conn.execute("UPDATE files SET status = 'extracted', error = NULL, content_hash = COALESCE(?1, content_hash) WHERE id = ?2", params![c.content_hash, file_id])?;
        self.fts_insert(file_id)?;
        Ok(())
    }

    pub fn set_error(&self, file_id: i64, error: &str) -> Result<()> {
        self.conn.execute("UPDATE files SET status = 'error', error = ?1 WHERE id = ?2", params![truncate_chars(error, 500), file_id])?;
        Ok(())
    }

    pub fn get_file(&self, id: i64) -> Result<Option<FileRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error FROM files f JOIN roots r ON r.id = f.root_id WHERE f.id = ?1",
                [id],
                row_to_file,
            )
            .optional()?)
    }

    pub fn find_file(&self, root_id: i64, rel_path: &str) -> Result<Option<FileRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error FROM files f JOIN roots r ON r.id = f.root_id WHERE f.root_id = ?1 AND f.path = ?2",
                params![root_id, nfc(rel_path)],
                row_to_file,
            )
            .optional()?)
    }

    pub fn get_content(&self, file_id: i64) -> Result<Option<(Option<String>, Option<String>)>> {
        Ok(self.conn.query_row("SELECT title, text_excerpt FROM content WHERE file_id = ?1", [file_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    // ---------- jobs ----------

    pub fn enqueue(&self, kind: &str, file_id: i64, priority: i64) -> Result<()> {
        self.conn.execute("INSERT OR IGNORE INTO jobs(kind, file_id, priority) VALUES (?1, ?2, ?3)", params![kind, file_id, priority])?;
        Ok(())
    }

    /// Kiralar: `limit` işi alır, `not_before`'u lease süresi kadar ileri atar (çökmede yeniden alınır).
    pub fn claim_jobs(&self, kind: &str, limit: usize) -> Result<Vec<Job>> {
        let now = now_ms();
        let jobs: Vec<Job> = {
            let mut st = self.conn.prepare(
                "SELECT j.id, j.kind, j.file_id FROM jobs j JOIN files f ON f.id = j.file_id
                 WHERE j.kind = ?1 AND (j.not_before IS NULL OR j.not_before <= ?2) AND f.status <> 'deleted'
                 ORDER BY j.priority, j.id LIMIT ?3",
            )?;
            let rows = st.query_map(params![kind, now, limit as i64], |r| Ok(Job { id: r.get(0)?, kind: r.get(1)?, file_id: r.get(2)? }))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for j in &jobs {
            self.conn.execute("UPDATE jobs SET not_before = ?1, attempts = attempts + 1 WHERE id = ?2", params![now + JOB_LEASE_MS, j.id])?;
        }
        Ok(jobs)
    }

    pub fn complete_job(&self, job_id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM jobs WHERE id = ?1", [job_id])?;
        Ok(())
    }

    /// Başarısız iş: deneme sayısı dolduysa düşer ve dosya `error` olur; yoksa geri alma ile ertelenir.
    pub fn fail_job(&self, job: &Job, error: &str) -> Result<()> {
        let attempts: i64 = self.conn.query_row("SELECT attempts FROM jobs WHERE id = ?1", [job.id], |r| r.get(0)).optional()?.unwrap_or(0);
        if attempts >= JOB_MAX_ATTEMPTS {
            self.conn.execute("DELETE FROM jobs WHERE id = ?1", [job.id])?;
            // Yalnızca çıkarma hatası dosyayı 'error' yapar. Embedding/etiket isteği hatası (sidecar düştü, ağ)
            // dosyanın metnini ve aranabilirliğini etkilemez; iş düşer, `requeue_transient_errors` / backfill yeniden dener.
            // 3 Eyl 2026: 47 dosya "POST /v1/chat/completions: error sending request" ile 'error' kalmış, AI'dan düşmüştü.
            if job.kind == "extract" {
                self.set_error(job.file_id, error)?;
            } else {
                tracing::warn!("{} işi {} denemeden sonra düştü (dosya {}): {}", job.kind, attempts, job.file_id, truncate_chars(error, 120));
            }
        } else {
            let backoff = JOB_LEASE_MS * attempts.max(1);
            self.conn.execute("UPDATE jobs SET not_before = ?1, last_error = ?2 WHERE id = ?3", params![now_ms() + backoff, truncate_chars(error, 500), job.id])?;
        }
        Ok(())
    }

    /// Geçici hatalarla 'error' kalmış dosyaları geri alır: AI istek hataları (sidecar/ağ) → 'extracted' (metin var, backfill
    /// embedding/etiketi yeniden kuyruklar); PDFium eksikliği → 'new' + çıkarma işi (kütüphane artık varsa). Açılışta çağrılır.
    pub fn requeue_transient_errors(&self, pdfium_available: bool) -> Result<(usize, usize)> {
        let ai = self.conn.execute(
            "UPDATE files SET status = 'extracted', error = NULL WHERE status = 'error' AND (error LIKE '%/v1/chat/completions%' OR error LIKE '%/v1/embeddings%' OR error LIKE '%error sending request%')",
            [],
        )?;
        let mut pdf = 0;
        if pdfium_available {
            let ids: Vec<i64> = {
                let mut st = self.conn.prepare("SELECT id FROM files WHERE status = 'error' AND error LIKE '%pdfium%'")?;
                let rows = st.query_map([], |r| r.get(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            };
            for id in &ids {
                self.conn.execute("UPDATE files SET status = 'new', error = NULL WHERE id = ?1", [id])?;
                self.enqueue("extract", *id, 6)?;
            }
            pdf = ids.len();
        }
        Ok((ai, pdf))
    }

    /// Toplu veri klasörleri (spec v0.3 adayı): aynı klasörde aynı uzantıdan ≥ `min_files` dosya varsa ve bunlar klasörün
    /// ≥ `min_share` payını oluşturuyorsa (kök klasör hariç) "veri seti"dir: JSON/CSV dökümleri, dışa aktarımlar, log
    /// klasörleri. Metadata + FTS'te kalır; embedding ve LLM etiketi almaz (3 Eyl 2026: Downloads'ta 23 bin mahkeme
    /// kararı JSON'u etiket kuyruğunu doldurdu). Sonuç bağlantıya özel `temp.bulk_files(id)` tablosuna yazılır.
    pub fn refresh_bulk_files(&self, min_files: usize, min_share: f64) -> Result<usize> {
        self.conn.execute_batch("CREATE TEMP TABLE IF NOT EXISTS bulk_files(id INTEGER PRIMARY KEY); DELETE FROM bulk_files;")?;
        let n = self.conn.execute(
            "INSERT INTO bulk_files(id)
             SELECT f.id FROM files f
             JOIN (
               SELECT root_id, substr(path, 1, length(path) - length(name)) AS d, ext, COUNT(*) AS c
               FROM files WHERE status <> 'deleted' AND ext IS NOT NULL AND instr(path, '/') > 0
               GROUP BY root_id, d, ext HAVING c >= ?1
             ) g ON g.root_id = f.root_id AND g.d = substr(f.path, 1, length(f.path) - length(f.name)) AND g.ext = f.ext
             JOIN (
               SELECT root_id, substr(path, 1, length(path) - length(name)) AS d, COUNT(*) AS total
               FROM files WHERE status <> 'deleted' GROUP BY root_id, d
             ) t ON t.root_id = f.root_id AND t.d = g.d
             WHERE f.status <> 'deleted' AND g.c * 1.0 / t.total >= ?2",
            params![min_files as i64, min_share],
        )?;
        Ok(n)
    }

    /// `refresh_bulk_files` sonrası: toplu veri dosyalarının bekleyen embedding/etiket işlerini düşürür.
    pub fn drop_ai_jobs_for_bulk(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM jobs WHERE kind IN ('embed', 'label') AND file_id IN (SELECT id FROM bulk_files)", [])?)
    }

    /// OCR açılınca/yardımcı gelince: metinsiz raster görselleri çıkarma kuyruğuna (düşük öncelik) alır.
    pub fn enqueue_extract_for_images(&self, exts: &[&str]) -> Result<usize> {
        let ph: Vec<String> = exts.iter().enumerate().map(|(i, _)| format!("?{}", i + 1)).collect();
        let sql = format!(
            "INSERT OR IGNORE INTO jobs(kind, file_id, priority)
             SELECT 'extract', f.id, 7 FROM files f LEFT JOIN content c ON c.file_id = f.id
             WHERE f.status <> 'deleted' AND f.kind = 'image' AND f.ext IN ({}) AND (c.text_excerpt IS NULL OR c.text_excerpt = '')",
            ph.join(",")
        );
        let params: Vec<&dyn rusqlite::ToSql> = exts.iter().map(|e| e as &dyn rusqlite::ToSql).collect();
        Ok(self.conn.execute(&sql, params.as_slice())?)
    }

    /// Kiralanmış ama işlenmemiş işi (iptal) hemen yeniden alınabilir yapar; deneme sayısı geri alınır.
    pub fn release_job(&self, job_id: i64) -> Result<()> {
        self.conn.execute("UPDATE jobs SET not_before = NULL, attempts = MAX(attempts - 1, 0) WHERE id = ?1", [job_id])?;
        Ok(())
    }

    pub fn pending_jobs(&self, kind: &str) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM jobs WHERE kind = ?1", [kind], |r| r.get(0))?)
    }

    // ---------- arama ----------

    /// Geriye dönük: kök kırpma `dizin_core::text::tr_stem`'de.
    pub fn stem(token: &str) -> String {
        dizin_core::text::tr_stem(token)
    }

    /// Türkçe/İngilizce durak sözcükler: FTS'te taşıyıcı değer yok, OR sorgusunu şişirir. Katlanmış biçimde.
    pub const STOPWORDS: &[&str] = &[
        "ve", "veya", "ile", "icin", "gibi", "bir", "bu", "su", "o", "da", "de", "ki", "mi", "mu", "ne", "kadar", "hangi", "nasil", "neden",
        "olan", "olarak", "ise", "ama", "fakat", "ancak", "cok", "daha", "en", "her", "hic", "kendi", "sonra", "once", "uzerine", "hakkinda",
        "icinde", "arasinda", "tarafindan", "beni", "bana", "benim", "sana", "senin", "onun", "bizim", "sizin", "onlarin", "lazim", "gerekli",
        "the", "a", "an", "of", "for", "to", "in", "on", "and", "or", "with", "from", "by", "is", "are", "my", "me",
    ];

    /// Sorgudan FTS5 MATCH ifadeleri: (AND, OR) çifti. Sorgu indeksle aynı `fold_stem`'den geçer; terimler **tam eşleşir**
    /// (önek taraması yok → 128k dosyada da ms düzeyi), yalnızca son token yazma-anı için önek (*) alır.
    /// Durak sözcükler atılır. OR: en uzun 4 kök. Boş sorguda (None, None). Üçüncü öğe: snippet için kökler.
    pub fn build_match(query: &str) -> (Option<String>, Option<String>, Vec<String>) {
        Self::build_match_opts(query, true)
    }

    /// `prefix_last=false`: son token da tam eşleşir (tam sorgu; CLI). `true`: yazma anı (UI).
    pub fn build_match_opts(query: &str, prefix_last: bool) -> (Option<String>, Option<String>, Vec<String>) {
        let raw: Vec<String> = tr_fold(query)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(String::from)
            .collect();
        let mut kept: Vec<String> = raw.iter().filter(|t| !Self::STOPWORDS.contains(&t.as_str())).cloned().collect();
        if kept.is_empty() {
            kept = raw.clone(); // yalnızca durak sözcük varsa yine de ara
        }
        if kept.is_empty() {
            return (None, None, kept);
        }
        let stems: Vec<String> = kept.iter().map(|t| dizin_core::text::tr_stem(t)).collect();
        let n = stems.len();
        let term = |i: usize| {
            let s = &stems[i];
            if prefix_last && i + 1 == n && s.chars().count() >= 3 { format!("\"{s}\"*") } else { format!("\"{s}\"") }
        };
        let and = (0..n).map(term).collect::<Vec<_>>().join(" AND ");
        let or = if n > 1 {
            let mut idx: Vec<usize> = (0..n).collect();
            idx.sort_by_key(|i| std::cmp::Reverse(stems[*i].chars().count()));
            Some(idx.into_iter().take(3).map(|i| format!("\"{}\"", stems[i])).collect::<Vec<_>>().join(" OR "))
        } else {
            None
        };
        (Some(and), or, stems)
    }

    fn filter_sql(filters: &SearchFilters, args: &mut Vec<Box<dyn rusqlite::ToSql>>) -> String {
        let mut sql = String::new();
        if !filters.ext.is_empty() {
            let ph: Vec<String> = filters.ext.iter().map(|e| { args.push(Box::new(e.to_ascii_lowercase())); format!("?{}", args.len()) }).collect();
            sql.push_str(&format!(" AND f.ext IN ({})", ph.join(",")));
        }
        if !filters.kinds.is_empty() {
            let ph: Vec<String> = filters.kinds.iter().map(|k| { args.push(Box::new(k.clone())); format!("?{}", args.len()) }).collect();
            sql.push_str(&format!(" AND f.kind IN ({})", ph.join(",")));
        }
        if let Some(a) = filters.modified_after_ms { args.push(Box::new(a)); sql.push_str(&format!(" AND f.mtime >= ?{}", args.len())); }
        if let Some(b) = filters.modified_before_ms { args.push(Box::new(b)); sql.push_str(&format!(" AND f.mtime < ?{}", args.len())); }
        if let Some(a) = filters.size_min { args.push(Box::new(a as i64)); sql.push_str(&format!(" AND f.size >= ?{}", args.len())); }
        if let Some(b) = filters.size_max { args.push(Box::new(b as i64)); sql.push_str(&format!(" AND f.size <= ?{}", args.len())); }
        if let Some(p) = &filters.path_prefix_fold { args.push(Box::new(format!("{}%", p.trim_end_matches('/')))); sql.push_str(&format!(" AND f.path_fold LIKE ?{}", args.len())); }
        if let Some(r) = filters.root_id { args.push(Box::new(r)); sql.push_str(&format!(" AND f.root_id = ?{}", args.len())); }
        if !filters.categories.is_empty() {
            let ph: Vec<String> = filters.categories.iter().map(|c| { args.push(Box::new(c.clone())); format!("?{}", args.len()) }).collect();
            sql.push_str(&format!(" AND EXISTS (SELECT 1 FROM labels l WHERE l.file_id = f.id AND l.category IN ({}))", ph.join(",")));
        }
        sql
    }

    /// FTS5 arama (BM25: name ×3, title ×2, text ×1, path ×1) + filtreler. Önce tüm token'lar (AND, kök+önek);
    /// sonuç `limit`'ten azsa OR sorgusuyla tamamlanır (BM25 çok terim eşleşeni öne alır). Sorgu boşsa filtreye uyanlar mtime'a göre.
    pub fn search_fts(&self, query: &str, filters: &SearchFilters, limit: usize) -> Result<Vec<SearchHit>> {
        self.search_fts_opts(query, filters, limit, &SearchOptions::default())
    }

    /// Seçeneklerle FTS arama. Hibrit (RRF) akışta FTS kesin sinyaldir → `or_fallback=false`; Klasik profilde (vektör yok)
    /// `or_fallback=true` geri çağırma kazandırır ama büyük korpusta yaygın terimlerde 1 sn'ye çıkabilir (128k dosya ölçümü).
    pub fn search_fts_opts(&self, query: &str, filters: &SearchFilters, limit: usize, opts: &SearchOptions) -> Result<Vec<SearchHit>> {
        let (and_expr, or_expr, tokens) = Self::build_match_opts(query, opts.prefix_last);
        let Some(and_expr) = and_expr else {
            return self.list_filtered(filters, limit);
        };
        let mut hits = self.run_match(&and_expr, filters, limit, &tokens)?;
        if opts.or_fallback && hits.len() < OR_FALLBACK_MIN_HITS.min(limit)
            && let Some(or_expr) = or_expr {
                let seen: std::collections::HashSet<i64> = hits.iter().map(|h| h.file.id).collect();
                for h in self.run_match(&or_expr, filters, limit + seen.len(), &tokens)? {
                    if hits.len() >= limit {
                        break;
                    }
                    if !seen.contains(&h.file.id) {
                        hits.push(h);
                    }
                }
            }
        Ok(hits)
    }

    fn run_match(&self, match_expr: &str, filters: &SearchFilters, limit: usize, tokens: &[String]) -> Result<Vec<SearchHit>> {
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(match_expr.to_string())];
        let fsql = Self::filter_sql(filters, &mut args);
        args.push(Box::new(limit as i64));
        let sql = format!(
            "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error, c.title, c.text_excerpt,
                    bm25(content_fts, 3.0, 2.0, 1.0, 1.0) AS score
             FROM content_fts JOIN files f ON f.id = content_fts.rowid JOIN roots r ON r.id = f.root_id LEFT JOIN content c ON c.file_id = f.id
             WHERE content_fts MATCH ?1 AND f.status <> 'deleted'{fsql} ORDER BY score LIMIT ?{}",
            args.len()
        );
        self.query_hits(&sql, &args, tokens)
    }

    fn list_filtered(&self, filters: &SearchFilters, limit: usize) -> Result<Vec<SearchHit>> {
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        let fsql = Self::filter_sql(filters, &mut args);
        args.push(Box::new(limit as i64));
        let sql = format!(
            "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error, c.title, c.text_excerpt, 0.0 AS score
             FROM files f JOIN roots r ON r.id = f.root_id LEFT JOIN content c ON c.file_id = f.id
             WHERE f.status <> 'deleted'{fsql} ORDER BY f.mtime DESC LIMIT ?{}",
            args.len()
        );
        self.query_hits(&sql, &args, &[])
    }

    fn query_hits(&self, sql: &str, args: &[Box<dyn rusqlite::ToSql>], tokens: &[String]) -> Result<Vec<SearchHit>> {
        let mut st = self.conn.prepare(sql)?;
        let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let rows = st.query_map(params_ref.as_slice(), |r| {
            let file = row_to_file(r)?;
            let title: Option<String> = r.get(11)?;
            let text: Option<String> = r.get(12)?;
            let score: f64 = r.get(13)?;
            Ok((file, title, text, score))
        })?;
        // Snippet için kök+ham token'lar (kök daha geniş eşleşir)
        let mut snippet_tokens: Vec<String> = tokens.iter().map(|t| Self::stem(t)).collect();
        snippet_tokens.extend(tokens.iter().cloned());
        let mut hits = Vec::new();
        for row in rows {
            let (file, title, text, bm25) = row?;
            let snippet = text.as_deref().and_then(|t| snippet::make_snippet(t, &snippet_tokens, 60)).or_else(|| {
                // İçerikte eşleşme yoksa ad/yol eşleşmiştir; içeriğin başını göster.
                text.as_deref().map(|t| truncate_chars(t.split_whitespace().collect::<Vec<_>>().join(" ").as_str(), 120).to_string())
            });
            hits.push(SearchHit { file, title, bm25, snippet });
        }
        Ok(hits)
    }

    /// Verilen id'ler arasından filtrelere uyan ve silinmemiş dosyalar. Sıra korunmaz; çağıran id ile eşler.
    /// Hibrit aramada KNN adaylarını füzyondan önce filtrelemek için (spec §9.1).
    pub fn get_files_filtered(&self, ids: &[i64], filters: &SearchFilters) -> Result<Vec<FileRow>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::with_capacity(ids.len() + 8);
        let ph: Vec<String> = ids.iter().map(|id| { args.push(Box::new(*id)); format!("?{}", args.len()) }).collect();
        let fsql = Self::filter_sql(filters, &mut args);
        let sql = format!(
            "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error
             FROM files f JOIN roots r ON r.id = f.root_id
             WHERE f.id IN ({}) AND f.status <> 'deleted'{fsql}",
            ph.join(",")
        );
        let mut st = self.conn.prepare(&sql)?;
        let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let rows = st.query_map(params_ref.as_slice(), row_to_file)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // ---------- vektörler (sqlite-vec) ----------

    /// `meta.embed_dim`; vektör tablosu henüz oluşturulmadıysa `None`.
    pub fn embed_dim(&self) -> Result<Option<usize>> {
        Ok(self.get_meta("embed_dim")?.and_then(|s| s.parse().ok()))
    }

    /// `file_vec` vec0 tablosu var mı (sqlite_master; sanal tablolar da 'table' olarak görünür).
    fn has_vec_table(&self) -> Result<bool> {
        Ok(self.conn.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'file_vec'", [], |_| Ok(())).optional()?.is_some())
    }

    /// Vektörü yazar (varsa değiştirir). vec0 `INSERT OR REPLACE`'i tanımaz (çakışma shadow `rowids` tablosunda UNIQUE
    /// hatası verir); bu yüzden DELETE + INSERT. Blob: f32 little-endian, sqlite-vec `float[N]` olarak doğrudan kabul eder.
    pub fn set_embedding(&self, file_id: i64, v: &[f32]) -> Result<()> {
        let Some(dim) = self.embed_dim()? else {
            bail!("vektör tablosu yok; önce ensure_vec_table çağrılmalı");
        };
        if v.len() != dim {
            bail!("embedding boyutu uyuşmuyor: beklenen {dim}, gelen {}", v.len());
        }
        self.conn.execute("DELETE FROM file_vec WHERE file_id = ?1", [file_id])?;
        self.conn.execute("INSERT INTO file_vec(file_id, embedding) VALUES (?1, ?2)", params![file_id, vec_to_blob(v)])?;
        Ok(())
    }

    /// Vektörü siler; tablo yoksa no-op.
    pub fn delete_embedding(&self, file_id: i64) -> Result<()> {
        if self.has_vec_table()? {
            self.conn.execute("DELETE FROM file_vec WHERE file_id = ?1", [file_id])?;
        }
        Ok(())
    }

    pub fn has_embedding(&self, file_id: i64) -> Result<bool> {
        if !self.has_vec_table()? {
            return Ok(false);
        }
        Ok(self.conn.query_row("SELECT 1 FROM file_vec WHERE file_id = ?1", [file_id], |_| Ok(())).optional()?.is_some())
    }

    pub fn embedding_count(&self) -> Result<i64> {
        if !self.has_vec_table()? {
            return Ok(0);
        }
        Ok(self.conn.query_row("SELECT COUNT(*) FROM file_vec", [], |r| r.get(0))?)
    }

    /// KNN (sqlite-vec sözdizimi: `embedding MATCH ?1 AND k = ?2`; `k` veya `LIMIT` zorunlu). Uzaklık L2; vektörler
    /// L2-normalize olduğundan sıralama cosine ile aynı. Silinmiş dosyalar sonradan elenir (vec tablosundan da
    /// silindikleri için normalde gelmezler). Tablo yoksa boş. Dönüş: (file_id, distance), uzaklığa göre artan.
    pub fn knn(&self, query: &[f32], k: usize) -> Result<Vec<(i64, f32)>> {
        if k == 0 || !self.has_vec_table()? {
            return Ok(Vec::new());
        }
        if let Some(dim) = self.embed_dim()?
            && query.len() != dim
        {
            bail!("sorgu vektörü boyutu uyuşmuyor: beklenen {dim}, gelen {}", query.len());
        }
        let raw: Vec<(i64, f64)> = {
            let mut st = self.conn.prepare("SELECT file_id, distance FROM file_vec WHERE embedding MATCH ?1 AND k = ?2 ORDER BY distance")?;
            let rows = st.query_map(params![vec_to_blob(query), k as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        let live: std::collections::HashSet<i64> = {
            let ph: Vec<String> = (1..=raw.len()).map(|i| format!("?{i}")).collect();
            let mut st = self.conn.prepare(&format!("SELECT id FROM files WHERE id IN ({}) AND status <> 'deleted'", ph.join(",")))?;
            let ids: Vec<i64> = raw.iter().map(|(id, _)| *id).collect();
            let rows = st.query_map(rusqlite::params_from_iter(ids.iter()), |r| r.get::<_, i64>(0))?;
            rows.collect::<Result<_, _>>()?
        };
        Ok(raw.into_iter().filter(|(id, _)| live.contains(id)).map(|(id, d)| (id, d as f32)).collect())
    }

    // ---------- etiketler ----------

    /// Kaynak başına tek kayıt: `INSERT ... ON CONFLICT(file_id, source) DO UPDATE`.
    pub fn set_label(&self, file_id: i64, category: &str, confidence: f32, source: &str, entities_json: Option<&str>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO labels(file_id, category, confidence, source, entities_json) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(file_id, source) DO UPDATE SET category = excluded.category, confidence = excluded.confidence, entities_json = excluded.entities_json",
            params![file_id, category, confidence as f64, source, entities_json],
        )?;
        Ok(())
    }

    /// Dosyanın tüm etiketleri, öncelik sırasıyla (user, llm, rule).
    pub fn labels_for(&self, file_id: i64) -> Result<Vec<Label>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT file_id, category, confidence, source, entities_json FROM labels WHERE file_id = ?1 ORDER BY {LABEL_SOURCE_ORDER_SQL}"
        ))?;
        let rows = st.query_map([file_id], row_to_label)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Kullanıcının verdiği (`source = 'user'`) hariç etiketleri siler.
    pub fn clear_auto_labels(&self, file_id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM labels WHERE file_id = ?1 AND source <> 'user'", [file_id])?;
        Ok(())
    }

    /// Dosyanın nihai kategorisi: user > llm > rule.
    pub fn effective_label(&self, file_id: i64) -> Result<Option<Label>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT file_id, category, confidence, source, entities_json FROM labels WHERE file_id = ?1 ORDER BY {LABEL_SOURCE_ORDER_SQL} LIMIT 1"),
                [file_id],
                row_to_label,
            )
            .optional()?)
    }

    /// Kategori → dosya sayısı (tüm kaynaklar, silinmemiş dosyalar; nihai etiket değil, basit sayım).
    pub fn label_counts(&self) -> Result<Vec<(String, i64)>> {
        group_count(
            &self.conn,
            "SELECT l.category, COUNT(DISTINCT l.file_id) FROM labels l JOIN files f ON f.id = l.file_id WHERE f.status <> 'deleted' GROUP BY l.category ORDER BY 2 DESC, 1",
        )
    }

    // ---------- embedding girdisi ----------

    /// Verilen dosyalar için embedding girdisi; sıra `file_ids` ile aynı, silinmiş/yok olanlar atlanır.
    pub fn docs_for_embedding(&self, file_ids: &[i64]) -> Result<Vec<DocForEmbedding>> {
        if file_ids.is_empty() {
            return Ok(Vec::new());
        }
        let ph: Vec<String> = (1..=file_ids.len()).map(|i| format!("?{i}")).collect();
        let mut st = self.conn.prepare(&format!(
            "SELECT f.id, f.name, f.path, c.title, c.text_excerpt, f.kind, f.ext, c.exif_json
             FROM files f LEFT JOIN content c ON c.file_id = f.id
             WHERE f.id IN ({}) AND f.status <> 'deleted'",
            ph.join(",")
        ))?;
        let rows = st.query_map(rusqlite::params_from_iter(file_ids.iter()), |r| {
            let rel: String = r.get(2)?;
            Ok(DocForEmbedding {
                file_id: r.get(0)?,
                name: r.get(1)?,
                folder_tail: folder_tail(&rel),
                title: r.get(3)?,
                excerpt: r.get(4)?,
                kind: r.get(5)?,
                ext: r.get(6)?,
                exif_json: r.get(7)?,
            })
        })?;
        let mut by_id: std::collections::HashMap<i64, DocForEmbedding> = rows.map(|r| r.map(|d| (d.file_id, d))).collect::<Result<_, _>>()?;
        Ok(file_ids.iter().filter_map(|id| by_id.remove(id)).collect())
    }

    // ---------- istatistik ----------

    pub fn stats(&self) -> Result<Stats> {
        Ok(Stats {
            roots: self.conn.query_row("SELECT COUNT(*) FROM roots", [], |r| r.get(0))?,
            files_total: self.conn.query_row("SELECT COUNT(*) FROM files WHERE status <> 'deleted'", [], |r| r.get(0))?,
            total_bytes: self.conn.query_row("SELECT COALESCE(SUM(size), 0) FROM files WHERE status <> 'deleted'", [], |r| r.get(0))?,
            files_by_status: group_count(&self.conn, "SELECT status, COUNT(*) FROM files GROUP BY status ORDER BY 2 DESC")?,
            files_by_kind: group_count(&self.conn, "SELECT kind, COUNT(*) FROM files WHERE status <> 'deleted' GROUP BY kind ORDER BY 2 DESC")?,
            jobs_pending: group_count(&self.conn, "SELECT kind, COUNT(*) FROM jobs GROUP BY kind")?,
            db_bytes: self.path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0),
            embeddings: self.embedding_count()?,
            labels: self.conn.query_row("SELECT COUNT(*) FROM labels", [], |r| r.get(0))?,
        })
    }

    /// Toplu yazım için açık transaction (tarama sırasında 10k upsert tek commit).
    pub fn begin(&self) -> Result<()> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        Ok(())
    }

    pub fn commit(&self) -> Result<()> {
        self.conn.execute_batch("COMMIT")?;
        Ok(())
    }

    pub fn labels_count(&self, category: &str) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM labels WHERE category = ?1", [category], |r| r.get(0))?)
    }

    /// Klasör adı (son bileşen) katlanmış haliyle eşleşen kök.
    pub fn root_by_folder_name(&self, name_fold: &str) -> Result<Option<Root>> {
        Ok(self.roots()?.into_iter().find(|r| {
            Path::new(&r.path).file_name().map(|n| tr_fold(&n.to_string_lossy()) == name_fold).unwrap_or(false)
        }))
    }

    /// Kökü ve dosyalarını kaldırır: FTS satırları, vektörler ve etiketler düşer (ON DELETE CASCADE + FTS senkronu).
    pub fn remove_root(&self, root_id: i64) -> Result<usize> {
        let ids: Vec<i64> = {
            let mut st = self.conn.prepare("SELECT id FROM files WHERE root_id = ?1")?;
            let rows = st.query_map([root_id], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        self.begin()?;
        for id in &ids {
            self.fts_delete(*id)?;
            self.delete_embedding(*id)?;
        }
        self.conn.execute("DELETE FROM jobs WHERE file_id IN (SELECT id FROM files WHERE root_id = ?1)", [root_id])?;
        self.conn.execute("DELETE FROM roots WHERE id = ?1", [root_id])?;
        self.commit()?;
        Ok(ids.len())
    }

    /// Klasör görünümü: `prefix` ("" = kök; "Belgeler/Faturalar") altındaki alt klasörler (ad, dosya sayısı) ve doğrudan dosyalar.
    pub fn list_folder(&self, root_id: i64, prefix: &str) -> Result<FolderListing> {
        let prefix = nfc(prefix.trim_matches('/'));
        let base = if prefix.is_empty() { String::new() } else { format!("{prefix}/") };
        let like = format!("{}%", base.replace('%', "\\%").replace('_', "\\_"));
        let plen = base.chars().count() as i64;
        let mut st = self.conn.prepare(
            "SELECT substr(path, ?1 + 1, instr(substr(path, ?1 + 1), '/') - 1) AS d, COUNT(*)
             FROM files WHERE root_id = ?2 AND status <> 'deleted' AND path LIKE ?3 ESCAPE '\\' AND instr(substr(path, ?1 + 1), '/') > 0
             GROUP BY d ORDER BY d COLLATE NOCASE",
        )?;
        let dirs = st.query_map(params![plen, root_id, like], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<std::result::Result<Vec<_>, _>>()?;
        let mut st = self.conn.prepare(
            "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error FROM files f JOIN roots r ON r.id = f.root_id
             WHERE f.root_id = ?1 AND f.status <> 'deleted' AND f.path LIKE ?2 ESCAPE '\\' AND instr(substr(f.path, ?3 + 1), '/') = 0
             ORDER BY f.name COLLATE NOCASE",
        )?;
        let files = st.query_map(params![root_id, like, plen], row_to_file)?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok((dirs, files))
    }

    /// Dosya taşındı/yeniden adlandırıldı: yol ve ad güncellenir, içerik/embedding/etiketler korunur (FTS senkronu).
    pub fn rename_file(&self, file_id: i64, new_rel_path: &str) -> Result<()> {
        let rel = nfc(new_rel_path.trim_matches('/'));
        let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).filter(|e| !e.is_empty() && !name.starts_with('.'));
        self.fts_delete(file_id)?;
        self.conn.execute(
            "UPDATE files SET path = ?1, name = ?2, name_fold = ?3, path_fold = ?4, path_stem = ?5, ext = ?6 WHERE id = ?7",
            params![rel, name, fold_stem(&name), tr_fold(&rel), fold_stem(&rel), ext, file_id],
        )?;
        self.fts_insert(file_id)?;
        Ok(())
    }

    /// Mutlak yoldan dosya kaydı (kök eşleşmesi en uzun yol).
    pub fn find_by_abs_path(&self, abs: &Path) -> Result<Option<FileRow>> {
        let abs_s = nfc(&abs.to_string_lossy());
        let mut best: Option<Root> = None;
        for r in self.roots()? {
            if abs_s.starts_with(&r.path) && best.as_ref().map(|b| r.path.len() > b.path.len()).unwrap_or(true) {
                best = Some(r);
            }
        }
        let Some(root) = best else { return Ok(None) };
        let rel = abs_s[root.path.len()..].trim_start_matches('/').to_string();
        self.find_file(root.id, &rel)
    }

    /// Aynı boyuttaki (>0) dosya grupları — birebir kopya adayları (spec §10.3 aşama 1).
    pub fn size_groups(&self, root_id: Option<i64>) -> Result<Vec<Vec<FileRow>>> {
        let sql = format!(
            "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error FROM files f JOIN roots r ON r.id = f.root_id
             WHERE f.status <> 'deleted' AND f.size > 0 {} AND f.size IN (SELECT size FROM files WHERE status <> 'deleted' {} GROUP BY size HAVING COUNT(*) > 1)
             ORDER BY f.size DESC, f.mtime ASC",
            if root_id.is_some() { "AND f.root_id = ?1" } else { "" },
            if root_id.is_some() { "AND root_id = ?1" } else { "" }
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows: Vec<FileRow> = match root_id {
            Some(r) => st.query_map([r], row_to_file)?.collect::<std::result::Result<Vec<_>, _>>()?,
            None => st.query_map([], row_to_file)?.collect::<std::result::Result<Vec<_>, _>>()?,
        };
        let mut groups: Vec<Vec<FileRow>> = Vec::new();
        for f in rows {
            match groups.last_mut() {
                Some(g) if g[0].size == f.size => g.push(f),
                _ => groups.push(vec![f]),
            }
        }
        Ok(groups)
    }

    pub fn get_embedding(&self, file_id: i64) -> Result<Option<Vec<f32>>> {
        if self.embed_dim()?.is_none() {
            return Ok(None);
        }
        let blob: Option<Vec<u8>> = self.conn.query_row("SELECT embedding FROM file_vec WHERE file_id = ?1", [file_id], |r| r.get(0)).optional()?;
        Ok(blob.map(|b| b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()))
    }

    /// Embedding'i olan, silinmemiş dosya id'leri (isteğe bağlı tür filtresi).
    pub fn ids_with_embedding(&self, kind: Option<&str>, root_id: Option<i64>) -> Result<Vec<i64>> {
        if self.embed_dim()?.is_none() {
            return Ok(Vec::new());
        }
        let mut sql = String::from("SELECT f.id FROM files f JOIN file_vec v ON v.file_id = f.id WHERE f.status <> 'deleted'");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(k) = kind { args.push(Box::new(k.to_string())); sql.push_str(&format!(" AND f.kind = ?{}", args.len())); }
        if let Some(r) = root_id { args.push(Box::new(r)); sql.push_str(&format!(" AND f.root_id = ?{}", args.len())); }
        let mut st = self.conn.prepare(&sql)?;
        let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        Ok(st.query_map(params_ref.as_slice(), |r| r.get(0))?.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    // ---------- kümeler (spec §7 clusters / cluster_members) ----------

    /// Kapsamdaki eski önerileri (proposed/dismissed) temizler; accepted/applied kalır.
    pub fn clear_proposed_clusters(&self, scope_root_id: i64, scope_path: &str) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM clusters WHERE scope_root_id = ?1 AND scope_path = ?2 AND state IN ('proposed', 'dismissed')", params![scope_root_id, scope_path])?)
    }

    pub fn insert_cluster(&self, c: &NewCluster<'_>, members: &[(i64, f32)]) -> Result<i64> {
        let blob: Option<Vec<u8>> = c.centroid.map(|v| v.iter().flat_map(|x| x.to_le_bytes()).collect());
        self.conn.execute(
            "INSERT INTO clusters(scope_root_id, scope_path, name, suggested_folder, reason, centroid, created_at, state) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'proposed')",
            params![c.scope_root_id, c.scope_path, c.name, c.suggested_folder, c.reason, blob, now_ms()],
        )?;
        let id = self.conn.last_insert_rowid();
        for (fid, dist) in members {
            self.conn.execute("INSERT OR IGNORE INTO cluster_members(cluster_id, file_id, distance) VALUES (?1, ?2, ?3)", params![id, fid, dist])?;
        }
        Ok(id)
    }

    pub fn clusters(&self, scope_root_id: Option<i64>, state: Option<&str>) -> Result<Vec<ClusterRow>> {
        let mut sql = String::from(
            "SELECT c.id, c.scope_root_id, c.scope_path, c.name, c.suggested_folder, c.reason, c.created_at, c.state,
                    (SELECT COUNT(*) FROM cluster_members m JOIN files f ON f.id = m.file_id WHERE m.cluster_id = c.id AND f.status <> 'deleted')
             FROM clusters c WHERE 1 = 1",
        );
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(r) = scope_root_id { args.push(Box::new(r)); sql.push_str(&format!(" AND c.scope_root_id = ?{}", args.len())); }
        if let Some(st) = state { args.push(Box::new(st.to_string())); sql.push_str(&format!(" AND c.state = ?{}", args.len())); }
        sql.push_str(" ORDER BY 9 DESC, c.id");
        let mut st = self.conn.prepare(&sql)?;
        let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let rows = st.query_map(params_ref.as_slice(), |r| {
            Ok(ClusterRow { id: r.get(0)?, scope_root_id: r.get(1)?, scope_path: r.get(2)?, name: r.get(3)?, suggested_folder: r.get(4)?, reason: r.get(5)?, created_at: r.get(6)?, state: r.get(7)?, size: r.get(8)? })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Küme üyeleri, centroid'e yakınlık sırasıyla (silinmişler hariç).
    pub fn cluster_members(&self, cluster_id: i64) -> Result<Vec<(FileRow, f32)>> {
        let mut st = self.conn.prepare(
            "SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error, m.distance
             FROM cluster_members m JOIN files f ON f.id = m.file_id JOIN roots r ON r.id = f.root_id
             WHERE m.cluster_id = ?1 AND f.status <> 'deleted' ORDER BY m.distance",
        )?;
        let rows = st.query_map([cluster_id], |r| Ok((row_to_file(r)?, r.get::<_, f32>(11)?)))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn set_cluster_state(&self, cluster_id: i64, state: &str) -> Result<()> {
        self.conn.execute("UPDATE clusters SET state = ?1 WHERE id = ?2", params![state, cluster_id])?;
        Ok(())
    }

    pub fn update_cluster(&self, cluster_id: i64, name: Option<&str>, suggested_folder: Option<&str>) -> Result<()> {
        if let Some(n) = name {
            self.conn.execute("UPDATE clusters SET name = ?1 WHERE id = ?2", params![n, cluster_id])?;
        }
        if let Some(f) = suggested_folder {
            self.conn.execute("UPDATE clusters SET suggested_folder = ?1 WHERE id = ?2", params![f, cluster_id])?;
        }
        Ok(())
    }

    pub fn remove_cluster_member(&self, cluster_id: i64, file_id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM cluster_members WHERE cluster_id = ?1 AND file_id = ?2", params![cluster_id, file_id])?;
        Ok(())
    }

    pub fn delete_label(&self, file_id: i64, source: &str) -> Result<()> {
        self.conn.execute("DELETE FROM labels WHERE file_id = ?1 AND source = ?2", params![file_id, source])?;
        Ok(())
    }

    /// Son değiştirilen dosyalar (boş sorgu için liste).
    pub fn recent_files(&self, limit: usize) -> Result<Vec<FileRow>> {
        let mut st = self.conn.prepare("SELECT f.id, f.root_id, r.path, f.path, f.name, f.ext, f.size, f.mtime, f.kind, f.status, f.error FROM files f JOIN roots r ON r.id = f.root_id WHERE f.status <> 'deleted' ORDER BY f.mtime DESC LIMIT ?1")?;
        Ok(st.query_map([limit as i64], row_to_file)?.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Ana dosya + WAL boyutu (bellek içi DB'de 0).
    pub fn db_size_bytes(&self) -> u64 {
        let Some(p) = self.path.as_ref() else { return 0 };
        let main = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let wal = std::fs::metadata(format!("{}-wal", p.display())).map(|m| m.len()).unwrap_or(0);
        main + wal
    }

    /// Silinmiş işaretli dosya satırlarını kalıcı siler (content/labels/jobs/cluster_members CASCADE). Vektör satırı
    /// silme anında zaten düşmüştü. Dosya geri gelirse yeniden taranır.
    pub fn purge_deleted(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM files WHERE status = 'deleted'", [])?)
    }

    /// WAL'ı ana dosyaya yazıp sıfırlar (okuyucu varsa kısmen kalabilir; hata sayılmaz).
    pub fn checkpoint_truncate(&self) {
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    /// Depolama temizliği: silinmiş satırları at, FTS'i birleştir, WAL'ı sıfırla, VACUUM ile boş sayfaları geri ver.
    /// Uzun sürebilir (VACUUM dosyayı yeniden yazar); yazıcı bağlantıda, transaction dışında çağrılmalı.
    pub fn cleanup(&self) -> Result<CleanupReport> {
        let before_bytes = self.db_size_bytes();
        let purged = self.purge_deleted()?;
        self.optimize()?;
        self.checkpoint_truncate();
        self.conn.execute_batch("VACUUM;")?;
        self.checkpoint_truncate();
        Ok(CleanupReport { purged, before_bytes, after_bytes: self.db_size_bytes() })
    }

    pub fn optimize(&self) -> Result<()> {
        self.conn.execute("INSERT INTO content_fts(content_fts) VALUES ('optimize')", [])?;
        self.conn.execute_batch("PRAGMA optimize;")?;
        Ok(())
    }
}

fn row_to_file(r: &rusqlite::Row<'_>) -> rusqlite::Result<FileRow> {
    Ok(FileRow {
        id: r.get(0)?,
        root_id: r.get(1)?,
        root_path: r.get(2)?,
        rel_path: r.get(3)?,
        name: r.get(4)?,
        ext: r.get(5)?,
        size: r.get::<_, i64>(6)? as u64,
        mtime_ms: r.get(7)?,
        kind: r.get(8)?,
        status: r.get(9)?,
        error: r.get(10)?,
    })
}

fn row_to_label(r: &rusqlite::Row<'_>) -> rusqlite::Result<Label> {
    Ok(Label {
        file_id: r.get(0)?,
        category: r.get(1)?,
        confidence: r.get::<_, f64>(2)? as f32,
        source: r.get(3)?,
        entities_json: r.get(4)?,
    })
}

fn group_count(conn: &Connection, sql: &str) -> Result<Vec<(String, i64)>> {
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file<'a>(rel: &'a str, name: &'a str, ext: Option<&'a str>, size: u64, mtime: i64) -> FileInput<'a> {
        FileInput { rel_path: rel, name, ext, size, mtime_ms: mtime, ctime_ms: None, inode: None, kind: "document" }
    }

    fn setup() -> (Index, i64) {
        let idx = Index::open_in_memory().unwrap();
        let root = idx.add_root(Path::new("/tmp/dizin-test-root")).unwrap();
        (idx, root.id)
    }

    #[test]
    fn migrates_and_registers_vec() {
        let idx = Index::open_in_memory().unwrap();
        assert_eq!(idx.schema_version().unwrap(), MIGRATIONS.last().unwrap().0);
        assert!(idx.vec_available(), "sqlite-vec kayıtlı olmalı");
        idx.ensure_vec_table(256).unwrap();
        assert!(idx.ensure_vec_table(768).is_err());
    }

    #[test]
    fn upsert_detects_changes_and_queues_jobs() {
        let (idx, root) = setup();
        let a = idx.upsert_file(root, &file("a/kira.pdf", "kira.pdf", Some("pdf"), 10, 1000), 1).unwrap();
        assert!(matches!(a, Upsert::Inserted(_)));
        let b = idx.upsert_file(root, &file("a/kira.pdf", "kira.pdf", Some("pdf"), 10, 1000), 2).unwrap();
        assert!(matches!(b, Upsert::Unchanged(_)));
        let c = idx.upsert_file(root, &file("a/kira.pdf", "kira.pdf", Some("pdf"), 11, 1000), 3).unwrap();
        assert!(matches!(c, Upsert::Changed(_)));
        assert_eq!(idx.pending_jobs("extract").unwrap(), 1);
        let jobs = idx.claim_jobs("extract", 10).unwrap();
        assert_eq!(jobs.len(), 1);
        idx.complete_job(jobs[0].id).unwrap();
        assert_eq!(idx.pending_jobs("extract").unwrap(), 0);
    }

    #[test]
    fn fts_search_folds_turkish_and_returns_original_snippet() {
        let (idx, root) = setup();
        let id = idx.upsert_file(root, &file("Belgeler/Kira Sözleşmesi.pdf", "Kira Sözleşmesi.pdf", Some("pdf"), 10, 1000), 1).unwrap().id();
        idx.set_content(id, &ContentInput { title: Some("KİRA SÖZLEŞMESİ".into()), text_excerpt: Some("Taraflar arasında aylık kira bedeli 25.000 TL olarak belirlenmiştir. Ilık bir gün.".into()), ..Default::default() }).unwrap();
        let other = idx.upsert_file(root, &file("Fatura_2026.pdf", "Fatura_2026.pdf", Some("pdf"), 10, 1000), 1).unwrap().id();
        idx.set_content(other, &ContentInput { text_excerpt: Some("e-Arşiv fatura toplam 1.250 TL".into()), ..Default::default() }).unwrap();

        // ASCII yazım, ş/İ katlanmış
        let hits = idx.search_fts("sozlesme", &SearchFilters::default(), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file.name, "Kira Sözleşmesi.pdf");
        // Noktasız ı: "ilik" → "Ilık"
        let hits = idx.search_fts("ilik", &SearchFilters::default(), 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.as_deref().unwrap().contains("Ilık"), "{:?}", hits[0].snippet);
        // İçerik eşleşmesi + orijinal diakritik snippet
        let hits = idx.search_fts("kira bedeli", &SearchFilters::default(), 10).unwrap();
        assert_eq!(hits[0].file.name, "Kira Sözleşmesi.pdf");
        assert!(hits[0].snippet.as_deref().unwrap().contains("kira bedeli"));
        // Önek (yazma anı seçeneği): "fatu" → fatura; varsayılanda tam terim
        assert!(idx.search_fts("fatu", &SearchFilters::default(), 10).unwrap().is_empty());
        let typing = SearchOptions { prefix_last: true, or_fallback: false };
        let hits = idx.search_fts_opts("fatu", &SearchFilters::default(), 10, &typing).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file.name, "Fatura_2026.pdf");
        // Alt çizgi ayrı token: "2026"
        assert_eq!(idx.search_fts("2026", &SearchFilters::default(), 10).unwrap().len(), 1);
    }

    #[test]
    fn name_outranks_text_and_filters_apply() {
        let (idx, root) = setup();
        let a = idx.upsert_file(root, &file("notlar.txt", "notlar.txt", Some("txt"), 5, 5000), 1).unwrap().id();
        idx.set_content(a, &ContentInput { text_excerpt: Some("fatura fatura fatura ödemesi".into()), ..Default::default() }).unwrap();
        let b = idx.upsert_file(root, &file("Fatura.pdf", "Fatura.pdf", Some("pdf"), 5, 9000), 1).unwrap().id();
        idx.set_content(b, &ContentInput { text_excerpt: Some("içerik".into()), ..Default::default() }).unwrap();
        let hits = idx.search_fts("fatura", &SearchFilters::default(), 10).unwrap();
        assert_eq!(hits[0].file.name, "Fatura.pdf", "ad eşleşmesi önde olmalı");
        let f = SearchFilters { ext: vec!["txt".into()], ..Default::default() };
        let hits = idx.search_fts("fatura", &f, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file.name, "notlar.txt");
        let f = SearchFilters { modified_after_ms: Some(6000), ..Default::default() };
        assert_eq!(idx.search_fts("", &f, 10).unwrap().len(), 1);
    }

    #[test]
    fn deleted_files_leave_the_index() {
        let (idx, root) = setup();
        idx.upsert_file(root, &file("eski.pdf", "eski.pdf", Some("pdf"), 1, 1), 1).unwrap();
        idx.upsert_file(root, &file("yeni.pdf", "yeni.pdf", Some("pdf"), 1, 1), 2).unwrap();
        assert_eq!(idx.mark_unseen_deleted(root, 2).unwrap(), 1);
        assert_eq!(idx.search_fts("eski", &SearchFilters::default(), 10).unwrap().len(), 0);
        assert!(idx.get_content(1).unwrap().is_none(), "silinen dosyanın içeriği kalmaz");
        assert_eq!(idx.search_fts("yeni", &SearchFilters::default(), 10).unwrap().len(), 1);
        // Geri gelirse yeniden 'new'
        let r = idx.upsert_file(root, &file("eski.pdf", "eski.pdf", Some("pdf"), 1, 1), 3).unwrap();
        assert!(matches!(r, Upsert::Changed(_)));
        assert_eq!(idx.search_fts("eski", &SearchFilters::default(), 10).unwrap().len(), 1);
        let s = idx.stats().unwrap();
        assert_eq!(s.files_total, 2);
    }

    #[test]
    fn nfd_paths_are_stored_nfc() {
        let (idx, root) = setup();
        let nfd = "Bilirkis\u{327}ilik.pdf";
        let id = idx.upsert_file(root, &file(nfd, nfd, Some("pdf"), 1, 1), 1).unwrap().id();
        let f = idx.get_file(id).unwrap().unwrap();
        assert_eq!(f.name, "Bilirkişilik.pdf");
        assert_eq!(idx.search_fts("bilirkişilik", &SearchFilters::default(), 10).unwrap().len(), 1);
        assert!(idx.find_file(root, nfd).unwrap().is_some());
    }

    #[test]
    fn stemming_and_or_fallback() {
        // Kök en az 4 karakter; önek eşleşmesi olduğu için fazla kırpma zararsız ("beyannam"* → beyanname, beyannamesi)
        assert!("beyanname".starts_with(&Index::stem("beyannamesi")));
        assert_eq!(Index::stem("velayetin"), "velayet");
        assert_eq!(Index::stem("davasi"), "dava");
        assert_eq!(Index::stem("kira"), "kira");
        assert_eq!(Index::stem("haklari"), "haklar");
        assert_eq!(Index::stem("evraki"), "evrak");
        let (and, _, toks) = Index::build_match("yurt dışına çıkmak için hangi evraklar lazım");
        assert!(!and.unwrap().contains("icin") && !toks.contains(&"hangi".to_string()));
        let (and, or, _) = Index::build_match("velayetin değiştirilmesi davası");
        let and = and.unwrap();
        assert!(and.starts_with("\"velayet\" AND ") && and.ends_with("\"dava\"*"), "{and}");
        assert!(or.unwrap().contains(" OR "));
        let (idx, root) = setup();
        let id = idx.upsert_file(root, &file("VELAYETİN DEĞİŞTİRİLMESİ.pdf", "VELAYETİN DEĞİŞTİRİLMESİ.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        idx.set_content(id, &ContentInput { text_excerpt: Some("velayet davası hakkında".into()), ..Default::default() }).unwrap();
        let hits = idx.search_fts("velayetin değiştirilmesi davası", &SearchFilters::default(), 10).unwrap();
        assert_eq!(hits.len(), 1);
        // "beyannamesi" ↔ "beyanname"
        let id2 = idx.upsert_file(root, &file("insan haklari evrensel beyanname-7217.pdf", "insan haklari evrensel beyanname-7217.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        idx.set_content(id2, &ContentInput { text_excerpt: Some("Birleşmiş Milletler".into()), ..Default::default() }).unwrap();
        let hits = idx.search_fts("insan hakları evrensel beyannamesi", &SearchFilters::default(), 10).unwrap();
        assert_eq!(hits.first().map(|h| h.file.id), Some(id2));
        // OR geri dönüşü (seçenekle): bir token uymasa da bulunur; kapalıyken boş
        assert!(idx.search_fts("insan hakları beyannamesi metni yok", &SearchFilters::default(), 10).unwrap().is_empty());
        let opts = SearchOptions { prefix_last: false, or_fallback: true };
        let hits = idx.search_fts_opts("insan hakları beyannamesi metni yok", &SearchFilters::default(), 10, &opts).unwrap();
        assert_eq!(hits.first().map(|h| h.file.id), Some(id2));
    }

    #[test]
    fn folder_listing_and_root_removal() {
        let (idx, root) = setup();
        for (p, n) in [("a.pdf", "a.pdf"), ("Belgeler/b.pdf", "b.pdf"), ("Belgeler/Fatura/c.pdf", "c.pdf"), ("Belgeler/Fatura/d.pdf", "d.pdf"), ("Kod/e.rs", "e.rs")] {
            idx.upsert_file(root, &file(p, n, Some("pdf"), 1, 1), 1).unwrap();
        }
        let (dirs, files) = idx.list_folder(root, "").unwrap();
        assert_eq!(dirs, vec![("Belgeler".to_string(), 3), ("Kod".to_string(), 1)]);
        assert_eq!(files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["a.pdf"]);
        let (dirs, files) = idx.list_folder(root, "Belgeler").unwrap();
        assert_eq!(dirs, vec![("Fatura".to_string(), 2)]);
        assert_eq!(files.len(), 1);
        let (dirs, files) = idx.list_folder(root, "Belgeler/Fatura/").unwrap();
        assert!(dirs.is_empty());
        assert_eq!(files.len(), 2);
        assert_eq!(idx.remove_root(root).unwrap(), 5);
        assert!(idx.roots().unwrap().is_empty());
        assert_eq!(idx.search_fts("pdf", &SearchFilters::default(), 10).unwrap().len(), 0);
    }

    #[test]
    fn rename_keeps_content_and_updates_search() {
        let (idx, root) = setup();
        let id = idx.upsert_file(root, &file("Downloads/kira.pdf", "kira.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        idx.set_content(id, &ContentInput { text_excerpt: Some("aylık kira bedeli".into()), ..Default::default() }).unwrap();
        idx.rename_file(id, "Belgeler/Sözleşmeler/Kira 2025.pdf").unwrap();
        let f = idx.get_file(id).unwrap().unwrap();
        assert_eq!((f.rel_path.as_str(), f.name.as_str(), f.ext.as_deref()), ("Belgeler/Sözleşmeler/Kira 2025.pdf", "Kira 2025.pdf", Some("pdf")));
        assert_eq!(idx.search_fts("sozlesmeler", &SearchFilters::default(), 10).unwrap().len(), 1);
        assert_eq!(idx.search_fts("bedeli", &SearchFilters::default(), 10).unwrap().len(), 1);
        assert_eq!(idx.search_fts("downloads", &SearchFilters::default(), 10).unwrap().len(), 0);
        assert!(idx.find_by_abs_path(Path::new("/tmp/dizin-test-root/Belgeler/Sözleşmeler/Kira 2025.pdf")).unwrap().is_some());
    }

    #[test]
    fn cluster_tables_roundtrip() {
        let (idx, root) = setup();
        let a = idx.upsert_file(root, &file("a.pdf", "a.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        let b = idx.upsert_file(root, &file("b.pdf", "b.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        let cid = idx.insert_cluster(&NewCluster { scope_root_id: root, scope_path: "", name: "Faturalar", suggested_folder: "Belgeler/Faturalar", reason: "test", centroid: Some(&[0.1, 0.2]) }, &[(a, 0.1), (b, 0.3)]).unwrap();
        let cs = idx.clusters(Some(root), Some("proposed")).unwrap();
        assert_eq!(cs.len(), 1);
        assert_eq!((cs[0].size, cs[0].name.as_deref()), (2, Some("Faturalar")));
        let m = idx.cluster_members(cid).unwrap();
        assert_eq!(m.iter().map(|(f, _)| f.id).collect::<Vec<_>>(), vec![a, b]);
        idx.update_cluster(cid, Some("Fatura ve Dekontlar"), None).unwrap();
        idx.set_cluster_state(cid, "applied").unwrap();
        assert_eq!(idx.clusters(Some(root), Some("proposed")).unwrap().len(), 0);
        assert_eq!(idx.clear_proposed_clusters(root, "").unwrap(), 0, "applied silinmez");
        assert_eq!(idx.clusters(Some(root), None).unwrap()[0].name.as_deref(), Some("Fatura ve Dekontlar"));
    }

    #[test]
    fn rebuild_fts_restores_search() {
        let (idx, root) = setup();
        let id = idx.upsert_file(root, &file("x.pdf", "x.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        idx.set_content(id, &ContentInput { text_excerpt: Some("özel kelime zümrüt".into()), ..Default::default() }).unwrap();
        idx.rebuild_fts().unwrap();
        assert_eq!(idx.search_fts("zumrut", &SearchFilters::default(), 10).unwrap().len(), 1);
    }

    #[test]
    fn vec_set_knn_replace_delete_and_dim_check() {
        let (idx, root) = setup();
        assert_eq!(idx.embed_dim().unwrap(), None);
        assert!(idx.knn(&[1.0, 0.0, 0.0, 0.0], 5).unwrap().is_empty(), "tablo yokken boş");
        assert!(idx.set_embedding(1, &[1.0, 0.0, 0.0, 0.0]).is_err(), "tablo yokken hata");
        idx.ensure_vec_table(4).unwrap();
        assert_eq!(idx.embed_dim().unwrap(), Some(4));
        let a = idx.upsert_file(root, &file("a.pdf", "a.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        let b = idx.upsert_file(root, &file("b.pdf", "b.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        let c = idx.upsert_file(root, &file("c.jpg", "c.jpg", Some("jpg"), 1, 1), 1).unwrap().id();
        idx.set_embedding(a, &[1.0, 0.0, 0.0, 0.0]).unwrap();
        idx.set_embedding(b, &[0.0, 1.0, 0.0, 0.0]).unwrap();
        idx.set_embedding(c, &[0.8, 0.6, 0.0, 0.0]).unwrap();
        assert_eq!(idx.embedding_count().unwrap(), 3);
        assert!(idx.has_embedding(a).unwrap() && !idx.has_embedding(999).unwrap());
        // Boyut uyuşmazlığı
        assert!(idx.set_embedding(a, &[1.0, 0.0]).is_err());
        assert!(idx.knn(&[1.0, 0.0], 5).is_err());
        // Sıra: a (0), c (~0.63), b (1.41)
        let hits = idx.knn(&[1.0, 0.0, 0.0, 0.0], 10).unwrap();
        assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), vec![a, c, b]);
        assert!(hits[0].1 < 1e-6 && hits[1].1 < hits[2].1);
        assert_eq!(idx.knn(&[1.0, 0.0, 0.0, 0.0], 1).unwrap().len(), 1);
        // Replace: b yeni vektörüyle [0.99, 0.01] sorgusuna en yakın (eskisiyle en uzak olurdu)
        idx.set_embedding(b, &[0.99, 0.01, 0.0, 0.0]).unwrap();
        assert_eq!(idx.embedding_count().unwrap(), 3);
        assert_eq!(idx.knn(&[0.99, 0.01, 0.0, 0.0], 10).unwrap().iter().map(|h| h.0).collect::<Vec<_>>(), vec![b, a, c]);
        // Silinen dosya knn'den düşer
        assert!(idx.mark_deleted_by_path(root, "b.pdf").unwrap());
        assert!(!idx.has_embedding(b).unwrap());
        assert_eq!(idx.knn(&[1.0, 0.0, 0.0, 0.0], 10).unwrap().iter().map(|h| h.0).collect::<Vec<_>>(), vec![a, c]);
        // Değişen dosyanın vektörü düşer
        assert!(matches!(idx.upsert_file(root, &file("a.pdf", "a.pdf", Some("pdf"), 2, 1), 2).unwrap(), Upsert::Changed(_)));
        assert!(!idx.has_embedding(a).unwrap());
        idx.delete_embedding(c).unwrap();
        idx.delete_embedding(999).unwrap();
        assert_eq!(idx.embedding_count().unwrap(), 0);
        assert_eq!(idx.stats().unwrap().embeddings, 0);
    }

    #[test]
    fn get_files_filtered_applies_ext_and_status() {
        let (idx, root) = setup();
        let a = idx.upsert_file(root, &file("a.pdf", "a.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        let b = idx.upsert_file(root, &file("b.txt", "b.txt", Some("txt"), 1, 1), 1).unwrap().id();
        let c = idx.upsert_file(root, &file("c.pdf", "c.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        idx.mark_deleted_by_path(root, "c.pdf").unwrap();
        let f = SearchFilters { ext: vec!["PDF".into()], ..Default::default() };
        let rows = idx.get_files_filtered(&[a, b, c, 999], &f).unwrap();
        assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![a]);
        assert_eq!(idx.get_files_filtered(&[a, b, c], &SearchFilters::default()).unwrap().len(), 2);
        assert!(idx.get_files_filtered(&[], &SearchFilters::default()).unwrap().is_empty());
    }

    #[test]
    fn labels_set_effective_clear() {
        let (idx, root) = setup();
        let a = idx.upsert_file(root, &file("a.pdf", "a.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        assert!(idx.effective_label(a).unwrap().is_none());
        idx.set_label(a, "fatura", 0.6, "rule", None).unwrap();
        assert_eq!(idx.effective_label(a).unwrap().unwrap().source, "rule");
        idx.set_label(a, "sozlesme", 0.9, "llm", Some("{\"taraf\":\"x\"}")).unwrap();
        assert_eq!(idx.effective_label(a).unwrap().unwrap().category, "sozlesme");
        // Aynı kaynak → güncelleme, kayıt sayısı artmaz
        idx.set_label(a, "sozlesme", 0.95, "llm", None).unwrap();
        let ls = idx.labels_for(a).unwrap();
        assert_eq!(ls.len(), 2);
        assert!((ls[0].confidence - 0.95).abs() < 1e-6 && ls[0].entities_json.is_none());
        idx.set_label(a, "kira", 1.0, "user", None).unwrap();
        assert_eq!(idx.effective_label(a).unwrap().unwrap().category, "kira");
        assert_eq!(idx.stats().unwrap().labels, 3);
        idx.clear_auto_labels(a).unwrap();
        let ls = idx.labels_for(a).unwrap();
        assert_eq!(ls.len(), 1);
        assert_eq!(ls[0].source, "user");
        assert_eq!(idx.effective_label(a).unwrap().unwrap().category, "kira");
        // Değişen dosyada da yalnızca kullanıcı etiketi kalır
        idx.set_label(a, "fatura", 0.6, "rule", None).unwrap();
        idx.upsert_file(root, &file("a.pdf", "a.pdf", Some("pdf"), 2, 1), 2).unwrap();
        assert_eq!(idx.labels_for(a).unwrap().len(), 1);
        let b = idx.upsert_file(root, &file("b.pdf", "b.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        idx.set_label(b, "kira", 0.7, "rule", None).unwrap();
        assert_eq!(idx.label_counts().unwrap(), vec![("kira".to_string(), 2)]);
        assert_eq!(idx.labels_count("kira").unwrap(), 2);
    }

    #[test]
    fn docs_for_embedding_folder_tail() {
        let (idx, root) = setup();
        let a = idx.upsert_file(root, &file("x/y/z/a.pdf", "a.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        let b = idx.upsert_file(root, &file("b.pdf", "b.pdf", Some("pdf"), 1, 1), 1).unwrap().id();
        let c = idx.upsert_file(root, &file("k/c.png", "c.png", Some("png"), 1, 1), 1).unwrap().id();
        idx.set_content(a, &ContentInput { title: Some("Başlık".into()), text_excerpt: Some("metin".into()), ..Default::default() }).unwrap();
        let docs = idx.docs_for_embedding(&[c, a, b, 999]).unwrap();
        assert_eq!(docs.iter().map(|d| d.file_id).collect::<Vec<_>>(), vec![c, a, b], "sıra korunur, yok olan atlanır");
        assert_eq!(docs[0].folder_tail, "k");
        assert_eq!(docs[1].folder_tail, "y/z");
        assert_eq!(docs[1].title.as_deref(), Some("Başlık"));
        assert_eq!(docs[1].excerpt.as_deref(), Some("metin"));
        assert_eq!(docs[2].folder_tail, "");
        assert!(docs[2].title.is_none() && docs[2].ext.as_deref() == Some("pdf"));
    }

    #[test]
    fn opens_on_disk_with_wal() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("index.db");
        let idx = Index::open(&p).unwrap();
        let mode: String = idx.conn().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode, "wal");
        drop(idx);
        let idx2 = Index::open(&p).unwrap();
        assert_eq!(idx2.schema_version().unwrap(), MIGRATIONS.last().unwrap().0);
    }
}

#[cfg(test)]
mod bulk_tests {
    use super::*;

    #[test]
    fn bulk_dirs_detected_but_root_and_mixed_dirs_spared() {
        let idx = Index::open_in_memory().unwrap();
        let root = idx.add_root(Path::new("/tmp/kok")).unwrap().id;
        let add = |rel: &str, ext: &str| {
            let name = rel.rsplit('/').next().unwrap();
            let f = FileInput { rel_path: rel, name, ext: Some(ext), size: 10, mtime_ms: 1, ctime_ms: None, inode: None, kind: "document" };
            idx.upsert_file(root, &f, 1).unwrap();
        };
        for i in 0..250 {
            add(&format!("dump/k{i}.json"), "json");
        }
        for i in 0..250 {
            add(&format!("k{i}.pdf"), "pdf"); // kök klasör: hiçbir zaman toplu sayılmaz
        }
        for i in 0..250 {
            add(&format!("karisik/a{i}.pdf"), "pdf");
        }
        for i in 0..100 {
            add(&format!("karisik/b{i}.docx"), "docx"); // pdf payı %71 < %90 → toplu değil
        }
        let n = idx.refresh_bulk_files(200, 0.9).unwrap();
        assert_eq!(n, 250, "yalnızca dump/ json'ları");
        let dump_bulk: i64 = idx.conn().query_row("SELECT COUNT(*) FROM bulk_files b JOIN files f ON f.id = b.id WHERE f.path LIKE 'dump/%'", [], |r| r.get(0)).unwrap();
        assert_eq!(dump_bulk, 250);
        // İşleri düşürme
        for id in idx.conn().prepare("SELECT id FROM files").unwrap().query_map([], |r| r.get::<_, i64>(0)).unwrap().flatten() {
            idx.enqueue("label", id, 5).unwrap();
        }
        assert_eq!(idx.drop_ai_jobs_for_bulk().unwrap(), 250);
        assert_eq!(idx.pending_jobs("label").unwrap(), 600);
    }
}

#[cfg(test)]
mod vec_dim_tests {
    use super::*;

    #[test]
    fn reset_vec_table_switches_dimension_and_clears_vectors() {
        let idx = Index::open_in_memory().unwrap();
        let root = idx.add_root(Path::new("/tmp/kok")).unwrap().id;
        let f = FileInput { rel_path: "a.txt", name: "a.txt", ext: Some("txt"), size: 1, mtime_ms: 1, ctime_ms: None, inode: None, kind: "document" };
        let id = match idx.upsert_file(root, &f, 1).unwrap() { Upsert::Inserted(id) => id, _ => panic!() };
        idx.ensure_vec_table(256).unwrap();
        idx.set_embedding(id, &vec![0.1; 256]).unwrap();
        assert_eq!(idx.embed_dim().unwrap(), Some(256));
        assert!(idx.ensure_vec_table(768).is_err(), "boyut uyuşmazlığı hata olmalı");
        idx.reset_vec_table(768).unwrap();
        assert_eq!(idx.embed_dim().unwrap(), Some(768));
        assert!(idx.get_embedding(id).unwrap().is_none(), "eski vektör silinmeli");
        idx.set_embedding(id, &vec![0.2; 768]).unwrap();
        assert_eq!(idx.get_embedding(id).unwrap().unwrap().len(), 768);
    }
}

#[cfg(test)]
mod transient_error_tests {
    use super::*;

    #[test]
    fn label_failure_does_not_mark_file_error_and_transients_requeue() {
        let idx = Index::open_in_memory().unwrap();
        let root = idx.add_root(Path::new("/tmp/kok")).unwrap().id;
        let mk = |rel: &str, ext: &str| {
            let f = FileInput { rel_path: rel, name: rel, ext: Some(ext), size: 1, mtime_ms: 1, ctime_ms: None, inode: None, kind: "document" };
            match idx.upsert_file(root, &f, 1).unwrap() { Upsert::Inserted(id) => id, _ => panic!() }
        };
        let a = mk("a.txt", "txt");
        idx.conn().execute("UPDATE files SET status = 'extracted' WHERE id = ?1", [a]).unwrap();
        idx.enqueue("label", a, 5).unwrap();
        for _ in 0..JOB_MAX_ATTEMPTS {
            idx.conn().execute("UPDATE jobs SET not_before = NULL", []).unwrap(); // geri alma süresini atla
            let job = idx.claim_jobs("label", 10).unwrap().into_iter().next().unwrap();
            idx.fail_job(&job, "POST http://127.0.0.1:1/v1/chat/completions: error sending request").unwrap();
        }
        assert_eq!(idx.pending_jobs("label").unwrap(), 0, "iş düşmeli");
        let st: String = idx.conn().query_row("SELECT status FROM files WHERE id = ?1", [a], |r| r.get(0)).unwrap();
        assert_eq!(st, "extracted", "etiket hatası dosyayı error yapmamalı");
        // Eski kayıtlar: error'da kalmış AI hatası ve pdfium hatası
        let b = mk("b.pdf", "pdf");
        idx.set_error(b, "pdfium kütüphanesi yok (DIZIN_PDFIUM_DIR)").unwrap();
        let c = mk("c.txt", "txt");
        idx.set_error(c, "POST http://127.0.0.1:1/v1/embeddings: error sending request").unwrap();
        let (ai_n, pdf_n) = idx.requeue_transient_errors(true).unwrap();
        assert_eq!((ai_n, pdf_n), (1, 1));
        let stb: String = idx.conn().query_row("SELECT status FROM files WHERE id = ?1", [b], |r| r.get(0)).unwrap();
        assert_eq!(stb, "new", "pdfium hatası yeniden çıkarmaya dönmeli");
        let jb: i64 = idx.conn().query_row("SELECT COUNT(*) FROM jobs WHERE kind = 'extract' AND file_id = ?1", [b], |r| r.get(0)).unwrap();
        assert_eq!(jb, 1);
        let st: String = idx.conn().query_row("SELECT status FROM files WHERE id = ?1", [c], |r| r.get(0)).unwrap();
        assert_eq!(st, "extracted");
    }
}
