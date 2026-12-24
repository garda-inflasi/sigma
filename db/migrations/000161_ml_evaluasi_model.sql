-- Hasil evaluasi prediksi harga yang terbit (uji mundur), dipakai tab Evaluasi di halaman Prediksi harga.
--
-- Ditulis oleh `ml evaluasi --simpan` dalam satu transaksi dan tidak pernah diubah sesudahnya: halaman membaca baris
-- terbaru, evaluasi yang gagal tidak menyentuh hasil lama. Realisasi tidak disimpan di sini; ia dihitung dari
-- ml_predictions dan harga resmi.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE IF NOT EXISTS ml_evaluasi_model (
    id              BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    dibuat_pada     TIMESTAMPTZ NOT NULL DEFAULT now(),
    versi_kode      VARCHAR(64) NOT NULL,
    -- Opsi pelatihan yang dinilai, sama dengan yang dipakai siklus live.
    konfigurasi     JSONB       NOT NULL,
    data_mulai      DATE        NOT NULL,
    uji_mulai       DATE        NOT NULL,
    uji_selesai     DATE        NOT NULL,
    kalender_versi  BIGINT      NULL,
    kalender_hash   VARCHAR(64) NULL,
    jumlah_seri     INTEGER     NOT NULL CHECK (jumlah_seri > 0),
    jumlah_titik    INTEGER     NOT NULL CHECK (jumlah_titik > 0),
    -- Titik yang dikeluarkan, model yang terbit, metode bootstrap dan seed, hasil audit kebocoran.
    rincian         JSONB       NOT NULL DEFAULT '{}'::jsonb,
    durasi_ms       BIGINT      NOT NULL CHECK (durasi_ms >= 0),
    CHECK (data_mulai <= uji_mulai AND uji_mulai <= uji_selesai)
);

CREATE TABLE IF NOT EXISTS ml_evaluasi_model_ukuran (
    evaluasi_id     BIGINT      NOT NULL REFERENCES ml_evaluasi_model(id) ON DELETE CASCADE,
    -- Kode master komoditas; '' berarti semua komoditas.
    komoditas_kode  VARCHAR(32) NOT NULL DEFAULT '',
    lingkup_hari    VARCHAR(12) NOT NULL CHECK (lingkup_hari IN ('SEMUA', 'HARI_BESAR')),
    -- 0 berarti gabungan 7, 14, dan 30 hari dengan bobot sama.
    horizon_hari    INTEGER     NOT NULL CHECK (horizon_hari IN (0, 7, 14, 30)),
    n_titik         INTEGER     NOT NULL CHECK (n_titik > 0),
    n_minggu        INTEGER     NOT NULL CHECK (n_minggu > 0),
    ukuran          JSONB       NOT NULL,
    PRIMARY KEY (evaluasi_id, komoditas_kode, lingkup_hari, horizon_hari)
);

COMMENT ON TABLE ml_evaluasi_model IS 'Uji mundur prediksi harga yang terbit; satu baris per evaluasi yang selesai.';
COMMENT ON TABLE ml_evaluasi_model_ukuran IS 'Ukuran akurasi model terbit dan harga terakhir pada titik uji yang sama.';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT ON public.ml_evaluasi_model, public.ml_evaluasi_model_ukuran TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP TABLE IF EXISTS ml_evaluasi_model_ukuran;
DROP TABLE IF EXISTS ml_evaluasi_model;
-- +goose StatementEnd
