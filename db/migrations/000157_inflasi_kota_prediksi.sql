-- Inflasi kota inflasi Aceh: prediksi bulan yang belum dirilis BPS, dan penanda angka turunan IHK.
--
-- Data resminya (sejak 2019) masuk ke indikator_makro lewat dataset crawler bps_inflasi_kota, tanpa tabel baru.

-- +goose Up
-- +goose StatementBegin
ALTER TABLE inflasi_bulanan ADD COLUMN IF NOT EXISTS turunan BOOLEAN NOT NULL DEFAULT FALSE;
COMMENT ON COLUMN inflasi_bulanan.turunan IS 'TRUE bila y-on-y atau y-to-d dihitung dari IHK BPS karena BPS belum mengisi tabelnya; diganti angka resmi begitu terbit.';

CREATE TABLE IF NOT EXISTS prediksi_inflasi (
    id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    wilayah_kode  VARCHAR(4)   NOT NULL,
    periode       DATE         NOT NULL,
    dibuat_tanggal DATE        NOT NULL,
    mtm           NUMERIC(6,2) NOT NULL,
    mtm_bawah     NUMERIC(6,2) NOT NULL,
    mtm_atas      NUMERIC(6,2) NOT NULL,
    yoy           NUMERIC(6,2),
    ytd           NUMERIC(6,2),
    harga_sampai  DATE         NOT NULL,
    siklus_ml     VARCHAR(40),
    model         VARCHAR(80)  NOT NULL,
    faktor        JSONB        NOT NULL DEFAULT '[]'::jsonb,
    akurasi       JSONB        NOT NULL DEFAULT '{}'::jsonb,
    diperbarui_pada TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT uq_prediksi_inflasi UNIQUE (wilayah_kode, periode, dibuat_tanggal),
    CONSTRAINT ck_prediksi_inflasi_wilayah CHECK (length(wilayah_kode) IN (2, 4)),
    CONSTRAINT ck_prediksi_inflasi_periode CHECK (EXTRACT(DAY FROM periode) = 1),
    CONSTRAINT ck_prediksi_inflasi_rentang CHECK (mtm_bawah <= mtm AND mtm <= mtm_atas)
);
COMMENT ON TABLE prediksi_inflasi IS 'Prediksi inflasi bulanan per hari pembuatan; berhenti bertambah untuk satu bulan setelah BPS merilis angkanya.';
COMMENT ON COLUMN prediksi_inflasi.akurasi IS 'Galat uji mundur model pada hari yang sama dalam bulan, dibanding tebakan rata-rata historis.';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE ON public.prediksi_inflasi TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP TABLE IF EXISTS prediksi_inflasi;
ALTER TABLE inflasi_bulanan DROP COLUMN IF EXISTS turunan;
-- +goose StatementEnd
