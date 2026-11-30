-- Belge olguları (0.3.0): sohbet "işlem" modu için LLM ile bir kez çıkarılan yapılandırılmış bilgi (ör. fatura: satıcı, tarih, tutar).
-- İçerik değişince (content_hash) yeniden çıkarılır. Dosya silinince düşer.
CREATE TABLE doc_facts (
  file_id      INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
  kind         TEXT NOT NULL,             -- invoice
  json         TEXT NOT NULL,
  content_hash BLOB,
  created_at   INTEGER NOT NULL,
  PRIMARY KEY (file_id, kind)
);
