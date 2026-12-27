-- Jenis klien pemilik sesi. Sesi aplikasi mobile berumur 30 hari dan hanya bisa diperpanjang lewat api-mobile;
-- sesi web tetap 24 jam dan hanya lewat api. Sesi yang sudah ada semuanya milik web.

-- +goose Up
-- +goose StatementBegin
ALTER TABLE refresh_tokens
    ADD COLUMN IF NOT EXISTS klien VARCHAR(8) NOT NULL DEFAULT 'WEB'
        CONSTRAINT refresh_tokens_klien_check CHECK (klien IN ('WEB', 'MOBILE'));
-- +goose StatementEnd

-- +goose Down
-- Tanpa kolom ini sesi mobile akan dianggap sesi web, jadi dicabut lebih dulu.
-- +goose StatementBegin
UPDATE refresh_tokens SET revoked_at = NOW() WHERE klien = 'MOBILE' AND revoked_at IS NULL;
ALTER TABLE refresh_tokens DROP COLUMN IF EXISTS klien;
-- +goose StatementEnd
