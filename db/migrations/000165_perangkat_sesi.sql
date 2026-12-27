-- +goose Up
-- +goose StatementBegin
-- Perangkat di balik sebuah sesi. Nilainya ikut dipindah setiap token diputar; kota dicari sekali, saat sesi dibuat.
ALTER TABLE refresh_tokens
    ADD COLUMN perangkat_id uuid,
    ADD COLUMN perangkat_nama varchar(100),
    ADD COLUMN platform varchar(8) CHECK (platform IN ('android', 'ios')),
    ADD COLUMN versi_app varchar(32),
    ADD COLUMN kota varchar(100);

-- Token push milik satu sesi di satu HP.
CREATE TABLE perangkat_push (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    pengguna_id uuid NOT NULL REFERENCES pengguna (id) ON DELETE CASCADE,
    sesi_id uuid NOT NULL,
    perangkat_id uuid NOT NULL,
    platform varchar(8) NOT NULL CHECK (platform IN ('android', 'ios')),
    token varchar(2048) NOT NULL UNIQUE CHECK (btrim(token) <> ''),
    -- Jenis notifikasi yang diminta; kosong berarti semua.
    topik text[] NOT NULL DEFAULT '{}',
    dibuat_pada timestamptz NOT NULL DEFAULT now(),
    diperbarui_pada timestamptz NOT NULL DEFAULT now(),
    UNIQUE (pengguna_id, perangkat_id)
);
CREATE INDEX idx_perangkat_push_sesi ON perangkat_push (sesi_id);
CREATE INDEX idx_perangkat_push_perangkat ON perangkat_push (perangkat_id);
COMMENT ON COLUMN perangkat_push.sesi_id IS 'refresh_tokens.family_id; barisnya dihapus begitu sesi itu dicabut.';

-- Sesi dicabut di banyak tempat (keluar, admin, reset sandi, impersonasi). Trigger ini berlaku untuk semuanya, di
-- transaksi yang sama. Token yang hanya diputar juga mengisi rotated_at, jadi tidak ikut.
CREATE FUNCTION fn_hapus_push_sesi_dicabut() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM perangkat_push WHERE sesi_id = NEW.family_id;
    RETURN NULL;
END
$$;
CREATE TRIGGER trg_hapus_push_sesi_dicabut
    AFTER UPDATE OF revoked_at ON refresh_tokens
    FOR EACH ROW
    WHEN (OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL AND NEW.rotated_at IS NULL)
    EXECUTE FUNCTION fn_hapus_push_sesi_dicabut();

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
DROP TRIGGER trg_hapus_push_sesi_dicabut ON refresh_tokens;
DROP FUNCTION fn_hapus_push_sesi_dicabut();
DROP TABLE perangkat_push;
ALTER TABLE refresh_tokens
    DROP COLUMN kota,
    DROP COLUMN versi_app,
    DROP COLUMN platform,
    DROP COLUMN perangkat_nama,
    DROP COLUMN perangkat_id;
-- +goose StatementEnd
