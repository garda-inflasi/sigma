-- +goose Up
-- Lintas penyeberangan Aceh untuk rute lintas pulau (12-peta-spasial). Setiap baris menyebut sumbernya, dan
-- kolom_estimasi mendaftar angka yang bukan angka terbit. Berlaku dua arah. 1 mil laut = 1,852 km.
CREATE TABLE IF NOT EXISTS pelabuhan (
    kode           VARCHAR(24) PRIMARY KEY,
    nama           VARCHAR(120) NOT NULL,
    kabupaten_kode VARCHAR(4) NOT NULL REFERENCES dim_wilayah (kode_bps),
    pulau          VARCHAR(40) NOT NULL,
    lat            DOUBLE PRECISION NOT NULL CHECK (lat BETWEEN -11 AND 7),
    lng            DOUBLE PRECISION NOT NULL CHECK (lng BETWEEN 94 AND 142),
    sumber         TEXT NOT NULL,
    keterangan     TEXT,
    aktif          BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE TABLE IF NOT EXISTS rute_penyeberangan (
    kode                         VARCHAR(50) PRIMARY KEY,
    asal_kode                    VARCHAR(24) NOT NULL REFERENCES pelabuhan (kode),
    tujuan_kode                  VARCHAR(24) NOT NULL REFERENCES pelabuhan (kode),
    nama_kapal                   VARCHAR(120) NOT NULL,
    jenis_kapal                  VARCHAR(10) NOT NULL CHECK (jenis_kapal IN ('RORO', 'KMP', 'PERINTIS')),
    jarak_laut_km                NUMERIC(6, 1) NOT NULL CHECK (jarak_laut_km > 0),
    durasi_layar_menit           INTEGER NOT NULL CHECK (durasi_layar_menit > 0),
    waktu_tunggu_pelabuhan_menit INTEGER NOT NULL CHECK (waktu_tunggu_pelabuhan_menit >= 0),
    waktu_bongkar_muat_menit     INTEGER NOT NULL CHECK (waktu_bongkar_muat_menit >= 0),
    frekuensi_harian             NUMERIC(5, 2) NOT NULL CHECK (frekuensi_harian > 0),
    kolom_estimasi               TEXT[] NOT NULL DEFAULT '{}',
    jejak                        JSONB NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(jejak) = 'array'),
    sumber                       TEXT NOT NULL,
    keterangan                   TEXT NOT NULL,
    aktif                        BOOLEAN NOT NULL DEFAULT TRUE,
    CHECK (asal_kode <> tujuan_kode)
);

-- Koordinat dan jejak kapal: © kontributor OpenStreetMap (ODbL), diambil 20 Desember 2026.
INSERT INTO pelabuhan (kode, nama, kabupaten_kode, pulau, lat, lng, sumber, keterangan) VALUES
    ('ULEE-LHEUE', 'Pelabuhan Ulee Lheue, Banda Aceh', '1171', 'Sumatera', 5.56480, 95.29450, 'https://www.openstreetmap.org/?mlat=5.56480&mlon=95.29450#map=16/5.56480/95.29450', 'Titik di jalan umum 60 m dari dermaga, karena jalan di dalam pelabuhan bertanda pribadi di OpenStreetMap.'),
    ('BALOHAN', 'Pelabuhan Balohan, Sabang', '1172', 'Pulau Weh', 5.82646, 95.34741, 'https://www.openstreetmap.org/?mlat=5.82646&mlon=95.34741#map=16/5.82646/95.34741', NULL),
    ('LAMTENG', 'Pelabuhan Lamteng, Pulau Nasi', '1108', 'Pulo Aceh', 5.64331, 95.16200, 'https://www.openstreetmap.org/?mlat=5.64331&mlon=95.16200#map=16/5.64331/95.16200', NULL),
    ('SERAPUNG', 'Pelabuhan Serapung, Pulau Breueh', '1108', 'Pulo Aceh', 5.66427, 95.07694, 'https://www.openstreetmap.org/?mlat=5.66427&mlon=95.07694#map=16/5.66427/95.07694', 'Dermaga belum dipetakan di OpenStreetMap; koordinat memakai pusat Gampong Seurapong.'),
    ('LABUHAN-HAJI', 'Pelabuhan Labuhan Haji, Aceh Selatan', '1103', 'Sumatera', 3.54608, 96.99909, 'https://www.openstreetmap.org/?mlat=3.54608&mlon=96.99909#map=16/3.54608/96.99909', NULL),
    ('KUALA-BUBON', 'Pelabuhan Kuala Bubon (Meulaboh), Aceh Barat', '1107', 'Sumatera', 4.20520, 96.04023, 'https://www.openstreetmap.org/?mlat=4.20520&mlon=96.04023#map=16/4.20520/96.04023', NULL),
    ('CALANG', 'Pelabuhan Calang, Aceh Jaya', '1116', 'Sumatera', 4.63454, 95.57091, 'https://www.openstreetmap.org/?mlat=4.63454&mlon=95.57091#map=16/4.63454/95.57091', NULL),
    ('SINGKIL', 'Pelabuhan Penyeberangan Singkil, Aceh Singkil', '1102', 'Sumatera', 2.26811, 97.81261, 'https://www.openstreetmap.org/?mlat=2.26811&mlon=97.81261#map=16/2.26811/97.81261', NULL),
    ('PULAU-BANYAK', 'Pelabuhan Pulau Balai, Pulau Banyak', '1102', 'Pulau Banyak', 2.29713, 97.40668, 'https://www.openstreetmap.org/?mlat=2.29713&mlon=97.40668#map=16/2.29713/97.40668', NULL),
    ('SINABANG', 'Pelabuhan Kolok, Sinabang', '1101', 'Simeulue', 2.45605, 96.40290, 'https://www.openstreetmap.org/?mlat=2.45605&mlon=96.40290#map=16/2.45605/96.40290', NULL)
ON CONFLICT (kode) DO NOTHING;

INSERT INTO rute_penyeberangan (kode, asal_kode, tujuan_kode, nama_kapal, jenis_kapal, jarak_laut_km, durasi_layar_menit,
                                waktu_tunggu_pelabuhan_menit, waktu_bongkar_muat_menit, frekuensi_harian, kolom_estimasi,
                                jejak, sumber, keterangan) VALUES
    ('ULEE-LHEUE--BALOHAN', 'ULEE-LHEUE', 'BALOHAN', 'KMP BRR, KMP Aceh Hebat 2', 'RORO', 33.3, 120, 60, 60, 4.00, '{waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[[95.2945,5.5648],[95.3024,5.6006],[95.3187,5.6403],[95.3401,5.7194],[95.3523,5.7955],[95.3474,5.8265]]',
     'https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d',
     'Jarak menurut Pergub Aceh 08/2020 (18 mil laut). Layar sekitar 2 jam dan 4 keberangkatan per arah per hari menurut jadwal ASDP di RRI Sabang, 5 Agustus 2026 (https://rri.co.id/sabang/ekonomi/bisnis/2626768/jadwal-penyeberangan-kapal-roro-sabang-banda-aceh-5-agustus-2026). Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('ULEE-LHEUE--LAMTENG', 'ULEE-LHEUE', 'LAMTENG', 'KMP Papuyu', 'PERINTIS', 22.2, 103, 60, 60, 0.29, '{durasi_layar_menit,frekuensi_harian,waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[[95.2945,5.5648],[95.2963,5.573],[95.2892,5.5818],[95.2032,5.6435],[95.1841,5.6462],[95.162,5.6433]]',
     'https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d',
     'Jarak menurut Pergub Aceh 08/2020 (12 mil laut). Lama layar dihitung dari kecepatan KMP Papuyu sekitar 7 knot; ASDP menyebut kapal tidak berlayar setiap hari (https://aceh.antaranews.com/berita/377022/kmp-papuyu-hanya-layani-penyeberangan-perintis-ke-pulo-aceh-pada-2025), jumlah pastinya tidak terbit sehingga dipakai asumsi 2 kali per minggu. Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('ULEE-LHEUE--SERAPUNG', 'ULEE-LHEUE', 'SERAPUNG', 'KMP Papuyu', 'PERINTIS', 29.6, 137, 60, 60, 0.29, '{durasi_layar_menit,frekuensi_harian,waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[]',
     'https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d',
     'Jarak menurut Pergub Aceh 08/2020 (16 mil laut). Lama layar dihitung dari kecepatan KMP Papuyu sekitar 7 knot; jumlah keberangkatan tidak terbit sehingga dipakai asumsi 2 kali per minggu. Lintas dikonfirmasi InfoPublik, 17 Juni 2026 (https://infopublik.id/kategori/nusantara/974665/pascainsiden-kmp-aceh-hebat-2-asdp-sesuaikan-operasi-pelayaran-untuk-jaga-konektivitas-aceh). Alur pelayaran belum dipetakan, jadi garisnya lurus. Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('LABUHAN-HAJI--SINABANG', 'LABUHAN-HAJI', 'SINABANG', 'KMP Teluk Sinabang', 'KMP', 148.2, 540, 60, 60, 0.14, '{durasi_layar_menit,waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[[96.9991,3.5461],[96.4012,2.5162],[96.399,2.5012],[96.3864,2.4902],[96.4029,2.456]]',
     'https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d',
     'Jarak menurut Pergub Aceh 08/2020 (80 mil laut). Lama layar sekitar 9 jam dari catatan perjalanan, bukan dari operator (https://kataomed.com/jadwal-kapal/jadwal-kapal-ferry-dan-harga-tiketnya-dari-labuhan-haji-aceh-selatan-ke-sinabang-pulau-simeulue). Satu keberangkatan per minggu menurut jadwal ASDP Juni 2026 (https://www.kliksaja.id/nasional/98317223100/info-jadwal-kapal-asdp-kmp-teluk-sinabang-bulan-juni-2026-rute-singkil-labuhan-haji-sinabang-meulaboh). Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('KUALA-BUBON--SINABANG', 'KUALA-BUBON', 'SINABANG', 'KMP Teluk Sinabang', 'KMP', 222.2, 810, 60, 60, 0.14, '{durasi_layar_menit,waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[[96.0402,4.2052],[96.1345,4.1249],[96.4109,2.6437],[96.4136,2.5974],[96.4091,2.5654],[96.3994,2.5317],[96.3994,2.5035],[96.386,2.4905],[96.4029,2.456]]',
     'https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d',
     'Jarak menurut Pergub Aceh 08/2020 (120 mil laut). Lama layar belum ada sumbernya; dihitung dari kecepatan kapal yang sama di lintas Labuhan Haji–Sinabang. Satu keberangkatan per minggu menurut jadwal ASDP Juni 2026 (https://www.kliksaja.id/nasional/98317223100/info-jadwal-kapal-asdp-kmp-teluk-sinabang-bulan-juni-2026-rute-singkil-labuhan-haji-sinabang-meulaboh). Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('SINGKIL--SINABANG', 'SINGKIL', 'SINABANG', 'KMP Teluk Sinabang', 'KMP', 190.8, 840, 60, 60, 0.29, '{waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[]',
     'https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d',
     'Jarak menurut Pergub Aceh 08/2020 (103 mil laut). Lama layar 14 jam menurut RRI, 18 September 2026 (https://rri.co.id/aceh-singkil/ekonomi/bisnis/2736687/catat-jadwal-kapal-ferry-singkil-sinabang-jumat-18-september-2026). Dua keberangkatan per minggu menurut jadwal ASDP Juni 2026. Alur pelayaran belum dipetakan, jadi garisnya lurus. Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('CALANG--SINABANG', 'CALANG', 'SINABANG', 'KMP Aceh Hebat 1', 'RORO', 274.1, 840, 60, 60, 0.29, '{waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[[95.5709,4.6345],[96.4105,2.6437],[96.4133,2.5974],[96.4088,2.5655],[96.399,2.5318],[96.399,2.5035],[96.3838,2.4867],[96.4029,2.456]]',
     'https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d',
     'Jarak menurut Pergub Aceh 08/2020 (148 mil laut). Lama layar sekitar 14 jam menurut Dinas Perhubungan Aceh (https://dishub.acehprov.go.id/2021/08/08/penumpang-tidur-nyenyak-selama-berlayar/). Dua keberangkatan per minggu menurut jadwal ASDP Mei 2026 (https://parlementaria.id/jadwal-pelayaran-kapal-asdp-singkil-untuk-bulan-mei-2026/). Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('SINGKIL--PULAU-BANYAK', 'SINGKIL', 'PULAU-BANYAK', 'KMP Aceh Hebat 3', 'RORO', 52.0, 240, 60, 60, 0.43, '{jarak_laut_km,waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[[97.8126,2.2681],[97.799,2.2263],[97.7917,2.2188],[97.7829,2.2172],[97.4912,2.228],[97.4206,2.2808],[97.4141,2.3002],[97.4108,2.301],[97.4067,2.2971]]',
     'https://rri.co.id/aceh-singkil/ekonomi/bisnis/2736687/catat-jadwal-kapal-ferry-singkil-sinabang-jumat-18-september-2026',
     'Lama layar 4 jam menurut RRI, 18 September 2026. Jarak tidak ada di Pergub Aceh 08/2020; diukur dari garis kapal di OpenStreetMap. Tiga keberangkatan per minggu menurut jadwal ASDP Mei 2026 (https://parlementaria.id/jadwal-pelayaran-kapal-asdp-singkil-untuk-bulan-mei-2026/). Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.'),
    ('PULAU-BANYAK--SINABANG', 'PULAU-BANYAK', 'SINABANG', 'KMP Aceh Hebat 3', 'RORO', 112.9, 497, 60, 60, 0.29, '{jarak_laut_km,durasi_layar_menit,waktu_tunggu_pelabuhan_menit,waktu_bongkar_muat_menit}',
     '[]',
     'https://www.krusial.com/jadwal-kapal-aceh-hebat-3-rute-aceh-singkil-berlaku-hingga-20-agustus-2026/',
     'Jarak adalah garis lurus antarpelabuhan karena angka resmi tidak ada; lama layar dihitung dari kecepatan lintas Singkil–Sinabang. Dua keberangkatan per minggu menurut jadwal ASDP Mei 2026 (https://parlementaria.id/jadwal-pelayaran-kapal-asdp-singkil-untuk-bulan-mei-2026/). Waktu tunggu dan bongkar muat adalah asumsi perencanaan seragam 60 menit karena tidak ada angka resmi yang terbit.')
ON CONFLICT (kode) DO NOTHING;

-- +goose StatementBegin
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON public.pelabuhan, public.rute_penyeberangan TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
DROP TABLE IF EXISTS rute_penyeberangan;
DROP TABLE IF EXISTS pelabuhan;
