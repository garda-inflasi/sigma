-- Nilai enum untuk skema EWS lengkap (000144) dan sumber data opsional (000145):
--   jenis_ews     DEVIASI_PREDIKSI (harga aktual menyimpang dari proyeksi) dan GANGGUAN_LOGISTIK (jalan terganggu)
--   status_sumber NONAKTIF (sumber opsional yang sengaja tidak dipakai, mis. tanpa kunci API)
-- Nilai enum baru dipisah dari migrasi yang memakainya dan dijalankan di luar transaksi.
--
-- Down membuat ulang enum tanpa nilai itu (PostgreSQL tidak bisa menghapus nilai enum). Baris yang memakainya
-- dipetakan: alert ke ANOMALI_DATA, sumber NONAKTIF ke BELUM_AKTIF; aturan kedua metrik baru dihapus.

-- +goose NO TRANSACTION
-- +goose Up
-- +goose StatementBegin
ALTER TYPE jenis_ews ADD VALUE IF NOT EXISTS 'DEVIASI_PREDIKSI';
-- +goose StatementEnd
-- +goose StatementBegin
ALTER TYPE jenis_ews ADD VALUE IF NOT EXISTS 'GANGGUAN_LOGISTIK';
-- +goose StatementEnd
-- +goose StatementBegin
ALTER TYPE status_sumber ADD VALUE IF NOT EXISTS 'NONAKTIF';
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DELETE FROM aturan_siklus WHERE jenis_ews::text IN ('DEVIASI_PREDIKSI', 'GANGGUAN_LOGISTIK');
DELETE FROM aturan_ews WHERE jenis::text IN ('DEVIASI_PREDIKSI', 'GANGGUAN_LOGISTIK');
ALTER TYPE jenis_ews RENAME TO jenis_ews_lama;
CREATE TYPE jenis_ews AS ENUM ('LONJAKAN_HARGA', 'KELANGKAAN_STOK', 'ANOMALI_CUACA', 'OVER_SUPPLY', 'ANOMALI_DATA');
ALTER TABLE ews_alert ALTER COLUMN jenis TYPE jenis_ews
    USING (CASE WHEN jenis::text IN ('DEVIASI_PREDIKSI', 'GANGGUAN_LOGISTIK') THEN 'ANOMALI_DATA' ELSE jenis::text END)::jenis_ews;
ALTER TABLE aturan_ews ALTER COLUMN jenis TYPE jenis_ews USING jenis::text::jenis_ews;
ALTER TABLE aturan_siklus ALTER COLUMN jenis_ews TYPE jenis_ews USING jenis_ews::text::jenis_ews;
DROP TYPE jenis_ews_lama;
-- +goose StatementEnd
-- +goose StatementBegin
ALTER TABLE sumber_data ALTER COLUMN status DROP DEFAULT;
ALTER TYPE status_sumber RENAME TO status_sumber_lama;
CREATE TYPE status_sumber AS ENUM ('SEHAT', 'TERTUNDA', 'GAGAL', 'DIJEDA', 'BELUM_AKTIF');
ALTER TABLE sumber_data ALTER COLUMN status TYPE status_sumber
    USING (CASE WHEN status::text = 'NONAKTIF' THEN 'BELUM_AKTIF' ELSE status::text END)::status_sumber;
ALTER TABLE sumber_data ALTER COLUMN status SET DEFAULT 'SEHAT';
DROP TYPE status_sumber_lama;
-- +goose StatementEnd
