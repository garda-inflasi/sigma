-- +goose Up
-- Graf ketetanggaan 23 kab/kota Aceh dan jumlah penduduk sebagai bobot konsumsi.
--
-- * ketetanggaan_wilayah: pasangan kab/kota yang berbatasan darat, dihitung dari poligon BPS/geoBoundaries 2020
--   (apps/web/public/geojson/aceh-kabupaten.geojson): dua wilayah bertetangga bila batasnya berimpit minimal 1 km.
--   panjang_batas_km adalah perkiraan panjang batas bersama. Disimpan dua arah agar mudah di-JOIN.
-- * v_ketetanggaan_wilayah: tepi graf yang dipakai model spasial dan pemerataan inflasi, yaitu tepi darat (jarak
--   garis lurus antar-centroid x faktor jalan 1,35 pada 45 km/jam) ditambah tepi laut dari rute_penyeberangan aktif
--   (durasi layar + tunggu + bongkar muat). Simeulue dan Sabang hanya terhubung lewat laut.
-- * penduduk_wilayah: Sensus Penduduk 2020 (BPS, sensus.bps.go.id tabel SP2020 jumlah penduduk menurut
--   kabupaten/kota), dipakai sebagai bobot konsumsi kab/kota ke provinsi dan provinsi ke nasional selama bobot IHK
--   per daerah belum tersedia.

CREATE TABLE IF NOT EXISTS ketetanggaan_wilayah (
    asal_kode        VARCHAR(4)   NOT NULL REFERENCES dim_wilayah (kode_bps),
    tujuan_kode      VARCHAR(4)   NOT NULL REFERENCES dim_wilayah (kode_bps),
    panjang_batas_km NUMERIC(7,1) NOT NULL CHECK (panjang_batas_km > 0),
    sumber           TEXT         NOT NULL DEFAULT 'GEOBOUNDARIES_BPS_2020',
    PRIMARY KEY (asal_kode, tujuan_kode),
    CHECK (asal_kode <> tujuan_kode)
);

COMMENT ON TABLE ketetanggaan_wilayah IS 'Pasangan kab/kota Aceh yang berbatasan darat (dua arah), dari poligon batas wilayah 2020.';

INSERT INTO ketetanggaan_wilayah (asal_kode, tujuan_kode, panjang_batas_km)
VALUES
       ('1102', '1103', 19.7),
       ('1103', '1102', 19.7),
       ('1102', '1175', 52.6),
       ('1175', '1102', 52.6),
       ('1103', '1104', 154.1),
       ('1104', '1103', 154.1),
       ('1103', '1112', 35.9),
       ('1112', '1103', 35.9),
       ('1103', '1113', 8.2),
       ('1113', '1103', 8.2),
       ('1103', '1175', 72.0),
       ('1175', '1103', 72.0),
       ('1104', '1113', 70.9),
       ('1113', '1104', 70.9),
       ('1104', '1175', 15.6),
       ('1175', '1104', 15.6),
       ('1105', '1106', 57.9),
       ('1106', '1105', 57.9),
       ('1105', '1111', 166.5),
       ('1111', '1105', 166.5),
       ('1105', '1113', 54.6),
       ('1113', '1105', 54.6),
       ('1105', '1114', 46.9),
       ('1114', '1105', 46.9),
       ('1105', '1117', 28.4),
       ('1117', '1105', 28.4),
       ('1105', '1173', 46.4),
       ('1173', '1105', 46.4),
       ('1106', '1107', 38.8),
       ('1107', '1106', 38.8),
       ('1106', '1109', 28.9),
       ('1109', '1106', 28.9),
       ('1106', '1110', 29.6),
       ('1110', '1106', 29.6),
       ('1106', '1113', 75.3),
       ('1113', '1106', 75.3),
       ('1106', '1115', 63.8),
       ('1115', '1106', 63.8),
       ('1106', '1117', 109.7),
       ('1117', '1106', 109.7),
       ('1107', '1109', 37.6),
       ('1109', '1107', 37.6),
       ('1107', '1115', 87.9),
       ('1115', '1107', 87.9),
       ('1107', '1116', 42.7),
       ('1116', '1107', 42.7),
       ('1108', '1109', 84.2),
       ('1109', '1108', 84.2),
       ('1108', '1116', 77.3),
       ('1116', '1108', 77.3),
       ('1108', '1171', 31.5),
       ('1171', '1108', 31.5),
       ('1109', '1110', 13.4),
       ('1110', '1109', 13.4),
       ('1109', '1116', 59.1),
       ('1116', '1109', 59.1),
       ('1109', '1118', 84.6),
       ('1118', '1109', 84.6),
       ('1110', '1111', 53.2),
       ('1111', '1110', 53.2),
       ('1110', '1117', 16.8),
       ('1117', '1110', 16.8),
       ('1110', '1118', 39.7),
       ('1118', '1110', 39.7),
       ('1111', '1117', 91.5),
       ('1117', '1111', 91.5),
       ('1111', '1174', 39.2),
       ('1174', '1111', 39.2),
       ('1112', '1113', 77.0),
       ('1113', '1112', 77.0),
       ('1112', '1115', 55.3),
       ('1115', '1112', 55.3),
       ('1113', '1114', 55.4),
       ('1114', '1113', 55.4),
       ('1113', '1115', 27.2),
       ('1115', '1113', 27.2),
       ('1114', '1173', 21.0),
       ('1173', '1114', 21.0)
ON CONFLICT (asal_kode, tujuan_kode) DO NOTHING;

CREATE OR REPLACE VIEW v_ketetanggaan_wilayah AS
WITH darat AS (
    SELECT k.asal_kode, k.tujuan_kode, 'DARAT'::text AS jenis, k.panjang_batas_km,
           round((2 * 6371 * asin(sqrt(
               power(sin(radians(b.lat - a.lat) / 2), 2)
               + cos(radians(a.lat)) * cos(radians(b.lat)) * power(sin(radians(b.lng - a.lng) / 2), 2)
           )) * 1.35)::numeric, 1) AS jarak_km,
           NULL::text AS rute_penyeberangan_kode
      FROM ketetanggaan_wilayah k
      JOIN dim_wilayah a ON a.kode_bps = k.asal_kode
      JOIN dim_wilayah b ON b.kode_bps = k.tujuan_kode
     WHERE a.lat IS NOT NULL AND b.lat IS NOT NULL
), laut AS (
    SELECT DISTINCT ON (x.asal_kode, x.tujuan_kode)
           x.asal_kode, x.tujuan_kode, 'LAUT'::text AS jenis, NULL::numeric AS panjang_batas_km,
           x.jarak_km, x.jam_tempuh, x.kode AS rute_penyeberangan_kode
      FROM (
        SELECT pa.kabupaten_kode AS asal_kode, pt.kabupaten_kode AS tujuan_kode, r.kode, r.jarak_laut_km AS jarak_km,
               round(((r.durasi_layar_menit + r.waktu_tunggu_pelabuhan_menit + r.waktu_bongkar_muat_menit) / 60.0)::numeric, 1)
                   AS jam_tempuh
          FROM rute_penyeberangan r
          JOIN pelabuhan pa ON pa.kode = r.asal_kode AND pa.aktif
          JOIN pelabuhan pt ON pt.kode = r.tujuan_kode AND pt.aktif
         WHERE r.aktif AND pa.kabupaten_kode <> pt.kabupaten_kode
        UNION ALL
        SELECT pt.kabupaten_kode, pa.kabupaten_kode, r.kode, r.jarak_laut_km,
               round(((r.durasi_layar_menit + r.waktu_tunggu_pelabuhan_menit + r.waktu_bongkar_muat_menit) / 60.0)::numeric, 1)
          FROM rute_penyeberangan r
          JOIN pelabuhan pa ON pa.kode = r.asal_kode AND pa.aktif
          JOIN pelabuhan pt ON pt.kode = r.tujuan_kode AND pt.aktif
         WHERE r.aktif AND pa.kabupaten_kode <> pt.kabupaten_kode
      ) x
     ORDER BY x.asal_kode, x.tujuan_kode, x.jam_tempuh
)
SELECT asal_kode, tujuan_kode, jenis, panjang_batas_km, jarak_km, round(jarak_km / 45.0, 1) AS jam_tempuh,
       rute_penyeberangan_kode
  FROM darat
UNION ALL
SELECT asal_kode, tujuan_kode, jenis, panjang_batas_km, jarak_km, jam_tempuh, rute_penyeberangan_kode
  FROM laut;

COMMENT ON VIEW v_ketetanggaan_wilayah IS 'Tepi graf antar kab/kota: darat (batas bersama) dan laut (rute penyeberangan aktif).';

CREATE TABLE IF NOT EXISTS penduduk_wilayah (
    wilayah_kode    VARCHAR(4)  PRIMARY KEY REFERENCES dim_wilayah (kode_bps),
    tahun           SMALLINT    NOT NULL,
    jumlah          BIGINT      NOT NULL CHECK (jumlah > 0),
    sumber          TEXT        NOT NULL,
    diperbarui_pada TIMESTAMPTZ NOT NULL DEFAULT now()
);

COMMENT ON TABLE penduduk_wilayah IS 'Jumlah penduduk per wilayah; bobot konsumsi kab/kota -> provinsi -> nasional.';

INSERT INTO penduduk_wilayah (wilayah_kode, tahun, jumlah, sumber)
VALUES ('1101', 2020, 92865, 'BPS_SP2020'), ('1102', 2020, 126514, 'BPS_SP2020'),
       ('1103', 2020, 232414, 'BPS_SP2020'), ('1104', 2020, 220860, 'BPS_SP2020'),
       ('1105', 2020, 422401, 'BPS_SP2020'), ('1106', 2020, 215576, 'BPS_SP2020'),
       ('1107', 2020, 198736, 'BPS_SP2020'), ('1108', 2020, 405535, 'BPS_SP2020'),
       ('1109', 2020, 435275, 'BPS_SP2020'), ('1110', 2020, 436418, 'BPS_SP2020'),
       ('1111', 2020, 602793, 'BPS_SP2020'), ('1112', 2020, 150775, 'BPS_SP2020'),
       ('1113', 2020, 99532, 'BPS_SP2020'), ('1114', 2020, 294356, 'BPS_SP2020'),
       ('1115', 2020, 168392, 'BPS_SP2020'), ('1116', 2020, 93159, 'BPS_SP2020'),
       ('1117', 2020, 161342, 'BPS_SP2020'), ('1118', 2020, 158397, 'BPS_SP2020'),
       ('1171', 2020, 252899, 'BPS_SP2020'), ('1172', 2020, 41197, 'BPS_SP2020'),
       ('1173', 2020, 185971, 'BPS_SP2020'), ('1174', 2020, 188713, 'BPS_SP2020'),
       ('1175', 2020, 90751, 'BPS_SP2020'),
       ('11', 2020, 5274871, 'BPS_SP2020'),
       ('0000', 2020, 270203917, 'BPS_SP2020')
ON CONFLICT (wilayah_kode) DO NOTHING;

-- +goose Down
DROP TABLE IF EXISTS penduduk_wilayah;
DROP VIEW IF EXISTS v_ketetanggaan_wilayah;
DROP TABLE IF EXISTS ketetanggaan_wilayah;
