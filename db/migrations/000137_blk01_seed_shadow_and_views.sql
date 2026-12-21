-- BLK-01 & FND-02: Isolasi data sintetis (`--mode=live|shadow`) pada tabel serving ML
-- dan kontrak PostgreSQL View lintas skema (`app.v_prediksi_live`, `ml.v_raw_harga`).

-- +goose Up
-- +goose StatementBegin
ALTER TABLE public.ml_training_cycles
    ADD COLUMN IF NOT EXISTS is_synthetic BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS run_origin TEXT NOT NULL DEFAULT 'live';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'chk_ml_training_cycles_run_origin'
    ) THEN
        ALTER TABLE public.ml_training_cycles
            ADD CONSTRAINT chk_ml_training_cycles_run_origin
            CHECK (run_origin IN ('live', 'shadow'));
    END IF;
END $$;

ALTER TABLE public.ml_predictions
    ADD COLUMN IF NOT EXISTS is_synthetic BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS run_origin TEXT NOT NULL DEFAULT 'live';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'chk_ml_predictions_run_origin'
    ) THEN
        ALTER TABLE public.ml_predictions
            ADD CONSTRAINT chk_ml_predictions_run_origin
            CHECK (run_origin IN ('live', 'shadow'));
    END IF;
END $$;

-- Backfill penanda baris shadow yang sudah ada sebelum migrasi ini.
UPDATE public.ml_training_cycles
   SET is_synthetic = true, run_origin = 'shadow'
 WHERE (cycle_id LIKE '%-SHADOW%' OR manifest_uri LIKE '_shadow/%' OR s3_serving_prefix LIKE '_shadow/%')
   AND NOT is_synthetic;

UPDATE public.ml_predictions
   SET is_synthetic = true, run_origin = 'shadow'
 WHERE (cycle_id LIKE '%-SHADOW%' OR parquet_version LIKE '_shadow/%')
   AND NOT is_synthetic;

CREATE INDEX IF NOT EXISTS idx_ml_training_cycles_live
    ON public.ml_training_cycles (status, cycle_timestamp DESC)
    WHERE NOT is_synthetic;

CREATE INDEX IF NOT EXISTS idx_ml_predictions_live
    ON public.ml_predictions (kode_bps, komoditas_kode, periode DESC)
    WHERE NOT is_synthetic;

-- Kontrak View lintas skema untuk isolasi pg-app vs pg-ml (ADR-02).
CREATE SCHEMA IF NOT EXISTS app;
CREATE SCHEMA IF NOT EXISTS ml;

CREATE OR REPLACE VIEW app.v_prediksi_live AS
SELECT *
  FROM public.ml_predictions
 WHERE NOT is_synthetic;

CREATE OR REPLACE VIEW ml.v_raw_harga AS
SELECT e.id,
       e.komoditas_kode,
       p.kabupaten_kode,
       e.pasar_id,
       e.tipe::text AS tipe,
       e.harga,
       e.status::text AS status,
       e.dicatat_pada,
       e.dicatat_pada::date AS tanggal
  FROM public.entri_harga e
  JOIN public.pasar p ON p.kode = e.pasar_id
 WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI');

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT USAGE ON SCHEMA app, ml TO garda_aplikasi;
        GRANT SELECT ON app.v_prediksi_live, ml.v_raw_harga TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP VIEW IF EXISTS ml.v_raw_harga;
DROP VIEW IF EXISTS app.v_prediksi_live;
DROP INDEX IF EXISTS idx_ml_predictions_live;
DROP INDEX IF EXISTS idx_ml_training_cycles_live;
ALTER TABLE public.ml_predictions
    DROP CONSTRAINT IF EXISTS chk_ml_predictions_run_origin,
    DROP COLUMN IF EXISTS run_origin,
    DROP COLUMN IF EXISTS is_synthetic;
ALTER TABLE public.ml_training_cycles
    DROP CONSTRAINT IF EXISTS chk_ml_training_cycles_run_origin,
    DROP COLUMN IF EXISTS run_origin,
    DROP COLUMN IF EXISTS is_synthetic;
-- +goose StatementEnd
