-- jobs(file_id) indeksi: dosya başına iş silme (silinen/hariç tutulan dosya, kök kaldırma) UNIQUE(kind, file_id)
-- ile file_id'den aranamıyordu → her silme tam tarama (125k işte 100k silme saatler sürdü, 3 Eyl 2026).
CREATE INDEX IF NOT EXISTS idx_jobs_file ON jobs(file_id);
