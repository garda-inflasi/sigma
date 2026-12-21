-- +goose Up
-- Katalog sumber data dihubungkan ke hasil crawler (public.crawl_runs).
--
-- Sebelumnya status sumber dibaca dari eksekusi_sumber, tabel eksekusi milik konektor lama yang tidak ditulis lagi
-- oleh crawler. Akibatnya halaman Sumber Data menampilkan galat lama dan tidak pernah berubah setelah crawl.
--
-- * sumber_data.sumber_crawl : kode sumber di crawl_runs yang mengisi baris katalog ini; kosong = tidak ada konektor.
-- * sumber_data.keterangan   : alasan yang ditampilkan bila sumber sengaja tidak dijalankan.
-- * crawl_runs.rincian       : {"silver": n, "tak_terpetakan": {kode: n}, "tidak_valid": {alasan: n}}.

ALTER TABLE sumber_data ADD COLUMN IF NOT EXISTS sumber_crawl TEXT[] NOT NULL DEFAULT '{}';
ALTER TABLE sumber_data ADD COLUMN IF NOT EXISTS keterangan TEXT NOT NULL DEFAULT '';
ALTER TABLE crawl_runs ADD COLUMN IF NOT EXISTS rincian JSONB NOT NULL DEFAULT '{}'::jsonb;

COMMENT ON COLUMN sumber_data.sumber_crawl IS 'Kode crawl_runs.sumber yang mengisi katalog ini; kosong berarti belum ada konektor.';
COMMENT ON COLUMN sumber_data.keterangan IS 'Penjelasan untuk pengguna bila sumber sengaja tidak dijalankan.';
COMMENT ON COLUMN crawl_runs.rincian IS 'Hitungan baris: silver (masuk PostgreSQL), tak_terpetakan per kode, tidak_valid per alasan.';

-- Semua sumber crawler dijalankan sekali sehari pukul 06.00 WIB (apps/crawler/src/scheduler.rs).
UPDATE sumber_data s
   SET sumber_crawl = v.sumber_crawl, jadwal_cron = '0 6 * * *'
  FROM (VALUES ('SRC-BI',      ARRAY['PIHPS']),
               ('SRC-BAPANAS', ARRAY['BAPANAS']),
               ('SRC-BMKG',    ARRAY['BMKG']),
               ('SRC-BPS',     ARRAY['BPS', 'BPS_TABLES'])) AS v(kode, sumber_crawl)
 WHERE s.kode = v.kode;

INSERT INTO sumber_data (id, kode, nama, penyedia, jenis, cakupan, jadwal_cron, robots_txt_patuh, atribusi, url_dasar,
                         status, sumber_crawl) OVERRIDING SYSTEM VALUE
SELECT garda_uuid_stabil('sumber_data', v.kode), v.kode, v.nama, v.penyedia, 'API', v.cakupan, '0 6 * * *', TRUE,
       v.atribusi, v.url_dasar, 'BELUM_AKTIF', v.sumber_crawl
  FROM (VALUES
    ('SRC-OPEN-METEO', 'Open-Meteo — curah hujan & suhu harian', 'Open-Meteo', '23 kab/kota',
     'Weather data by Open-Meteo.com', 'https://archive-api.open-meteo.com', ARRAY['OPEN_METEO']),
    ('SRC-SP2KP', 'SP2KP — harga pangan Kemendag', 'Kementerian Perdagangan', 'Pasar pantauan kab/kota',
     'Sumber: Sistem Pemantauan Pasar dan Kebutuhan Pokok (SP2KP), Kementerian Perdagangan',
     'https://sp2kp.kemendag.go.id', ARRAY['SP2KP']),
    ('SRC-DJPK', 'DJPK — APBD pemerintah daerah', 'Kementerian Keuangan', 'APBD provinsi & 23 kab/kota',
     'Sumber: Direktorat Jenderal Perimbangan Keuangan, Kementerian Keuangan', 'https://djpk.kemenkeu.go.id',
     ARRAY['DJPK'])
  ) AS v(kode, nama, penyedia, cakupan, atribusi, url_dasar, sumber_crawl)
ON CONFLICT (kode) DO UPDATE SET sumber_crawl = EXCLUDED.sumber_crawl, jadwal_cron = EXCLUDED.jadwal_cron;

-- OpenWeather butuh kunci berbayar dan datanya sudah ada dari BMKG dan Open-Meteo, jadi tidak dianggap gagal.
UPDATE sumber_data
   SET status = 'NONAKTIF', terakhir_jalan = NULL, keberhasilan_7h = NULL, latensi_ms = 0,
       keterangan = 'Dilewati (opsional — gunakan BMKG/OPEN_METEO)'
 WHERE kode = 'SRC-OWM';

UPDATE sumber_data SET keterangan = 'Belum ada konektor otomatis' WHERE kode IN ('SRC-DJPB', 'SRC-PORTAL');
UPDATE sumber_data SET keterangan = 'Diisi langsung oleh sensor fasilitas' WHERE kode = 'SRC-CS';

-- +goose Down
UPDATE sumber_data SET status = 'BELUM_AKTIF' WHERE status = 'NONAKTIF';
UPDATE sumber_data SET jadwal_cron = '0 10 * * *' WHERE kode = 'SRC-BI';
UPDATE sumber_data SET jadwal_cron = '0 11 * * *' WHERE kode = 'SRC-BAPANAS';
UPDATE sumber_data SET jadwal_cron = '0 */3 * * *' WHERE kode = 'SRC-BMKG';
-- Baris yang sudah dipakai data (harga_eksternal) tidak dihapus supaya data tidak ikut hilang.
DELETE FROM sumber_data s
 WHERE s.kode IN ('SRC-OPEN-METEO', 'SRC-SP2KP', 'SRC-DJPK')
   AND NOT EXISTS (SELECT 1 FROM harga_eksternal h WHERE h.sumber_id = s.id);
ALTER TABLE crawl_runs DROP COLUMN IF EXISTS rincian;
ALTER TABLE sumber_data DROP COLUMN IF EXISTS keterangan;
ALTER TABLE sumber_data DROP COLUMN IF EXISTS sumber_crawl;
