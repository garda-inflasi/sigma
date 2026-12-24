-- Berkas harga yang sudah dipakai pelatihan ML terakhir yang berhasil.
--
-- Pelatihan tiap jam dan saat layanan menyala dilewati bila semua run harga di crawl_runs sudah tercatat di sini. Tanpa
-- isi awal, siklus pertama setelah migrasi ini tetap melatih sekali lalu mencatat semuanya.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE IF NOT EXISTS ml_training_inputs (
    crawl_run_id   TEXT        PRIMARY KEY,
    payload_sha256 TEXT        NOT NULL DEFAULT '',
    dilatih_pada   TIMESTAMPTZ NOT NULL DEFAULT now()
);

COMMENT ON TABLE ml_training_inputs IS 'Run harga (crawl_runs.run_id) yang sudah masuk pelatihan ML yang berhasil; dasar melewati pelatihan tanpa data baru.';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE ON public.ml_training_inputs TO garda_aplikasi;
    END IF;
END $$;

-- SP2KP menerbitkan harga suatu hari pada sore hari itu, jadi dibaca lagi pukul 16 dan 18 WIB.
UPDATE sumber_data SET jadwal_cron = '0 6,16,18 * * *' WHERE kode = 'SRC-SP2KP' AND jadwal_cron = '0 6 * * *';
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
UPDATE sumber_data SET jadwal_cron = '0 6 * * *' WHERE kode = 'SRC-SP2KP' AND jadwal_cron = '0 6,16,18 * * *';
DROP TABLE IF EXISTS ml_training_inputs;
-- +goose StatementEnd
