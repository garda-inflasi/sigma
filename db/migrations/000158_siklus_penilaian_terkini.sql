-- +goose Up
-- +goose StatementBegin
-- `alasan` adalah foto saat siklus dibuka dan tidak berubah. Halaman perlu alasan yang berlaku sekarang, jadi hasil
-- setiap evaluasi disimpan di samping foto itu.
ALTER TABLE siklus_ekonomi ADD COLUMN IF NOT EXISTS penilaian JSONB;
ALTER TABLE siklus_ekonomi ADD COLUMN IF NOT EXISTS dinilai_pada TIMESTAMPTZ;
COMMENT ON COLUMN siklus_ekonomi.penilaian IS 'Alasan menurut evaluasi terakhir (bentuk sama dengan alasan). NULL = belum pernah dinilai ulang.';
COMMENT ON COLUMN siklus_ekonomi.dinilai_pada IS 'Waktu evaluasi terakhir yang mengisi penilaian.';
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
ALTER TABLE siklus_ekonomi DROP COLUMN IF EXISTS dinilai_pada;
ALTER TABLE siklus_ekonomi DROP COLUMN IF EXISTS penilaian;
-- +goose StatementEnd
