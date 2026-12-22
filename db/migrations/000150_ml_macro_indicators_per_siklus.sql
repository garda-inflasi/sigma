-- Blok makro siklus ML (`ml_macro_indicators`, migrasi 000135) mulai diisi layanan ML: indikator BPS dari
-- `indikator_makro` yang dibaca setiap siklus, paling banyak 600 baris per siklus. Pembacanya (blok `makro` di
-- `/v1/dashboard/eksekutif`, `/v1/policy-brief`) dan penggantian baris siklus yang sama selalu menyaring
-- `cycle_id`; tanpa indeks ini setiap baca memindai seluruh tabel, begitu pula ON DELETE CASCADE saat siklus dihapus.
-- Tabel masih kosong sebelum layanan ML versi ini berjalan, jadi indeks dibuat seketika.

-- +goose Up
-- +goose StatementBegin
CREATE INDEX IF NOT EXISTS idx_ml_macro_indicators_cycle
    ON ml_macro_indicators (cycle_id, domain, periode DESC);
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP INDEX IF EXISTS idx_ml_macro_indicators_cycle;
-- +goose StatementEnd
