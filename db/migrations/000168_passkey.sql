-- Masuk web dengan passkey (sidik jari, wajah, atau PIN perangkat). Yang disimpan hanya kunci publik; sidik jari dan kunci
-- privat tidak pernah meninggalkan perangkat. passkey_tantangan menyimpan langkah awal pendaftaran atau masuk selama
-- beberapa menit, dipakai sekali (DELETE ... RETURNING), dan yang basi dibersihkan saat alur baru dimulai.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE passkey (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    pengguna_id UUID NOT NULL REFERENCES pengguna(id) ON DELETE CASCADE,
    kredensial_id TEXT NOT NULL UNIQUE,
    kunci JSONB NOT NULL,
    nama VARCHAR(60) NOT NULL,
    dibuat_pada TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    terakhir_dipakai TIMESTAMPTZ
);
CREATE INDEX idx_passkey_pengguna ON passkey (pengguna_id);

CREATE TABLE passkey_tantangan (
    hash VARCHAR(64) PRIMARY KEY,
    -- Kosong untuk masuk: akunnya baru diketahui dari jawaban perangkat.
    pengguna_id UUID REFERENCES pengguna(id) ON DELETE CASCADE,
    keadaan TEXT NOT NULL,
    kedaluwarsa TIMESTAMPTZ NOT NULL
);
CREATE INDEX idx_passkey_tantangan_kedaluwarsa ON passkey_tantangan (kedaluwarsa);
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP TABLE IF EXISTS passkey_tantangan;
DROP TABLE IF EXISTS passkey;
-- +goose StatementEnd
