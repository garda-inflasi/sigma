-- Kalender Aceh: satu sumber untuk hari libur, tradisi, bencana, dan pemulihan, yang juga dibaca model ML.
--
-- * kalender_regulasi          : dasar hukum (SKB, qanun, pergub, kepgub, ...).
-- * kalender_peristiwa         : satu baris per kejadian per tahun. Baris DISETUJUI tidak pernah ditimpa: perubahan
--                                menjadi baris revisi (menggantikan_id), dan baris lama DIARSIPKAN saat revisi disetujui.
-- * kalender_peristiwa_wilayah : kabupaten terdampak bila cakupan = KABUPATEN.
-- * kalender_peristiwa_komoditas : komoditas terdampak (opsional).
-- * kalender_bencana           : rincian 1:1 untuk kategori BENCANA.
-- * kalender_bencana_fase      : fase per kabupaten; perpanjangan adalah baris baru.
-- * kalender_versi             : satu baris; naik setiap kali isi yang disetujui berubah. Siklus ML mencatat versi dan
--                                hash yang dipakainya di ml_training_cycles.
--
-- diketahui_pada = tanggal informasi tersedia bagi publik. Model pada hari t hanya membaca baris dengan
-- diketahui_pada <= t, jadi kolom ini wajib dan tidak boleh diisi mundur tanpa sumber.

-- +goose Up
-- +goose StatementBegin
CREATE EXTENSION IF NOT EXISTS btree_gist;

CREATE TABLE kalender_regulasi (
    id                 UUID         PRIMARY KEY DEFAULT gen_random_uuid(),
    jenis              VARCHAR(24)  NOT NULL,
    nomor              VARCHAR(120) NOT NULL,
    tahun              SMALLINT     NOT NULL,
    tentang            TEXT         NOT NULL,
    tanggal_penetapan  DATE         NULL,
    tanggal_berlaku    DATE         NULL,
    url_sumber         TEXT         NULL,
    status             VARCHAR(16)  NOT NULL DEFAULT 'BERLAKU',
    pengganti_id       UUID         NULL REFERENCES kalender_regulasi (id) ON DELETE SET NULL,
    catatan            TEXT         NOT NULL DEFAULT '',
    versi              INTEGER      NOT NULL DEFAULT 1,
    dibuat_oleh        UUID         NULL REFERENCES pengguna (id) ON DELETE SET NULL,
    dibuat_pada        TIMESTAMPTZ  NOT NULL DEFAULT now(),
    diperbarui_pada    TIMESTAMPTZ  NOT NULL DEFAULT now(),
    CONSTRAINT uq_kalender_regulasi UNIQUE (jenis, nomor, tahun),
    CONSTRAINT chk_kalender_regulasi_jenis CHECK (jenis IN ('SKB_MENTERI', 'QANUN', 'PERGUB', 'KEPGUB', 'SE_GUBERNUR',
        'PERBUP_PERWAL', 'KEPBUP_KEPWAL', 'LAINNYA')),
    CONSTRAINT chk_kalender_regulasi_status CHECK (status IN ('BERLAKU', 'DIUBAH', 'DICABUT')),
    CONSTRAINT chk_kalender_regulasi_tahun CHECK (tahun BETWEEN 1945 AND 2100),
    CONSTRAINT chk_kalender_regulasi_pengganti CHECK (pengganti_id IS NULL OR pengganti_id <> id)
);

CREATE TABLE kalender_peristiwa (
    id               UUID         PRIMARY KEY DEFAULT gen_random_uuid(),
    kode             VARCHAR(80)  NOT NULL UNIQUE,
    seri_kode        VARCHAR(48)  NOT NULL,
    nama             VARCHAR(160) NOT NULL,
    deskripsi        TEXT         NOT NULL DEFAULT '',
    kategori         VARCHAR(24)  NOT NULL,
    hari_libur       BOOLEAN      NOT NULL DEFAULT FALSE,
    tanggal_mulai    DATE         NOT NULL,
    tanggal_selesai  DATE         NULL,
    tanggal_hijriah  VARCHAR(48)  NULL,
    kepastian        VARCHAR(16)  NOT NULL DEFAULT 'PERKIRAAN',
    diketahui_pada   DATE         NOT NULL,
    cakupan          VARCHAR(16)  NOT NULL DEFAULT 'PROVINSI',
    -- 'PROVINSI', atau kode kabupaten terurut dipisah koma; diisi pemicu dari tabel relasi.
    cakupan_kunci    TEXT         NOT NULL DEFAULT 'PROVINSI',
    regulasi_id      UUID         NULL REFERENCES kalender_regulasi (id) ON DELETE RESTRICT,
    url_sumber       TEXT         NULL,
    catatan          TEXT         NOT NULL DEFAULT '',
    status           VARCHAR(16)  NOT NULL DEFAULT 'DRAF',
    menggantikan_id  UUID         NULL REFERENCES kalender_peristiwa (id) ON DELETE SET NULL,
    versi            INTEGER      NOT NULL DEFAULT 1,
    asal             VARCHAR(16)  NOT NULL DEFAULT 'MANUAL',
    dibuat_oleh      UUID         NULL REFERENCES pengguna (id) ON DELETE SET NULL,
    diajukan_oleh    UUID         NULL REFERENCES pengguna (id) ON DELETE SET NULL,
    diajukan_pada    TIMESTAMPTZ  NULL,
    diputuskan_oleh  UUID         NULL REFERENCES pengguna (id) ON DELETE SET NULL,
    diputuskan_pada  TIMESTAMPTZ  NULL,
    alasan           TEXT         NULL,
    -- Rentang versi kalender yang memuat baris ini; NULL = belum pernah / masih berlaku.
    berlaku_versi    BIGINT       NULL,
    berakhir_versi   BIGINT       NULL,
    dibuat_pada      TIMESTAMPTZ  NOT NULL DEFAULT now(),
    diperbarui_pada  TIMESTAMPTZ  NOT NULL DEFAULT now(),
    CONSTRAINT chk_kalender_peristiwa_kategori CHECK (kategori IN ('LIBUR_NASIONAL', 'CUTI_BERSAMA', 'LIBUR_DAERAH',
        'KEAGAMAAN', 'TRADISI', 'PERINGATAN', 'EVENT', 'PANEN', 'BENCANA')),
    CONSTRAINT chk_kalender_peristiwa_tanggal CHECK (tanggal_selesai IS NULL OR tanggal_selesai >= tanggal_mulai),
    CONSTRAINT chk_kalender_peristiwa_selesai CHECK (tanggal_selesai IS NOT NULL OR kategori = 'BENCANA'),
    CONSTRAINT chk_kalender_peristiwa_kepastian CHECK (kepastian IN ('PERKIRAAN', 'DITETAPKAN')),
    CONSTRAINT chk_kalender_peristiwa_cakupan CHECK (cakupan IN ('PROVINSI', 'KABUPATEN')),
    CONSTRAINT chk_kalender_peristiwa_status CHECK (status IN ('DRAF', 'DIAJUKAN', 'DISETUJUI', 'DITOLAK', 'DIARSIPKAN')),
    CONSTRAINT chk_kalender_peristiwa_asal CHECK (asal IN ('MANUAL', 'REFERENSI', 'SALIN_TAHUN', 'IMPOR')),
    CONSTRAINT chk_kalender_peristiwa_regulasi CHECK (status <> 'DISETUJUI' OR regulasi_id IS NOT NULL
        OR kategori NOT IN ('LIBUR_NASIONAL', 'CUTI_BERSAMA', 'LIBUR_DAERAH')),
    CONSTRAINT chk_kalender_peristiwa_dua_orang CHECK (status <> 'DISETUJUI' OR diajukan_oleh IS NULL
        OR diputuskan_oleh IS NULL OR diajukan_oleh <> diputuskan_oleh)
);

-- Satu kejadian disetujui per seri, tanggal, dan cakupan; satu usulan baru yang sama tidak boleh dobel. Revisi boleh
-- berdampingan dengan baris yang digantikannya sampai diputuskan, tetapi hanya satu revisi terbuka per baris.
CREATE UNIQUE INDEX uq_kalender_peristiwa_disetujui
    ON kalender_peristiwa (seri_kode, tanggal_mulai, cakupan_kunci) WHERE status = 'DISETUJUI';
CREATE UNIQUE INDEX uq_kalender_peristiwa_usulan
    ON kalender_peristiwa (seri_kode, tanggal_mulai, cakupan_kunci) WHERE status IN ('DRAF', 'DIAJUKAN');
CREATE UNIQUE INDEX uq_kalender_peristiwa_revisi
    ON kalender_peristiwa (menggantikan_id) WHERE menggantikan_id IS NOT NULL AND status IN ('DRAF', 'DIAJUKAN');
CREATE INDEX idx_kalender_peristiwa_tanggal ON kalender_peristiwa (tanggal_mulai, tanggal_selesai);
CREATE INDEX idx_kalender_peristiwa_status ON kalender_peristiwa (status, tanggal_mulai);
CREATE INDEX idx_kalender_peristiwa_regulasi ON kalender_peristiwa (regulasi_id);

CREATE TABLE kalender_peristiwa_wilayah (
    peristiwa_id    UUID        NOT NULL REFERENCES kalender_peristiwa (id) ON DELETE CASCADE,
    kabupaten_kode  VARCHAR(10) NOT NULL REFERENCES kabupaten (kode) ON DELETE RESTRICT,
    CONSTRAINT pk_kalender_peristiwa_wilayah PRIMARY KEY (peristiwa_id, kabupaten_kode)
);

CREATE TABLE kalender_peristiwa_komoditas (
    peristiwa_id    UUID         NOT NULL REFERENCES kalender_peristiwa (id) ON DELETE CASCADE,
    komoditas_kode  VARCHAR(255) NOT NULL REFERENCES komoditas (kode) ON DELETE CASCADE,
    CONSTRAINT pk_kalender_peristiwa_komoditas PRIMARY KEY (peristiwa_id, komoditas_kode)
);

CREATE TABLE kalender_bencana (
    peristiwa_id    UUID        PRIMARY KEY REFERENCES kalender_peristiwa (id) ON DELETE CASCADE,
    jenis           VARCHAR(24) NOT NULL,
    keparahan       VARCHAR(16) NOT NULL,
    dampak_pasokan  TEXT        NOT NULL DEFAULT '',
    sumber_data     TEXT        NOT NULL DEFAULT '',
    CONSTRAINT chk_kalender_bencana_jenis CHECK (jenis IN ('BANJIR', 'BANJIR_BANDANG', 'LONGSOR', 'GEMPA', 'TSUNAMI',
        'KEKERINGAN', 'KARHUTLA', 'ERUPSI', 'LAINNYA')),
    CONSTRAINT chk_kalender_bencana_keparahan CHECK (keparahan IN ('RINGAN', 'SEDANG', 'BERAT', 'SANGAT_BERAT'))
);

CREATE TABLE kalender_bencana_fase (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    bencana_id        UUID        NOT NULL REFERENCES kalender_bencana (peristiwa_id) ON DELETE CASCADE,
    kabupaten_kode    VARCHAR(10) NOT NULL REFERENCES kabupaten (kode) ON DELETE RESTRICT,
    fase              VARCHAR(24) NOT NULL,
    mulai             DATE        NOT NULL,
    selesai           DATE        NULL,
    diketahui_pada    DATE        NOT NULL,
    regulasi_id       UUID        NULL REFERENCES kalender_regulasi (id) ON DELETE RESTRICT,
    perpanjangan_dari UUID        NULL REFERENCES kalender_bencana_fase (id) ON DELETE SET NULL,
    catatan           TEXT        NOT NULL DEFAULT '',
    versi             INTEGER     NOT NULL DEFAULT 1,
    dibuat_oleh       UUID        NULL REFERENCES pengguna (id) ON DELETE SET NULL,
    dibuat_pada       TIMESTAMPTZ NOT NULL DEFAULT now(),
    diperbarui_pada   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT chk_kalender_fase_nama CHECK (fase IN ('SIAGA', 'TANGGAP_DARURAT', 'TRANSISI_PEMULIHAN', 'REHAB_REKON',
        'SELESAI')),
    CONSTRAINT chk_kalender_fase_tanggal CHECK (selesai IS NULL OR selesai >= mulai),
    CONSTRAINT ex_kalender_fase_tumpang_tindih EXCLUDE USING gist (
        bencana_id WITH =, kabupaten_kode WITH =, daterange(mulai, selesai, '[]') WITH &&)
);

CREATE TABLE kalender_versi (
    id              SMALLINT    PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    versi           BIGINT      NOT NULL DEFAULT 1,
    diperbarui_pada TIMESTAMPTZ NOT NULL DEFAULT now()
);
INSERT INTO kalender_versi (id) VALUES (1);

CREATE FUNCTION kalender_isi_cakupan_kunci() RETURNS trigger LANGUAGE plpgsql AS $fn$
DECLARE sasaran UUID;
BEGIN
    IF TG_TABLE_NAME = 'kalender_peristiwa' THEN
        NEW.cakupan_kunci := CASE WHEN NEW.cakupan = 'PROVINSI' THEN 'PROVINSI' ELSE COALESCE(
            (SELECT string_agg(kabupaten_kode, ',' ORDER BY kabupaten_kode)
               FROM kalender_peristiwa_wilayah WHERE peristiwa_id = NEW.id), 'KABUPATEN:' || NEW.id) END;
        RETURN NEW;
    END IF;
    sasaran := CASE WHEN TG_OP = 'DELETE' THEN OLD.peristiwa_id ELSE NEW.peristiwa_id END;
    UPDATE kalender_peristiwa SET cakupan = cakupan WHERE id = sasaran;
    RETURN NULL;
END $fn$;

CREATE TRIGGER trg_kalender_peristiwa_cakupan BEFORE INSERT OR UPDATE ON kalender_peristiwa
    FOR EACH ROW EXECUTE FUNCTION kalender_isi_cakupan_kunci();
CREATE TRIGGER trg_kalender_wilayah_cakupan AFTER INSERT OR DELETE ON kalender_peristiwa_wilayah
    FOR EACH ROW EXECUTE FUNCTION kalender_isi_cakupan_kunci();

ALTER TABLE gangguan_jalan
    ADD COLUMN bencana_id UUID NULL REFERENCES kalender_bencana (peristiwa_id) ON DELETE SET NULL;
CREATE INDEX idx_gangguan_jalan_bencana ON gangguan_jalan (bencana_id) WHERE bencana_id IS NOT NULL;

ALTER TABLE ml_training_cycles
    ADD COLUMN kalender_versi BIGINT NULL,
    ADD COLUMN kalender_hash  VARCHAR(64) NULL;

COMMENT ON TABLE kalender_peristiwa IS 'Kalender Aceh: libur, tradisi, peringatan, bencana. Hanya status DISETUJUI yang dibaca model.';
COMMENT ON COLUMN kalender_peristiwa.diketahui_pada IS 'Tanggal informasi tersedia bagi publik; batas anti-kebocoran waktu bagi model.';
COMMENT ON COLUMN kalender_peristiwa.seri_kode IS 'Penghubung kejadian yang sama antar tahun, mis. MEUGANG_RAMADAN.';
COMMENT ON TABLE kalender_bencana_fase IS 'Fase bencana per kabupaten; perpanjangan adalah baris baru agar riwayat keputusan utuh.';
COMMENT ON COLUMN gangguan_jalan.bencana_id IS 'Bencana penyebab gangguan (kalender_bencana), bila ada.';
COMMENT ON COLUMN ml_training_cycles.kalender_versi IS 'Versi Kalender Aceh yang dipakai siklus; NULL bila sebelum migrasi 000152.';
COMMENT ON COLUMN ml_training_cycles.kalender_hash IS 'SHA-256 isi kalender yang dipakai siklus.';

-- Izin baru untuk basis data yang perannya sudah ada; basis data kosong mendapatkannya dari seed 03_auth_rbac.sql.
INSERT INTO permissions (nama, deskripsi, kelompok)
SELECT v.nama, v.deskripsi, 'Kalender Aceh'
  FROM (VALUES ('kalender.lihat', 'Melihat Kalender Aceh'),
               ('kalender.kelola', 'Menyusun dan mengajukan perubahan Kalender Aceh'),
               ('kalender.setujui', 'Menyetujui perubahan Kalender Aceh')) AS v (nama, deskripsi)
 WHERE EXISTS (SELECT 1 FROM roles)
ON CONFLICT (nama) DO NOTHING;

WITH baru AS (
    INSERT INTO role_permissions (role_kunci, permission_nama)
    SELECT r.kunci, p.nama
      FROM roles r JOIN permissions p ON p.nama LIKE 'kalender.%'
     WHERE (p.nama = 'kalender.lihat' AND r.kunci <> 'OPS_MAHASISWA')
        OR (p.nama = 'kalender.kelola' AND r.kunci IN ('MANAJER_DATA', 'MANAJER_PROGRAM', 'ADMIN_SISTEM'))
        OR (p.nama = 'kalender.setujui' AND r.kunci IN ('STRATEGIS_BPS', 'STRATEGIS_FMIPA', 'ADMIN_SISTEM'))
    ON CONFLICT (role_kunci, permission_nama) DO NOTHING
    RETURNING role_kunci
)
UPDATE roles SET versi = versi + 1, diperbarui_pada = now(), diperbarui_oleh = NULL
 WHERE kunci IN (SELECT role_kunci FROM baru);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE
           ON public.kalender_regulasi, public.kalender_peristiwa, public.kalender_peristiwa_wilayah,
              public.kalender_peristiwa_komoditas, public.kalender_bencana, public.kalender_bencana_fase,
              public.kalender_versi TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
-- Isi kalender hilang; ekspor lewat GET /v1/kalender/ekspor atau pg_dump sebelum menurunkan. btree_gist dibiarkan
-- karena bisa dipakai objek lain.
WITH dicabut AS (
    DELETE FROM role_permissions WHERE permission_nama LIKE 'kalender.%' RETURNING role_kunci
)
UPDATE roles SET versi = versi + 1, diperbarui_pada = now(), diperbarui_oleh = NULL
 WHERE kunci IN (SELECT role_kunci FROM dicabut);
DELETE FROM user_permissions WHERE permission_nama LIKE 'kalender.%';
DELETE FROM permissions WHERE nama LIKE 'kalender.%';
ALTER TABLE ml_training_cycles DROP COLUMN IF EXISTS kalender_hash, DROP COLUMN IF EXISTS kalender_versi;
DROP INDEX IF EXISTS idx_gangguan_jalan_bencana;
ALTER TABLE gangguan_jalan DROP COLUMN IF EXISTS bencana_id;
DROP TABLE IF EXISTS kalender_versi;
DROP TABLE IF EXISTS kalender_bencana_fase;
DROP TABLE IF EXISTS kalender_bencana;
DROP TABLE IF EXISTS kalender_peristiwa_komoditas;
DROP TABLE IF EXISTS kalender_peristiwa_wilayah;
DROP TABLE IF EXISTS kalender_peristiwa;
DROP TABLE IF EXISTS kalender_regulasi;
DROP FUNCTION IF EXISTS kalender_isi_cakupan_kunci();
-- +goose StatementEnd
