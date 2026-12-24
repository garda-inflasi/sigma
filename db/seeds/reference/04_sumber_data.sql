-- GARDA INFLASI - Katalog Sumber Data Eksternal (API & Scraper)
--
-- Sebelas sumber katalog dengan UUID stabil (garda_uuid_stabil('sumber_data', kode)). Sumber baru berstatus BELUM_AKTIF
-- tanpa statistik (keadaan eksekusi contoh ada di demo/05_ingestion_demo.sql), jadi aman di produksi.
--
-- sumber_crawl menghubungkan baris ke public.crawl_runs; status, waktu jalan, dan keberhasilan sumber tersebut dihitung
-- dari hasil crawl, bukan dari kolom tabel ini. SRC-OWM (OpenWeather) berstatus NONAKTIF: opsional, karena cuaca sudah
-- diambil dari BMKG dan Open-Meteo.
--
-- Idempoten: kunci kode. Dijalankan ulang hanya menyegarkan kolom identitas katalog; status, statistik eksekusi, dan
-- konfigurasi hasil operasi tidak pernah ditimpa.

-- =====================================================================
-- Tabel: sumber_data (11 baris)
-- =====================================================================
INSERT INTO sumber_data (id, kode, nama, penyedia, jenis, cakupan, jadwal_cron, robots_txt_patuh, atribusi, url_dasar, konfigurasi, status, sumber_crawl, keterangan) OVERRIDING SYSTEM VALUE VALUES
  ('b15a05c6-4945-3be3-a1c9-1f10e1225e45', 'SRC-BAPANAS', 'Panel Harga Bapanas', 'Badan Pangan Nasional', 'SCRAPER', 'Harga produsen & konsumen', '0 6 * * *', TRUE, 'Sumber: Panel Harga Pangan, Badan Pangan Nasional', 'https://panelharga.badanpangan.go.id', '{}'::jsonb, 'BELUM_AKTIF', '{BAPANAS}', ''),
  ('40745615-f152-32aa-b1e3-f54add179514', 'SRC-BI', 'PIHPS Nasional — harga pangan', 'Bank Indonesia', 'API', 'Pasar tradisional & modern', '0 6 * * *', TRUE, 'Sumber: Pusat Informasi Harga Pangan Strategis Nasional (PIHPS), Bank Indonesia', 'https://www.bi.go.id/hargapangan', '{}'::jsonb, 'BELUM_AKTIF', '{PIHPS}', ''),
  ('45586311-7d7f-3312-ac86-f004956548be', 'SRC-BMKG', 'BMKG — prakiraan & curah hujan', 'BMKG', 'API', '23 kab/kota', '0 6 * * *', TRUE, 'Sumber: Badan Meteorologi, Klimatologi, dan Geofisika (BMKG)', 'https://api.bmkg.go.id', '{}'::jsonb, 'BELUM_AKTIF', '{BMKG}', ''),
  ('e1f49004-97cf-3b83-9c13-15c6eb3112d6', 'SRC-BPS', 'BPS WebAPI — IHK & inflasi', 'BPS', 'API', 'Provinsi & 3 kota IHK', '0 6 * * *', TRUE, 'Sumber: Badan Pusat Statistik (BPS), webapi.bps.go.id', 'https://webapi.bps.go.id/v1/api', '{"domain": "1100"}'::jsonb, 'BELUM_AKTIF', '{BPS,BPS_TABLES}', ''),
  ('aa32af81-bc1d-30e3-82af-e242d5ec8a2a', 'SRC-CS', 'Telemetri cold storage', 'Sensor IoT fasilitas', 'API', '3 fasilitas operasional', '*/5 * * * *', TRUE, 'Sumber: sensor suhu fasilitas cold storage mitra', NULL, '{}'::jsonb, 'BELUM_AKTIF', '{}', 'Diisi langsung oleh sensor fasilitas'),
  ('28a1cdfe-2973-34f2-a274-8de8ccf4735b', 'SRC-DJPB', 'Kanwil DJPb — realisasi belanja', 'Kanwil DJPb Aceh', 'API', 'APBD & BTT 23 kab/kota', '0 7 * * 1', TRUE, 'Sumber: Kanwil Direktorat Jenderal Perbendaharaan Provinsi Aceh', NULL, '{}'::jsonb, 'BELUM_AKTIF', '{}', 'Belum ada konektor otomatis'),
  ('e03d48da-454a-3840-963e-cd7efd15d98d', 'SRC-DJPK', 'DJPK — APBD pemerintah daerah', 'Kementerian Keuangan', 'API', 'APBD provinsi & 23 kab/kota', '0 6 * * *', TRUE, 'Sumber: Direktorat Jenderal Perimbangan Keuangan, Kementerian Keuangan', 'https://djpk.kemenkeu.go.id', '{}'::jsonb, 'BELUM_AKTIF', '{DJPK}', ''),
  ('95e283c1-0550-3533-94b8-bd7682e591c5', 'SRC-OPEN-METEO', 'Open-Meteo — curah hujan & suhu harian', 'Open-Meteo', 'API', '23 kab/kota', '0 6 * * *', TRUE, 'Weather data by Open-Meteo.com', 'https://archive-api.open-meteo.com', '{}'::jsonb, 'BELUM_AKTIF', '{OPEN_METEO}', ''),
  ('5a2dfe7a-a025-389a-81f9-04db72abc477', 'SRC-OWM', 'OpenWeather — cuaca aktual', 'OpenWeather', 'API', 'Titik sentra produksi', '0 * * * *', TRUE, 'Weather data provided by OpenWeather', 'https://api.openweathermap.org/data/2.5', '{}'::jsonb, 'NONAKTIF', '{}', 'Dilewati (opsional — gunakan BMKG/OPEN_METEO)'),
  ('371f5560-5b0f-3e09-9937-ba0d9af88fb2', 'SRC-PORTAL', 'Portal harga Disperindag Aceh', 'Pemerintah Aceh', 'SCRAPER', 'Pasar induk provinsi', '0 12 * * *', TRUE, 'Sumber: Dinas Perindustrian dan Perdagangan Aceh', NULL, '{}'::jsonb, 'BELUM_AKTIF', '{}', 'Belum ada konektor otomatis'),
  ('0a9a1c31-c786-3195-9945-84907e56ccac', 'SRC-SP2KP', 'SP2KP — harga pangan Kemendag', 'Kementerian Perdagangan', 'API', 'Pasar pantauan kab/kota', '0 6,16,18 * * *', TRUE, 'Sumber: Sistem Pemantauan Pasar dan Kebutuhan Pokok (SP2KP), Kementerian Perdagangan', 'https://sp2kp.kemendag.go.id', '{}'::jsonb, 'BELUM_AKTIF', '{SP2KP}', '')
ON CONFLICT (kode) DO UPDATE SET
    nama = EXCLUDED.nama, penyedia = EXCLUDED.penyedia, jenis = EXCLUDED.jenis, cakupan = EXCLUDED.cakupan,
    jadwal_cron = EXCLUDED.jadwal_cron, robots_txt_patuh = EXCLUDED.robots_txt_patuh, atribusi = EXCLUDED.atribusi,
    url_dasar = EXCLUDED.url_dasar, sumber_crawl = EXCLUDED.sumber_crawl, keterangan = EXCLUDED.keterangan;


