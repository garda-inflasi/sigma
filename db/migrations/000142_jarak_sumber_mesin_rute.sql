-- +goose Up
-- Jarak antarwilayah kini juga dapat berasal dari mesin rute Valhalla, atau dari gabungan jalan dan kapal.
ALTER TABLE jarak_antar_wilayah DROP CONSTRAINT IF EXISTS chk_jarak_antar_wilayah_sumber;
ALTER TABLE jarak_antar_wilayah ADD CONSTRAINT chk_jarak_antar_wilayah_sumber
    CHECK (sumber IN ('ESTIMASI', 'OSRM', 'VALHALLA', 'MULTIMODA'));

-- +goose Down
DELETE FROM jarak_antar_wilayah WHERE sumber IN ('VALHALLA', 'MULTIMODA');
ALTER TABLE jarak_antar_wilayah DROP CONSTRAINT IF EXISTS chk_jarak_antar_wilayah_sumber;
ALTER TABLE jarak_antar_wilayah ADD CONSTRAINT chk_jarak_antar_wilayah_sumber
    CHECK (sumber IN ('ESTIMASI', 'OSRM'));
