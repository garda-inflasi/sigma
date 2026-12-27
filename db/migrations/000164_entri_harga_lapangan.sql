-- Data kiriman aplikasi lapangan, dan KONFLIK tidak ikut KPI.
--
-- akurasi_m dan sumber_lokasi datang dari ponsel; SIMULASI ditandai untuk validator, tidak ditolak. perangkat_id dikirim
-- klien dan bisa dipalsukan, jadi bukan dasar keputusan izin. Definisi mv_kpi_operasional sama dengan 000124 selain
-- pengecualian KONFLIK.

-- +goose Up
-- +goose StatementBegin
ALTER TABLE entri_harga
    ADD COLUMN IF NOT EXISTS akurasi_m DOUBLE PRECISION
        CONSTRAINT chk_entri_harga_akurasi CHECK (akurasi_m BETWEEN 0 AND 100000),
    ADD COLUMN IF NOT EXISTS sumber_lokasi VARCHAR(10)
        CONSTRAINT chk_entri_harga_sumber_lokasi CHECK (sumber_lokasi IN ('GPS', 'JARINGAN', 'SIMULASI')),
    ADD COLUMN IF NOT EXISTS perangkat_id UUID
        CONSTRAINT chk_entri_harga_perangkat CHECK (perangkat_id <> '00000000-0000-0000-0000-000000000000'),
    ADD COLUMN IF NOT EXISTS versi_app VARCHAR(32)
        CONSTRAINT chk_entri_harga_versi_app CHECK (versi_app ~ '^[0-9]+[.][0-9]+[.][0-9]+$');

-- Kursor Riwayat (dicatat_pada, id); menggantikan indeks yang menjadi awalannya.
CREATE INDEX IF NOT EXISTS idx_entri_harga_petugas_riwayat ON entri_harga (petugas_id, dicatat_pada DESC, id DESC);
DROP INDEX IF EXISTS idx_entri_harga_petugas_dicatat;

CREATE OR REPLACE VIEW kinerja_petugas AS
SELECT p.id AS petugas_id,
    p.nama AS nama_petugas,
    p.kabupaten_kode,
    count(DISTINCT e.id)::integer AS total_entri,
    count(DISTINCT e.id) FILTER (WHERE e.status = ANY (ARRAY['DIVALIDASI'::status_entri, 'DIPUBLIKASI'::status_entri]))::integer AS entri_valid,
    count(DISTINCT e.id) FILTER (WHERE e.status = 'DITOLAK'::status_entri)::integer AS entri_ditolak,
        CASE
            WHEN count(DISTINCT e.id) FILTER (WHERE e.status = ANY (ARRAY['DIVALIDASI'::status_entri, 'DIPUBLIKASI'::status_entri, 'DITOLAK'::status_entri])) = 0 THEN 0::double precision
            ELSE round(count(DISTINCT e.id) FILTER (WHERE e.status = 'DITOLAK'::status_entri)::numeric / count(DISTINCT e.id) FILTER (WHERE e.status = ANY (ARRAY['DIVALIDASI'::status_entri, 'DIPUBLIKASI'::status_entri, 'DITOLAK'::status_entri]))::numeric * 100::numeric, 2)::double precision
        END AS rasio_penolakan_pct,
    count(DISTINCT t.id)::integer AS total_tugas,
    count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas)::integer AS tugas_selesai,
    count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas AND (t.selesai_pada IS NULL OR t.selesai_pada <= t.tenggat))::integer AS tugas_tepat_waktu,
        CASE
            WHEN count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas) = 0 THEN 100::double precision
            ELSE round(count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas AND (t.selesai_pada IS NULL OR t.selesai_pada <= t.tenggat))::numeric / count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas)::numeric * 100::numeric, 2)::double precision
        END AS ketepatan_tenggat_pct
   FROM pengguna p
     LEFT JOIN entri_harga e ON e.petugas_id = p.id AND e.status <> 'KONFLIK'
     LEFT JOIN tugas_lapangan t ON t.petugas_id = p.id
  WHERE (p.peran = ANY (ARRAY['OPS_MAHASISWA'::peran, 'OPS_KOORDINATOR'::peran])) AND p.status = 'AKTIF'::status_akun
  GROUP BY p.id, p.nama, p.kabupaten_kode;

DROP MATERIALIZED VIEW IF EXISTS mv_kpi_operasional;

CREATE MATERIALIZED VIEW mv_kpi_operasional AS
WITH p AS (
    SELECT (now() AT TIME ZONE 'Asia/Jakarta')::date AS hari_ini
),
hari AS (
    SELECT p.hari_ini + g.n AS tanggal FROM p, generate_series(-119, 1) AS g(n)
),
entri AS (
    SELECT (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tanggal, ps.kabupaten_kode, e.komoditas_kode,
           COUNT(*) AS total,
           COUNT(*) FILTER (WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI')) AS valid
      FROM entri_harga e
      JOIN pasar ps ON ps.kode = e.pasar_id
     WHERE e.status NOT IN ('DRAF', 'KONFLIK')
       AND e.dicatat_pada >= (SELECT (p.hari_ini - 119)::timestamp AT TIME ZONE 'Asia/Jakarta' FROM p)
       AND e.dicatat_pada <  (SELECT (p.hari_ini + 1)::timestamp AT TIME ZONE 'Asia/Jakarta' FROM p)
     GROUP BY 1, 2, 3
),
harga AS (
    SELECT g.tanggal, g.kabupaten_kode, g.komoditas_kode, g.rata_rata,
           (SELECT SUM(b.rata_rata * b.jumlah) / SUM(b.jumlah)
              FROM agregat_harga_harian b
             WHERE b.tipe = 'KONSUMEN' AND b.komoditas_kode = g.komoditas_kode AND b.kabupaten_kode = g.kabupaten_kode
               AND b.tanggal BETWEEN g.tanggal - 7 AND g.tanggal - 1) AS basis
      FROM agregat_harga_harian g
     WHERE g.tipe = 'KONSUMEN'
       AND g.tanggal BETWEEN (SELECT p.hari_ini - 119 FROM p) AND (SELECT p.hari_ini FROM p)
),
lot AS (
    SELECT c.kabupaten_kode, s.komoditas_kode, s.volume_ton,
           (s.masuk_pada AT TIME ZONE 'Asia/Jakarta')::date AS masuk,
           (s.kedaluwarsa_pada AT TIME ZONE 'Asia/Jakarta')::date AS kedaluwarsa
      FROM stok_cold_storage s
      JOIN cold_storage c ON c.id = s.cold_storage_id AND c.status = 'OPERASIONAL'
     WHERE s.kedaluwarsa_pada >= (SELECT (p.hari_ini - 119)::timestamp AT TIME ZONE 'Asia/Jakarta' FROM p)
),
kapasitas AS (
    SELECT kabupaten_kode, SUM(kapasitas_ton)::double precision AS ton
      FROM cold_storage
     WHERE status = 'OPERASIONAL'
     GROUP BY kabupaten_kode
)
SELECT 'entri'::text AS indikator, tanggal, kabupaten_kode, komoditas_kode,
       total::double precision AS pembilang, 0::double precision AS penyebut
  FROM entri
UNION ALL
SELECT 'validasi', tanggal, kabupaten_kode, komoditas_kode, valid::double precision, total::double precision
  FROM entri
UNION ALL
SELECT 'waspada', tanggal, kabupaten_kode, komoditas_kode, 1::double precision, 0::double precision
  FROM harga
 WHERE basis > 0 AND (rata_rata - basis) / basis > 0.07
UNION ALL
SELECT 'cs', h.tanggal, l.kabupaten_kode, l.komoditas_kode, SUM(l.volume_ton)::double precision, 0::double precision
  FROM hari h
  JOIN lot l ON l.masuk <= h.tanggal AND l.kedaluwarsa > h.tanggal
 GROUP BY h.tanggal, l.kabupaten_kode, l.komoditas_kode
UNION ALL
SELECT 'cs', h.tanggal, k.kabupaten_kode, ''::varchar(255), 0::double precision, k.ton
  FROM hari h CROSS JOIN kapasitas k
WITH DATA;

CREATE UNIQUE INDEX uq_mv_kpi_operasional
    ON mv_kpi_operasional (indikator, tanggal, kabupaten_kode, komoditas_kode);

COMMENT ON MATERIALIZED VIEW mv_kpi_operasional IS
    'Fakta harian KPI operasional per kabupaten dan komoditas (pembilang/penyebut); lihat 000124 dan 000164. Nilai kartu dihitung pembaca.';

DO $hak$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        PERFORM garda_terapkan_hak_aplikasi();
    END IF;
END
$hak$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
CREATE OR REPLACE VIEW kinerja_petugas AS
SELECT p.id AS petugas_id,
    p.nama AS nama_petugas,
    p.kabupaten_kode,
    count(DISTINCT e.id)::integer AS total_entri,
    count(DISTINCT e.id) FILTER (WHERE e.status = ANY (ARRAY['DIVALIDASI'::status_entri, 'DIPUBLIKASI'::status_entri]))::integer AS entri_valid,
    count(DISTINCT e.id) FILTER (WHERE e.status = 'DITOLAK'::status_entri)::integer AS entri_ditolak,
        CASE
            WHEN count(DISTINCT e.id) FILTER (WHERE e.status = ANY (ARRAY['DIVALIDASI'::status_entri, 'DIPUBLIKASI'::status_entri, 'DITOLAK'::status_entri])) = 0 THEN 0::double precision
            ELSE round(count(DISTINCT e.id) FILTER (WHERE e.status = 'DITOLAK'::status_entri)::numeric / count(DISTINCT e.id) FILTER (WHERE e.status = ANY (ARRAY['DIVALIDASI'::status_entri, 'DIPUBLIKASI'::status_entri, 'DITOLAK'::status_entri]))::numeric * 100::numeric, 2)::double precision
        END AS rasio_penolakan_pct,
    count(DISTINCT t.id)::integer AS total_tugas,
    count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas)::integer AS tugas_selesai,
    count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas AND (t.selesai_pada IS NULL OR t.selesai_pada <= t.tenggat))::integer AS tugas_tepat_waktu,
        CASE
            WHEN count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas) = 0 THEN 100::double precision
            ELSE round(count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas AND (t.selesai_pada IS NULL OR t.selesai_pada <= t.tenggat))::numeric / count(DISTINCT t.id) FILTER (WHERE t.status = 'SELESAI'::status_tugas)::numeric * 100::numeric, 2)::double precision
        END AS ketepatan_tenggat_pct
   FROM pengguna p
     LEFT JOIN entri_harga e ON e.petugas_id = p.id
     LEFT JOIN tugas_lapangan t ON t.petugas_id = p.id
  WHERE (p.peran = ANY (ARRAY['OPS_MAHASISWA'::peran, 'OPS_KOORDINATOR'::peran])) AND p.status = 'AKTIF'::status_akun
  GROUP BY p.id, p.nama, p.kabupaten_kode;

DROP MATERIALIZED VIEW IF EXISTS mv_kpi_operasional;

CREATE MATERIALIZED VIEW mv_kpi_operasional AS
WITH p AS (
    SELECT (now() AT TIME ZONE 'Asia/Jakarta')::date AS hari_ini
),
hari AS (
    SELECT p.hari_ini + g.n AS tanggal FROM p, generate_series(-119, 1) AS g(n)
),
entri AS (
    SELECT (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tanggal, ps.kabupaten_kode, e.komoditas_kode,
           COUNT(*) AS total,
           COUNT(*) FILTER (WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI')) AS valid
      FROM entri_harga e
      JOIN pasar ps ON ps.kode = e.pasar_id
     WHERE e.status <> 'DRAF'
       AND e.dicatat_pada >= (SELECT (p.hari_ini - 119)::timestamp AT TIME ZONE 'Asia/Jakarta' FROM p)
       AND e.dicatat_pada <  (SELECT (p.hari_ini + 1)::timestamp AT TIME ZONE 'Asia/Jakarta' FROM p)
     GROUP BY 1, 2, 3
),
harga AS (
    SELECT g.tanggal, g.kabupaten_kode, g.komoditas_kode, g.rata_rata,
           (SELECT SUM(b.rata_rata * b.jumlah) / SUM(b.jumlah)
              FROM agregat_harga_harian b
             WHERE b.tipe = 'KONSUMEN' AND b.komoditas_kode = g.komoditas_kode AND b.kabupaten_kode = g.kabupaten_kode
               AND b.tanggal BETWEEN g.tanggal - 7 AND g.tanggal - 1) AS basis
      FROM agregat_harga_harian g
     WHERE g.tipe = 'KONSUMEN'
       AND g.tanggal BETWEEN (SELECT p.hari_ini - 119 FROM p) AND (SELECT p.hari_ini FROM p)
),
lot AS (
    SELECT c.kabupaten_kode, s.komoditas_kode, s.volume_ton,
           (s.masuk_pada AT TIME ZONE 'Asia/Jakarta')::date AS masuk,
           (s.kedaluwarsa_pada AT TIME ZONE 'Asia/Jakarta')::date AS kedaluwarsa
      FROM stok_cold_storage s
      JOIN cold_storage c ON c.id = s.cold_storage_id AND c.status = 'OPERASIONAL'
     WHERE s.kedaluwarsa_pada >= (SELECT (p.hari_ini - 119)::timestamp AT TIME ZONE 'Asia/Jakarta' FROM p)
),
kapasitas AS (
    SELECT kabupaten_kode, SUM(kapasitas_ton)::double precision AS ton
      FROM cold_storage
     WHERE status = 'OPERASIONAL'
     GROUP BY kabupaten_kode
)
SELECT 'entri'::text AS indikator, tanggal, kabupaten_kode, komoditas_kode,
       total::double precision AS pembilang, 0::double precision AS penyebut
  FROM entri
UNION ALL
SELECT 'validasi', tanggal, kabupaten_kode, komoditas_kode, valid::double precision, total::double precision
  FROM entri
UNION ALL
SELECT 'waspada', tanggal, kabupaten_kode, komoditas_kode, 1::double precision, 0::double precision
  FROM harga
 WHERE basis > 0 AND (rata_rata - basis) / basis > 0.07
UNION ALL
SELECT 'cs', h.tanggal, l.kabupaten_kode, l.komoditas_kode, SUM(l.volume_ton)::double precision, 0::double precision
  FROM hari h
  JOIN lot l ON l.masuk <= h.tanggal AND l.kedaluwarsa > h.tanggal
 GROUP BY h.tanggal, l.kabupaten_kode, l.komoditas_kode
UNION ALL
SELECT 'cs', h.tanggal, k.kabupaten_kode, ''::varchar(255), 0::double precision, k.ton
  FROM hari h CROSS JOIN kapasitas k
WITH DATA;

CREATE UNIQUE INDEX uq_mv_kpi_operasional
    ON mv_kpi_operasional (indikator, tanggal, kabupaten_kode, komoditas_kode);

COMMENT ON MATERIALIZED VIEW mv_kpi_operasional IS
    'Fakta harian KPI operasional per kabupaten dan komoditas (pembilang/penyebut); lihat 000124. Nilai kartu dihitung pembaca.';

DO $hak$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        PERFORM garda_terapkan_hak_aplikasi();
    END IF;
END
$hak$;

CREATE INDEX IF NOT EXISTS idx_entri_harga_petugas_dicatat ON entri_harga (petugas_id, dicatat_pada DESC);
DROP INDEX IF EXISTS idx_entri_harga_petugas_riwayat;

ALTER TABLE entri_harga
    DROP COLUMN IF EXISTS akurasi_m,
    DROP COLUMN IF EXISTS sumber_lokasi,
    DROP COLUMN IF EXISTS perangkat_id,
    DROP COLUMN IF EXISTS versi_app;
-- +goose StatementEnd
