-- Riwayat pelatihan ML: satu baris per pelatihan yang dijalankan.
--
-- ml_training_cycles hanya menyimpan satu baris per jam: pelatihan ulang di jam yang sama menimpanya, dan pelatihan
-- yang gagal atau dilewati tidak punya baris. Tabel ini mencatat semuanya beserta pemicunya.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE IF NOT EXISTS ml_training_runs (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    cycle_id    VARCHAR(40),
    mulai       TIMESTAMPTZ NOT NULL,
    selesai     TIMESTAMPTZ NOT NULL,
    status      VARCHAR(16) NOT NULL,
    pemicu      VARCHAR(16) NOT NULL,
    sumber      VARCHAR(32),
    dataset     VARCHAR(80),
    harga_sampai DATE,
    jumlah_seri INTEGER     NOT NULL DEFAULT 0,
    pesan       TEXT        NOT NULL DEFAULT '',
    ringkasan   JSONB       NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT ck_ml_training_runs_status CHECK (status IN ('BERHASIL', 'SEBAGIAN', 'DILEWATI', 'GAGAL')),
    CONSTRAINT ck_ml_training_runs_pemicu CHECK (pemicu IN ('JADWAL', 'CRAWLER', 'MANUAL', 'TIDAK_TERCATAT')),
    CONSTRAINT ck_ml_training_runs_waktu CHECK (selesai >= mulai)
);

CREATE INDEX IF NOT EXISTS idx_ml_training_runs_selesai ON ml_training_runs (selesai DESC);

COMMENT ON TABLE ml_training_runs IS 'Satu baris per pelatihan ML yang dijalankan, termasuk yang gagal, dilewati, atau diulang.';
COMMENT ON COLUMN ml_training_runs.harga_sampai IS 'Tanggal harga terbaru yang dipakai melatih, bukan tanggal pelatihannya.';
COMMENT ON COLUMN ml_training_runs.sumber IS 'Sumber crawl yang memicu pelatihan (pemicu CRAWLER).';

-- Siklus sebelum tabel ini ada: pemicunya memang tidak pernah dicatat.
INSERT INTO ml_training_runs (cycle_id, mulai, selesai, status, pemicu, harga_sampai, jumlah_seri, pesan, ringkasan)
SELECT cycle_id, cycle_timestamp, cycle_timestamp + make_interval(secs => COALESCE(duration_ms, 0) / 1000.0),
       status, 'TIDAK_TERCATAT',
       (SELECT max(s.tanggal_terakhir) FROM ml_forecast_series s WHERE s.cycle_id = c.cycle_id), COALESCE((jumlah->>'forecasts')::int, 0), pesan,
       jsonb_strip_nulls(jsonb_build_object(
           'pemenang', model_metrics->'regresi'->'pemenang',
           'mape_median', model_metrics->'regresi'->'mape_median'))
  FROM ml_training_cycles c
 WHERE NOT is_synthetic AND run_origin = 'live' AND cycle_id NOT LIKE '%-SHADOW'
   AND status IN ('BERHASIL', 'SEBAGIAN', 'GAGAL')
   AND NOT EXISTS (SELECT 1 FROM ml_training_runs r WHERE r.cycle_id = c.cycle_id)
 ORDER BY cycle_timestamp;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT ON public.ml_training_runs TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP TABLE IF EXISTS ml_training_runs;
-- +goose StatementEnd
