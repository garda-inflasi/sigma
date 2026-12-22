-- +goose Up
-- +goose StatementBegin

-- Per-series output of a training cycle that the prediction page shows beside the forecast:
--
-- * model_terpilih : the champion picked by the walk-forward backtest and every challenger's out-of-sample scores,
--                    {nama, family, versi, mape_pct, mae_idr, rmse_idr, r2, horizon_hari, dilatih_pada, cutoff_data,
--                     jumlah_sampel_crawler, jumlah_sampel_lapangan, bobot_ensemble{family: bobot},
--                     proporsi_sumber{crawler, lapangan}, kandidat[{family, nama, mape_pct, mae_idr, rmse_idr, r2,
--                     n_fold, menang}], metode_seleksi}.
-- * seri_sumber    : the observed daily prices per origin for the last 90 days,
--                    {"crawler": [{tanggal, nilai, sumber}], "lapangan": [{tanggal, nilai, n}]}.
-- * kartu_kendala  : why the price is projected to move, one card per evidence group,
--                    [{kelompok CUACA|NERACA|LOGISTIK|TETANGGA|LAPANGAN|TREN|KALENDER|MAKRO, judul, arah NAIK|TURUN|NETRAL,
--                      kontribusi_pct, kontribusi_rp, skor, sumber_bukti[], ringkasan, bukti{}}].
-- * peringatan     : quality notes the reader must see, [{kode, pesan}].
-- * cutoff_data    : the last day with a real observation; horizon day 1 is cutoff_data + 1.
ALTER TABLE ml_forecast_series ADD COLUMN IF NOT EXISTS model_terpilih JSONB NOT NULL DEFAULT '{}'::jsonb;
ALTER TABLE ml_forecast_series ADD COLUMN IF NOT EXISTS seri_sumber JSONB NOT NULL DEFAULT '{}'::jsonb;
ALTER TABLE ml_forecast_series ADD COLUMN IF NOT EXISTS kartu_kendala JSONB NOT NULL DEFAULT '[]'::jsonb;
ALTER TABLE ml_forecast_series ADD COLUMN IF NOT EXISTS peringatan JSONB NOT NULL DEFAULT '[]'::jsonb;
ALTER TABLE ml_forecast_series ADD COLUMN IF NOT EXISTS cutoff_data DATE NULL;

COMMENT ON COLUMN ml_forecast_series.model_terpilih IS 'Champion and challengers of the walk-forward backtest, with out-of-sample scores.';
COMMENT ON COLUMN ml_forecast_series.seri_sumber IS 'Observed daily prices of the last 90 days split by origin: crawler and field team.';
COMMENT ON COLUMN ml_forecast_series.kartu_kendala IS 'Evidence cards explaining the projected price move.';
COMMENT ON COLUMN ml_forecast_series.peringatan IS 'Quality notes shown with the forecast.';
COMMENT ON COLUMN ml_forecast_series.cutoff_data IS 'Last day with a real observation; horizon day 1 is the next day.';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT ON public.ketetanggaan_wilayah, public.v_ketetanggaan_wilayah, public.penduduk_wilayah
            TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
ALTER TABLE ml_forecast_series DROP COLUMN IF EXISTS cutoff_data;
ALTER TABLE ml_forecast_series DROP COLUMN IF EXISTS peringatan;
ALTER TABLE ml_forecast_series DROP COLUMN IF EXISTS kartu_kendala;
ALTER TABLE ml_forecast_series DROP COLUMN IF EXISTS seri_sumber;
ALTER TABLE ml_forecast_series DROP COLUMN IF EXISTS model_terpilih;
-- +goose StatementEnd
