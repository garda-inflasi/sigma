-- +goose Up
-- +goose StatementBegin
-- Antrean kirim per HP. Diisi relay dari `outbox`, dikirim job `push_perangkat` di luar transaksi.
CREATE TABLE notifikasi_perangkat (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    event_id uuid NOT NULL,
    -- Token yang dihapus (keluar, sesi dicabut, dipakai akun lain) membawa antreannya.
    perangkat_push_id uuid NOT NULL REFERENCES perangkat_push (id) ON DELETE CASCADE,
    jenis varchar(32) NOT NULL
        CHECK (jenis IN ('TUGAS_BARU', 'TUGAS_TENGGAT', 'HARGA_DITOLAK', 'HARGA_KONFLIK', 'KODE_ETIK_BARU')),
    rujukan text[] NOT NULL CHECK (cardinality(rujukan) > 0),
    status varchar(16) NOT NULL DEFAULT 'MENUNGGU'
        CHECK (status IN ('MENUNGGU', 'TERKIRIM', 'DICATAT', 'GAGAL', 'DIBATALKAN')),
    percobaan integer NOT NULL DEFAULT 0 CHECK (percobaan >= 0),
    jadwal_berikut timestamptz NOT NULL DEFAULT now(),
    galat varchar(500),
    dibuat_pada timestamptz NOT NULL DEFAULT now(),
    dikirim_pada timestamptz,
    UNIQUE (event_id, perangkat_push_id)
);
CREATE INDEX idx_notifikasi_perangkat_tempo ON notifikasi_perangkat (jadwal_berikut, id) WHERE status = 'MENUNGGU';
CREATE INDEX idx_notifikasi_perangkat_push ON notifikasi_perangkat (perangkat_push_id);
CREATE INDEX idx_notifikasi_perangkat_lama ON notifikasi_perangkat (dibuat_pada) WHERE status <> 'MENUNGGU';
COMMENT ON COLUMN notifikasi_perangkat.event_id IS 'outbox.event_id; juga `data.kunci` di pesan, sama untuk setiap percobaan.';
COMMENT ON COLUMN notifikasi_perangkat.rujukan IS 'ID tugas, entri harga, atau versi kode etik.';

-- Pengingat tenggat mencari tugas terbuka menurut waktu, bukan menurut petugas.
CREATE INDEX idx_tugas_lapangan_tenggat_aktif ON tugas_lapangan (tenggat) WHERE status <> 'SELESAI';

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
DROP INDEX idx_tugas_lapangan_tenggat_aktif;
DROP TABLE notifikasi_perangkat;
-- +goose StatementEnd
