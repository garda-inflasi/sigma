-- Indikator yang diterbitkan crawler ke tabel aplikasi, dibaca API (katalog indikator `/v1/indikator`, jadwal data
-- `/v1/jadwal-data`, Ringkasan Dewan tab Makro) dan layanan ML.
--
-- * indikator_makro   : satu observasi per (sumber, kunci, wilayah, periode) dari run crawler BPS (WebAPI) dan
--                       BPS_TABLES (tabel web BPS). Parquet zone 1 tetap arsip mentahnya; tabel ini hanya nilai
--                       numerik yang terbaca (bukan carry-forward, bukan NaN/tak hingga).
-- * katalog_indikator : metadata per kunci (nama tampilan, kategori, satuan, frekuensi, tabel/variabel BPS asal).
--
-- Kunci: BPS = kunci indikator `source_specs.rs` (`ntp`, `inflasi_mtm`, …); BPS_TABLES = `<slug tabel>:<seri>`.
-- Kunci API BPS tidak pernah tersimpan: URL dicek tidak memuat segmen `/key/`.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE IF NOT EXISTS indikator_makro (
    sumber          VARCHAR(32)      NOT NULL,
    dataset         VARCHAR(80)      NOT NULL,
    kunci           VARCHAR(160)     NOT NULL,
    indikator       VARCHAR(160)     NOT NULL,
    wilayah_kode    VARCHAR(16)      NOT NULL,
    periode         DATE             NOT NULL,
    frekuensi       VARCHAR(16)      NOT NULL,
    nilai           DOUBLE PRECISION NOT NULL,
    satuan          TEXT             NOT NULL DEFAULT '',
    run_id          VARCHAR(160)     NOT NULL,
    url_sumber      TEXT             NOT NULL DEFAULT '',
    diambil_pada    TIMESTAMPTZ      NOT NULL DEFAULT now(),
    diperbarui_pada TIMESTAMPTZ      NOT NULL DEFAULT now(),
    -- Juga indeks untuk daftar per (sumber, kunci) dan periode terakhir per (sumber, kunci, wilayah_kode).
    CONSTRAINT pk_indikator_makro PRIMARY KEY (sumber, kunci, wilayah_kode, periode),
    CONSTRAINT chk_indikator_makro_frekuensi CHECK (frekuensi IN ('HARIAN', 'BULANAN', 'TRIWULANAN', 'TAHUNAN')),
    CONSTRAINT chk_indikator_makro_nilai
        CHECK (nilai <> 'NaN'::float8 AND nilai <> 'Infinity'::float8 AND nilai <> '-Infinity'::float8),
    CONSTRAINT chk_indikator_makro_url_tanpa_kunci CHECK (url_sumber !~* '/key/')
);

COMMENT ON TABLE indikator_makro IS 'Observasi indikator dari crawler BPS & BPS_TABLES; diisi setiap run, upsert per kunci alami.';
COMMENT ON COLUMN indikator_makro.kunci IS 'BPS: kunci source_specs (ntp, inflasi_mtm, …); BPS_TABLES: <slug tabel>:<seri>.';
COMMENT ON COLUMN indikator_makro.periode IS 'Awal periode: tanggal (HARIAN), tgl 1 bulan (BULANAN), 1 Jan (TAHUNAN).';
COMMENT ON COLUMN indikator_makro.run_id IS 'crawl_runs.run_id yang terakhir menulis nilai ini.';
COMMENT ON COLUMN indikator_makro.diambil_pada IS 'Pertama kali nilai ini diambil dari sumber.';
COMMENT ON COLUMN indikator_makro.diperbarui_pada IS 'Terakhir nilai, satuan, atau URL berubah (revisi sumber).';

CREATE TABLE IF NOT EXISTS katalog_indikator (
    sumber          VARCHAR(32)  NOT NULL,
    kunci           VARCHAR(160) NOT NULL,
    dataset         VARCHAR(80)  NOT NULL,
    indikator       VARCHAR(160) NOT NULL,
    nama            TEXT         NOT NULL,
    kategori        VARCHAR(32)  NOT NULL DEFAULT 'LAINNYA',
    satuan          TEXT         NOT NULL DEFAULT '',
    frekuensi       VARCHAR(16)  NOT NULL,
    domain_bps      VARCHAR(8)   NULL,
    var_id          VARCHAR(16)  NULL,
    turvar          VARCHAR(16)  NULL,
    judul_tabel     TEXT         NULL,
    url_tabel       TEXT         NULL,
    diperbarui_pada TIMESTAMPTZ  NOT NULL DEFAULT now(),
    CONSTRAINT pk_katalog_indikator PRIMARY KEY (sumber, kunci),
    CONSTRAINT chk_katalog_indikator_kategori CHECK (kategori IN (
        'INFLASI_HARGA', 'PERTANIAN', 'KETENAGAKERJAAN', 'EKONOMI_REGIONAL', 'KONSUMSI', 'SEKTOR_PRIMER', 'LAINNYA')),
    CONSTRAINT chk_katalog_indikator_frekuensi CHECK (frekuensi IN ('HARIAN', 'BULANAN', 'TRIWULANAN', 'TAHUNAN')),
    CONSTRAINT chk_katalog_indikator_url_tanpa_kunci CHECK (url_tabel IS NULL OR url_tabel !~* '/key/')
);

CREATE INDEX IF NOT EXISTS idx_katalog_indikator_dataset ON katalog_indikator (sumber, dataset);

COMMENT ON TABLE katalog_indikator IS 'Metadata indikator per (sumber, kunci); diperbarui crawler setiap run BPS/BPS_TABLES.';

-- Semua indikator BPS WebAPI sudah tampil di katalog sebelum run pertama; crawler menimpa barisnya (nama, satuan,
-- variabel BPS) setiap kali menerbitkan data.
INSERT INTO katalog_indikator (sumber, kunci, dataset, indikator, nama, kategori, satuan, frekuensi)
VALUES
    ('BPS', 'inflasi_mtm', 'bps_inflasi', 'inflasi_month_to_month', 'Inflasi bulanan (m-to-m)', 'INFLASI_HARGA', 'persen', 'BULANAN'),
    ('BPS', 'inflasi_yoy', 'bps_inflasi', 'inflasi_year_on_year', 'Inflasi tahunan (y-on-y)', 'INFLASI_HARGA', 'persen', 'BULANAN'),
    ('BPS', 'inflasi_ytd', 'bps_inflasi', 'inflasi_year_to_date', 'Inflasi tahun kalender (y-to-d)', 'INFLASI_HARGA', 'persen', 'BULANAN'),
    ('BPS', 'ihk', 'bps_inflasi', 'indeks_harga_konsumen', 'Indeks Harga Konsumen (2022=100)', 'INFLASI_HARGA', 'indeks', 'BULANAN'),
    ('BPS', 'ihk_150', 'ihk_150_kabkota', 'indeks_harga_konsumen_150_kabkota', 'IHK 150 kab/kota (nasional)', 'INFLASI_HARGA', 'indeks', 'BULANAN'),
    ('BPS', 'ntp', 'bps_pertanian', 'nilai_tukar_petani', 'Nilai Tukar Petani (NTP, 2018=100)', 'PERTANIAN', 'indeks', 'BULANAN'),
    ('BPS', 'produksi_padi', 'bps_pertanian', 'produksi_padi', 'Produksi padi (ton)', 'PERTANIAN', 'ton', 'TAHUNAN'),
    ('BPS', 'upah_buruh', 'bps_tenaga_kerja', 'rata_rata_upah_buruh', 'Rata-rata upah/gaji bersih buruh', 'KETENAGAKERJAAN', 'Rp/bulan', 'BULANAN'),
    ('BPS', 'tpt', 'bps_tenaga_kerja', 'tingkat_pengangguran_terbuka', 'Tingkat pengangguran terbuka (TPT)', 'KETENAGAKERJAAN', 'persen', 'TAHUNAN'),
    ('BPS', 'tpak', 'bps_tenaga_kerja', 'tingkat_partisipasi_angkatan_kerja', 'Tingkat partisipasi angkatan kerja (TPAK)', 'KETENAGAKERJAAN', 'persen', 'TAHUNAN'),
    ('BPS', 'pdrb_adhb', 'bps_neraca', 'pdrb_atas_dasar_harga_berlaku', 'PDRB atas dasar harga berlaku', 'EKONOMI_REGIONAL', 'miliar Rp', 'TAHUNAN'),
    ('BPS', 'pdrb_adhk', 'bps_neraca', 'pdrb_atas_dasar_harga_konstan', 'PDRB atas dasar harga konstan', 'EKONOMI_REGIONAL', 'miliar Rp', 'TAHUNAN'),
    ('BPS', 'pertumbuhan_ekonomi', 'bps_neraca', 'laju_pertumbuhan_pdrb', 'Laju pertumbuhan ekonomi (PDRB ADHK)', 'EKONOMI_REGIONAL', 'persen', 'TAHUNAN'),
    ('BPS', 'pengeluaran_per_kapita', 'bps_konsumsi_pendapatan', 'pengeluaran_per_kapita_disesuaikan', 'Pengeluaran per kapita disesuaikan', 'KONSUMSI', 'ribu Rp/kapita/tahun', 'TAHUNAN'),
    ('BPS', 'pengeluaran_makanan', 'bps_konsumsi_pendapatan', 'persentase_pengeluaran_makanan', 'Persentase pengeluaran makanan', 'KONSUMSI', 'persen', 'TAHUNAN'),
    ('BPS', 'produksi_kayu', 'bps_kehutanan', 'produksi_kayu_bulat', 'Produksi kayu bulat', 'SEKTOR_PRIMER', 'm3', 'TAHUNAN'),
    ('BPS', 'produksi_perikanan', 'bps_perikanan', 'produksi_perikanan_tangkap_laut', 'Produksi perikanan tangkap laut', 'SEKTOR_PRIMER', 'ton', 'TAHUNAN')
ON CONFLICT (sumber, kunci) DO NOTHING;

-- API dan crawler (login anggota garda_aplikasi) membaca & menulis; layanan ML membaca dengan login pemilik skema.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON public.indikator_makro, public.katalog_indikator TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
-- Isi kedua tabel diterbitkan ulang oleh run crawler BPS/BPS_TABLES berikutnya (sumber aslinya Parquet zone 1),
-- jadi menghapusnya tidak menghilangkan data yang tidak bisa dipulihkan.
DROP TABLE IF EXISTS katalog_indikator;
DROP TABLE IF EXISTS indikator_makro;
-- +goose StatementEnd
