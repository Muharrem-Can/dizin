-- Dizin indeks şeması v1 (spec v0.2 §7). Tek SQLite dosyası, WAL.
-- Katlanmış sütunlar FTS5 için: NFC + Türkçe küçük harf + ı→i/ş→s… + hafif ek kırpma (dizin_core::text::fold_stem).
-- Kırpma indeks ve sorguya simetrik uygulanır; böylece sorgular tam terim eşleşmesiyle (önek taraması olmadan) hızlı kalır.

CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE roots (
  id       INTEGER PRIMARY KEY,
  path     TEXT NOT NULL UNIQUE,        -- mutlak, NFC
  enabled  INTEGER NOT NULL DEFAULT 1,
  added_at INTEGER NOT NULL             -- unix ms
);

CREATE TABLE files (
  id           INTEGER PRIMARY KEY,
  root_id      INTEGER NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  path         TEXT NOT NULL,           -- root'a göre relatif, '/' ayırıcılı, NFC
  name         TEXT NOT NULL,           -- NFC
  name_fold    TEXT NOT NULL,           -- fold_stem(name): FTS için katlanmış + kök kırpılmış
  path_fold    TEXT NOT NULL,           -- tr_fold(path): LIKE önek filtresi için (kırpılmamış)
  path_stem    TEXT NOT NULL,           -- fold_stem(path): FTS için
  ext          TEXT,                    -- küçük harf, noktasız
  size         INTEGER NOT NULL,
  mtime        INTEGER NOT NULL,        -- unix ms
  ctime        INTEGER,
  inode        INTEGER,
  content_hash BLOB,                    -- blake3(ilk 1 MB) + boyut
  kind         TEXT NOT NULL,           -- document|image|video|audio|code|archive|installer|other
  status       TEXT NOT NULL DEFAULT 'new', -- new|extracted|embedded|labeled|error|deleted
  error        TEXT,
  seen_at      INTEGER NOT NULL,
  UNIQUE(root_id, path)
);
CREATE INDEX idx_files_mtime  ON files(mtime);
CREATE INDEX idx_files_ext    ON files(ext);
CREATE INDEX idx_files_hash   ON files(content_hash);
CREATE INDEX idx_files_status ON files(status);
CREATE INDEX idx_files_seen   ON files(root_id, seen_at);

CREATE TABLE content (
  file_id      INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  title        TEXT,
  text_excerpt TEXT,                    -- ilk ~4.000 karakter
  title_fold   TEXT,                    -- fold_stem(title)
  text_fold    TEXT,                    -- fold_stem(text_excerpt)
  page_count   INTEGER,
  lang         TEXT,
  exif_json    TEXT,
  phash        BLOB,
  extracted_at INTEGER
);

-- FTS5 external content kaynağı: files ⋈ content. FTS kendi metin kopyasını tutmaz; snippet()/highlight() bu view'dan okur.
-- Senkron Rust tarafında yapılır (Index::fts_delete / fts_insert), tetikleyici yok; Index::rebuild_fts() onarım içindir.
CREATE VIEW fts_source AS
  SELECT f.id AS id,
         f.name_fold AS name,
         c.title_fold AS title,
         c.text_fold AS text_excerpt,
         f.path_stem AS path
  FROM files f LEFT JOIN content c ON c.file_id = f.id;

-- tokenchars '_-' bilinçli olarak YOK: "faiz_hesaplama_tablosu" → faiz, hesaplama, tablosu (ayrı token) — arama için daha iyi.
CREATE VIRTUAL TABLE content_fts USING fts5(
  name, title, text_excerpt, path,
  content='fts_source', content_rowid='id',
  tokenize = "unicode61 remove_diacritics 2"
);

CREATE TABLE labels (
  file_id       INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
  category      TEXT NOT NULL,
  confidence    REAL NOT NULL,
  source        TEXT NOT NULL,          -- rule|llm|user
  entities_json TEXT,
  PRIMARY KEY (file_id, source)
);
CREATE INDEX idx_labels_category ON labels(category);

CREATE TABLE clusters (
  id               INTEGER PRIMARY KEY,
  scope_root_id    INTEGER REFERENCES roots(id),
  scope_path       TEXT,
  name             TEXT,
  suggested_folder TEXT,
  reason           TEXT,
  centroid         BLOB,
  created_at       INTEGER NOT NULL,
  state            TEXT NOT NULL DEFAULT 'proposed' -- proposed|accepted|dismissed|applied
);
CREATE TABLE cluster_members (
  cluster_id INTEGER REFERENCES clusters(id) ON DELETE CASCADE,
  file_id    INTEGER REFERENCES files(id) ON DELETE CASCADE,
  distance   REAL,
  PRIMARY KEY (cluster_id, file_id)
);

CREATE TABLE actions (
  id         INTEGER PRIMARY KEY,
  batch_id   TEXT NOT NULL,
  kind       TEXT NOT NULL,             -- move|rename|mkdir|trash
  src        TEXT NOT NULL,
  dst        TEXT,
  applied_at INTEGER NOT NULL,
  undone_at  INTEGER
);
CREATE INDEX idx_actions_batch ON actions(batch_id);

CREATE TABLE jobs (
  id         INTEGER PRIMARY KEY,
  kind       TEXT NOT NULL,             -- extract|embed|label|cluster
  file_id    INTEGER REFERENCES files(id) ON DELETE CASCADE,
  priority   INTEGER NOT NULL DEFAULT 5,
  attempts   INTEGER NOT NULL DEFAULT 0,
  not_before INTEGER,
  last_error TEXT,
  UNIQUE(kind, file_id)
);
CREATE INDEX idx_jobs_kind ON jobs(kind, priority, id);
