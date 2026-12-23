-- Perkiraan neraca pangan per kab/kota selama neraca resmi (neraca_wilayah) belum diimpor.
--
-- * produksi_pangan_wilayah : produksi tahunan BPS Provinsi Aceh (WebAPI domain 1100). Variabel 575 "Produksi Padi dan
--                             Beras menurut Kabupaten/Kota" (KSA, ton) dan 581 "Produksi Tanaman Sayuran menurut
--                             Kabupaten/Kota" (kuintal, di sini sudah ton). 2023 adalah tahun terbaru yang terbit. Sel
--                             kosong di tabel BPS diisi 0: jumlah sel yang terisi sama dengan total provinsinya.
-- * konsumsi_pangan_kunci   : seri Susenas di indikator_makro (kg per orang per minggu) untuk tiap komoditas.
-- * v_neraca_perkiraan      : produksi dikurangi konsumsi rumah tangga, rata-rata ton per bulan.
--
-- Cabai merah sengaja tidak ada: kolom "Cabai Besar" variabel 581 (303 ton se-Aceh pada 2023) tidak memuat cabai
-- keriting, jadi selisihnya akan menjadi defisit palsu di semua daerah.
--
-- Hasilnya tidak ditulis ke neraca_wilayah: tabel itu dibaca siklus ML sebagai data resmi.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE IF NOT EXISTS produksi_pangan_wilayah (
    komoditas_kode VARCHAR(255)  NOT NULL,
    wilayah_kode   VARCHAR(4)    NOT NULL,
    tahun          SMALLINT      NOT NULL,
    produksi_ton   NUMERIC(14,2) NOT NULL CHECK (produksi_ton >= 0),
    sumber         VARCHAR(40)   NOT NULL,
    PRIMARY KEY (komoditas_kode, wilayah_kode, tahun)
);
COMMENT ON TABLE produksi_pangan_wilayah IS 'Produksi pangan tahunan per kab/kota dari tabel BPS Provinsi Aceh (ton).';

CREATE TABLE IF NOT EXISTS konsumsi_pangan_kunci (
    komoditas_kode VARCHAR(255) NOT NULL,
    kunci          VARCHAR(160) NOT NULL,
    PRIMARY KEY (komoditas_kode, kunci)
);
COMMENT ON TABLE konsumsi_pangan_kunci IS 'Seri konsumsi Susenas (indikator_makro.kunci, kg/orang/minggu) yang dijumlahkan per komoditas.';

INSERT INTO konsumsi_pangan_kunci (komoditas_kode, kunci) VALUES
    ('BRS-MED', 'konsumsi_padi_padian:beras_beras_lokal_kualitas_unggul_impor_tahun'),
    ('BWM', 'konsumsi_sayur_komoditas_2025:bawang_merah_tahun'),
    ('CBR-RWT', 'konsumsi_sayur_komoditas_2025:cabe_rawit_tahun'),
    ('KTG', 'konsumsi_umbi_umbian:kentang_tahun'),
    ('TMT', 'konsumsi_sayur_komoditas_2025:tomat_sayur_tomat_ceri_tahun'),
    ('TMT', 'konsumsi_buah_komoditas_2025:tomat_buah_tahun')
ON CONFLICT DO NOTHING;

INSERT INTO produksi_pangan_wilayah (komoditas_kode, wilayah_kode, tahun, produksi_ton, sumber) VALUES
    ('BRS-MED', '1101', 2023, 14866.13, 'BPS 1100:575'),
    ('BRS-MED', '1102', 2023, 1598.69, 'BPS 1100:575'),
    ('BRS-MED', '1103', 2023, 28518.53, 'BPS 1100:575'),
    ('BRS-MED', '1104', 2023, 39036.32, 'BPS 1100:575'),
    ('BRS-MED', '1105', 2023, 61799.35, 'BPS 1100:575'),
    ('BRS-MED', '1106', 2023, 8522.01, 'BPS 1100:575'),
    ('BRS-MED', '1107', 2023, 30167.51, 'BPS 1100:575'),
    ('BRS-MED', '1108', 2023, 89567.85, 'BPS 1100:575'),
    ('BRS-MED', '1109', 2023, 127073.71, 'BPS 1100:575'),
    ('BRS-MED', '1110', 2023, 75718.19, 'BPS 1100:575'),
    ('BRS-MED', '1111', 2023, 137158.16, 'BPS 1100:575'),
    ('BRS-MED', '1112', 2023, 31536.66, 'BPS 1100:575'),
    ('BRS-MED', '1113', 2023, 14295.9, 'BPS 1100:575'),
    ('BRS-MED', '1114', 2023, 35964.11, 'BPS 1100:575'),
    ('BRS-MED', '1115', 2023, 24348.78, 'BPS 1100:575'),
    ('BRS-MED', '1116', 2023, 26535.33, 'BPS 1100:575'),
    ('BRS-MED', '1117', 2023, 994.55, 'BPS 1100:575'),
    ('BRS-MED', '1118', 2023, 45787.1, 'BPS 1100:575'),
    ('BRS-MED', '1171', 2023, 28.88, 'BPS 1100:575'),
    ('BRS-MED', '1172', 2023, 0.0, 'BPS 1100:575'),
    ('BRS-MED', '1173', 2023, 4111.68, 'BPS 1100:575'),
    ('BRS-MED', '1174', 2023, 5067.65, 'BPS 1100:575'),
    ('BRS-MED', '1175', 2023, 59.33, 'BPS 1100:575'),
    ('BWM', '1101', 2023, 0.5, 'BPS 1100:581'),
    ('BWM', '1102', 2023, 0.0, 'BPS 1100:581'),
    ('BWM', '1103', 2023, 10.0, 'BPS 1100:581'),
    ('BWM', '1104', 2023, 1106.7, 'BPS 1100:581'),
    ('BWM', '1105', 2023, 0.0, 'BPS 1100:581'),
    ('BWM', '1106', 2023, 2379.7, 'BPS 1100:581'),
    ('BWM', '1107', 2023, 2.1, 'BPS 1100:581'),
    ('BWM', '1108', 2023, 179.4, 'BPS 1100:581'),
    ('BWM', '1109', 2023, 5936.1, 'BPS 1100:581'),
    ('BWM', '1110', 2023, 45.0, 'BPS 1100:581'),
    ('BWM', '1111', 2023, 25.0, 'BPS 1100:581'),
    ('BWM', '1112', 2023, 0.0, 'BPS 1100:581'),
    ('BWM', '1113', 2023, 1728.2, 'BPS 1100:581'),
    ('BWM', '1114', 2023, 1.8, 'BPS 1100:581'),
    ('BWM', '1115', 2023, 58.4, 'BPS 1100:581'),
    ('BWM', '1116', 2023, 5.0, 'BPS 1100:581'),
    ('BWM', '1117', 2023, 1070.6, 'BPS 1100:581'),
    ('BWM', '1118', 2023, 469.4, 'BPS 1100:581'),
    ('BWM', '1171', 2023, 0.0, 'BPS 1100:581'),
    ('BWM', '1172', 2023, 0.0, 'BPS 1100:581'),
    ('BWM', '1173', 2023, 0.0, 'BPS 1100:581'),
    ('BWM', '1174', 2023, 11.9, 'BPS 1100:581'),
    ('BWM', '1175', 2023, 0.0, 'BPS 1100:581'),
    ('CBR-RWT', '1101', 2023, 58.7, 'BPS 1100:581'),
    ('CBR-RWT', '1102', 2023, 251.2, 'BPS 1100:581'),
    ('CBR-RWT', '1103', 2023, 223.0, 'BPS 1100:581'),
    ('CBR-RWT', '1104', 2023, 896.1, 'BPS 1100:581'),
    ('CBR-RWT', '1105', 2023, 22.6, 'BPS 1100:581'),
    ('CBR-RWT', '1106', 2023, 54046.1, 'BPS 1100:581'),
    ('CBR-RWT', '1107', 2023, 43.5, 'BPS 1100:581'),
    ('CBR-RWT', '1108', 2023, 4588.7, 'BPS 1100:581'),
    ('CBR-RWT', '1109', 2023, 4319.6, 'BPS 1100:581'),
    ('CBR-RWT', '1110', 2023, 336.1, 'BPS 1100:581'),
    ('CBR-RWT', '1111', 2023, 640.7, 'BPS 1100:581'),
    ('CBR-RWT', '1112', 2023, 64.0, 'BPS 1100:581'),
    ('CBR-RWT', '1113', 2023, 1434.3, 'BPS 1100:581'),
    ('CBR-RWT', '1114', 2023, 34.3, 'BPS 1100:581'),
    ('CBR-RWT', '1115', 2023, 800.1, 'BPS 1100:581'),
    ('CBR-RWT', '1116', 2023, 207.9, 'BPS 1100:581'),
    ('CBR-RWT', '1117', 2023, 5986.1, 'BPS 1100:581'),
    ('CBR-RWT', '1118', 2023, 924.9, 'BPS 1100:581'),
    ('CBR-RWT', '1171', 2023, 0.0, 'BPS 1100:581'),
    ('CBR-RWT', '1172', 2023, 21.4, 'BPS 1100:581'),
    ('CBR-RWT', '1173', 2023, 0.4, 'BPS 1100:581'),
    ('CBR-RWT', '1174', 2023, 40.4, 'BPS 1100:581'),
    ('CBR-RWT', '1175', 2023, 29.6, 'BPS 1100:581'),
    ('KTG', '1101', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1102', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1103', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1104', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1105', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1106', 2023, 4700.0, 'BPS 1100:581'),
    ('KTG', '1107', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1108', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1109', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1110', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1111', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1112', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1113', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1114', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1115', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1116', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1117', 2023, 4409.2, 'BPS 1100:581'),
    ('KTG', '1118', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1171', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1172', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1173', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1174', 2023, 0.0, 'BPS 1100:581'),
    ('KTG', '1175', 2023, 0.0, 'BPS 1100:581'),
    ('TMT', '1101', 2023, 1.0, 'BPS 1100:581'),
    ('TMT', '1102', 2023, 10.2, 'BPS 1100:581'),
    ('TMT', '1103', 2023, 1.9, 'BPS 1100:581'),
    ('TMT', '1104', 2023, 492.0, 'BPS 1100:581'),
    ('TMT', '1105', 2023, 0.0, 'BPS 1100:581'),
    ('TMT', '1106', 2023, 8156.5, 'BPS 1100:581'),
    ('TMT', '1107', 2023, 1.0, 'BPS 1100:581'),
    ('TMT', '1108', 2023, 551.1, 'BPS 1100:581'),
    ('TMT', '1109', 2023, 511.6, 'BPS 1100:581'),
    ('TMT', '1110', 2023, 341.8, 'BPS 1100:581'),
    ('TMT', '1111', 2023, 204.2, 'BPS 1100:581'),
    ('TMT', '1112', 2023, 1.4, 'BPS 1100:581'),
    ('TMT', '1113', 2023, 215.4, 'BPS 1100:581'),
    ('TMT', '1114', 2023, 18.0, 'BPS 1100:581'),
    ('TMT', '1115', 2023, 892.3, 'BPS 1100:581'),
    ('TMT', '1116', 2023, 0.0, 'BPS 1100:581'),
    ('TMT', '1117', 2023, 2554.6, 'BPS 1100:581'),
    ('TMT', '1118', 2023, 629.7, 'BPS 1100:581'),
    ('TMT', '1171', 2023, 0.0, 'BPS 1100:581'),
    ('TMT', '1172', 2023, 0.0, 'BPS 1100:581'),
    ('TMT', '1173', 2023, 0.0, 'BPS 1100:581'),
    ('TMT', '1174', 2023, 10.6, 'BPS 1100:581'),
    ('TMT', '1175', 2023, 0.0, 'BPS 1100:581')
ON CONFLICT DO NOTHING;

CREATE OR REPLACE VIEW v_neraca_perkiraan AS
WITH produksi AS (
    SELECT DISTINCT ON (komoditas_kode, wilayah_kode) komoditas_kode, wilayah_kode, tahun, produksi_ton
      FROM produksi_pangan_wilayah
     ORDER BY komoditas_kode, wilayah_kode, tahun DESC
), seri AS (
    SELECT DISTINCT ON (k.komoditas_kode, k.kunci, i.wilayah_kode)
           k.komoditas_kode, i.wilayah_kode, i.periode, i.nilai
      FROM konsumsi_pangan_kunci k
      JOIN indikator_makro i ON i.kunci = k.kunci AND i.sumber = 'BPS_TABLES'
     ORDER BY k.komoditas_kode, k.kunci, i.wilayah_kode, i.periode DESC
), konsumsi AS (
    -- Satu seri yang hilang membuat konsumsi terlalu kecil, jadi semua seri komoditas itu harus ada.
    SELECT s.komoditas_kode, s.wilayah_kode, sum(s.nilai) AS kg_minggu, max(extract(year FROM s.periode))::int AS tahun
      FROM seri s
     GROUP BY s.komoditas_kode, s.wilayah_kode
    HAVING count(*) = (SELECT count(*) FROM konsumsi_pangan_kunci k WHERE k.komoditas_kode = s.komoditas_kode)
), penduduk AS (
    SELECT DISTINCT ON (wilayah_kode) wilayah_kode, jumlah FROM penduduk_wilayah ORDER BY wilayah_kode, tahun DESC
)
SELECT p.komoditas_kode, p.wilayah_kode AS kabupaten_kode,
       p.tahun::int AS tahun_produksi, c.tahun AS tahun_konsumsi,
       round((p.produksi_ton / 12)::numeric, 1)::float8 AS produksi_ton,
       round((c.kg_minggu * d.jumlah * 365 / 7 / 12 / 1000)::numeric, 1)::float8 AS konsumsi_ton,
       round((p.produksi_ton / 12 - (c.kg_minggu * d.jumlah * 365 / 7 / 12 / 1000)::numeric)::numeric, 1)::float8
           AS surplus_defisit_ton
  FROM produksi p
  JOIN konsumsi c USING (komoditas_kode, wilayah_kode)
  JOIN penduduk d USING (wilayah_kode);
COMMENT ON VIEW v_neraca_perkiraan IS 'Perkiraan neraca per kab/kota: produksi BPS dikurangi konsumsi rumah tangga Susenas, rata-rata ton per bulan. Bukan neraca resmi.';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT ON public.produksi_pangan_wilayah, public.konsumsi_pangan_kunci, public.v_neraca_perkiraan
            TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP VIEW IF EXISTS v_neraca_perkiraan;
DROP TABLE IF EXISTS konsumsi_pangan_kunci;
DROP TABLE IF EXISTS produksi_pangan_wilayah;
-- +goose StatementEnd
