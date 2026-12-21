-- +goose Up
-- +goose StatementBegin

-- Per-series facts of one training cycle: the last real price each forecast starts from, and how the chosen model
-- scored. `ml_predictions` holds only the horizon points, so without this table a reader cannot tell what the price
-- is now, how accurate the model is, or that a series was carried by the baseline.
CREATE TABLE IF NOT EXISTS ml_forecast_series (
    cycle_id          VARCHAR(40) NOT NULL REFERENCES ml_training_cycles(cycle_id) ON DELETE CASCADE,
    kode_bps          VARCHAR(10) NOT NULL,
    komoditas_kode    VARCHAR(32) NOT NULL,
    harga_terakhir    DOUBLE PRECISION NOT NULL CHECK (harga_terakhir > 0),
    tanggal_terakhir  DATE NOT NULL,
    satuan            VARCHAR(32) NOT NULL DEFAULT '',
    model_nama        VARCHAR(48) NOT NULL,
    is_fallback       BOOLEAN NOT NULL DEFAULT false,
    alasan            TEXT NOT NULL DEFAULT '',
    n_kandidat        INTEGER NULL,
    -- NULL when the history was too short for a walk-forward test: there is no error to report.
    mape              DOUBLE PRECISION NULL CHECK (mape >= 0),
    rmse              DOUBLE PRECISION NULL CHECK (rmse >= 0),
    mape_baseline     DOUBLE PRECISION NULL CHECK (mape_baseline >= 0),
    psi               DOUBLE PRECISION NULL,
    -- Last observed prices ([{"tanggal","harga"}]); kept for the newest cycle only.
    riwayat           JSONB NOT NULL DEFAULT '[]'::jsonb,
    PRIMARY KEY (cycle_id, kode_bps, komoditas_kode)
);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON public.ml_forecast_series TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP TABLE IF EXISTS ml_forecast_series;
-- +goose StatementEnd
