-- Sinkronisasi inkremental crawler: kunci baris yang sudah tersimpan (anti-duplikat), titik lanjut backfill, dan harga
-- rata-rata provinsi/nasional SP2KP untuk seri Harga Nasional Tertimbang (HNT).
--
-- * crawl_data_keys           : satu baris per (sumber, dataset, kunci_seri, periode) yang sudah ada di Parquet zone 1.
--                               Hash sama = dilewati; baru atau direvisi = ditulis. Ditulis dalam transaksi yang sama
--                               dengan crawl_runs, sesudah berkasnya tersimpan.
-- * crawl_backfill_checkpoint : potongan backfill (bulan/tahun) yang sudah lengkap; backfill yang putus melanjutkan
--                               dari potongan yang belum ada di sini.
-- * harga_rata_wilayah        : harga harian tingkat provinsi dan nasional (HNT) yang diterbitkan sumbernya. Harga
--                               kab/kota tetap di harga_eksternal.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE IF NOT EXISTS crawl_data_keys (
    sumber       VARCHAR(32)  NOT NULL,
    dataset      VARCHAR(80)  NOT NULL,
    kunci_seri   TEXT         NOT NULL,
    periode      DATE         NOT NULL,
    record_hash  TEXT         NOT NULL,
    penyimpanan  TEXT         NOT NULL DEFAULT '',
    first_run_id VARCHAR(160) NOT NULL,
    last_seen_at TIMESTAMPTZ  NOT NULL DEFAULT now(),
    CONSTRAINT pk_crawl_data_keys PRIMARY KEY (sumber, dataset, kunci_seri, periode)
);

-- Jendela harian (±7 hari) hanya menyentuh tanggal baru; riwayat backfill tidak ikut membesarkan indeks ini.
CREATE INDEX IF NOT EXISTS idx_crawl_data_keys_jendela
    ON crawl_data_keys (sumber, dataset, periode) WHERE periode >= DATE '2026-12-01';

COMMENT ON TABLE crawl_data_keys IS 'Kunci baris yang sudah tersimpan di Parquet zone 1; dipakai crawler untuk melewati duplikat.';
COMMENT ON COLUMN crawl_data_keys.record_hash IS 'Sidik nilai, satuan, indikator, komoditas, dan wilayah (URL dan atribut tidak ikut).';
COMMENT ON COLUMN crawl_data_keys.penyimpanan IS 'Bucket/folder tempat baris ditulis; sesudah pindah bucket baris ditulis ulang.';
COMMENT ON COLUMN crawl_data_keys.first_run_id IS 'crawl_runs.run_id yang pertama menulis kunci ini.';

CREATE TABLE IF NOT EXISTS crawl_backfill_checkpoint (
    sumber       VARCHAR(32)  NOT NULL,
    dataset      VARCHAR(80)  NOT NULL,
    potongan     VARCHAR(64)  NOT NULL,
    penyimpanan  TEXT         NOT NULL,
    run_id       VARCHAR(160) NOT NULL,
    selesai_pada TIMESTAMPTZ  NOT NULL DEFAULT now(),
    CONSTRAINT pk_crawl_backfill_checkpoint PRIMARY KEY (sumber, dataset, potongan, penyimpanan)
);

COMMENT ON TABLE crawl_backfill_checkpoint IS 'Potongan backfill yang sudah lengkap diambil; hapus barisnya untuk mengambil ulang.';

ALTER TABLE crawl_runs ADD COLUMN IF NOT EXISTS jumlah_dilewati_duplikat INTEGER NOT NULL DEFAULT 0;
COMMENT ON COLUMN crawl_runs.jumlah_dilewati_duplikat IS 'Baris yang tidak ditulis karena sudah tersimpan tanpa perubahan.';

CREATE TABLE IF NOT EXISTS harga_rata_wilayah (
    sumber          VARCHAR(32)   NOT NULL,
    kode_produk     VARCHAR(32)   NOT NULL,
    nama_produk     TEXT          NOT NULL,
    komoditas_kode  VARCHAR(255)  NULL REFERENCES komoditas (kode) ON DELETE SET NULL,
    wilayah_kode    VARCHAR(4)    NOT NULL,
    tanggal         DATE          NOT NULL,
    harga           NUMERIC(14,2) NOT NULL,
    satuan          VARCHAR(50)   NOT NULL,
    diperbarui_pada TIMESTAMPTZ   NOT NULL DEFAULT now(),
    CONSTRAINT pk_harga_rata_wilayah PRIMARY KEY (sumber, kode_produk, wilayah_kode, tanggal),
    CONSTRAINT chk_harga_rata_wilayah_harga CHECK (harga > 0),
    CONSTRAINT chk_harga_rata_wilayah_kode CHECK (wilayah_kode ~ '^([0-9]{2}|0000)$')
);

CREATE INDEX IF NOT EXISTS idx_harga_rata_wilayah_tanggal ON harga_rata_wilayah (tanggal, wilayah_kode);
CREATE INDEX IF NOT EXISTS idx_harga_rata_wilayah_komoditas ON harga_rata_wilayah (komoditas_kode);

COMMENT ON TABLE harga_rata_wilayah IS 'Harga harian provinsi (2 digit) dan nasional tertimbang/HNT (0000) dari SP2KP.';

-- DJPK dan SP2KP ditarik pada slot sendiri: 08:00 WIB, Senin-Sabtu.
UPDATE sumber_data SET jadwal_cron = '0 8 * * 1-6'
 WHERE kode IN ('SRC-SP2KP', 'SRC-DJPK') AND jadwal_cron = '0 6 * * *';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE
           ON public.crawl_data_keys, public.crawl_backfill_checkpoint, public.harga_rata_wilayah TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
-- Isi ketiga tabel dapat dibangun ulang dengan crawl/backfill; Parquet zone 1 tidak tersentuh.
UPDATE sumber_data SET jadwal_cron = '0 6 * * *'
 WHERE kode IN ('SRC-SP2KP', 'SRC-DJPK') AND jadwal_cron = '0 8 * * 1-6';
DROP TABLE IF EXISTS harga_rata_wilayah;
ALTER TABLE crawl_runs DROP COLUMN IF EXISTS jumlah_dilewati_duplikat;
DROP TABLE IF EXISTS crawl_backfill_checkpoint;
DROP TABLE IF EXISTS crawl_data_keys;
-- +goose StatementEnd
