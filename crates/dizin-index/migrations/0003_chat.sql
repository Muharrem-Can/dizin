-- Sohbet geçmişi (0.2.0): konu başlıkları ve mesajlar; kaynaklar JSON (UI Hit[]). Dosya silinse de mesaj kalır.
CREATE TABLE chat_threads (
  id         INTEGER PRIMARY KEY,
  title      TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE chat_messages (
  id           INTEGER PRIMARY KEY,
  thread_id    INTEGER NOT NULL REFERENCES chat_threads(id) ON DELETE CASCADE,
  role         TEXT NOT NULL,            -- user|assistant
  text         TEXT NOT NULL,
  sources_json TEXT,
  file_id      INTEGER,
  created_at   INTEGER NOT NULL
);
CREATE INDEX idx_chat_messages_thread ON chat_messages(thread_id, id);
