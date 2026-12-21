-- Skema EWS lengkap (docs/skema-ews.md). Tabel yang sudah ada dipakai terus; hanya yang kurang yang ditambah:
--   ews_alert.nilai_ambang     ambang yang terlampaui saat alert ditulis (ambang aturan bisa berubah kemudian)
--   ews_alert.sumber_data      asal pengukuran (harga, proyeksi, cuaca, jalan, stok, pipeline ML)
--   ews_alert.meta             rincian pengukuran (nilai pembanding, tanggal, ruas jalan, model)
--   ews_alert.diperbarui_pada  dijaga trigger, siapa pun penulisnya
--   ews_alert.penutupan        cara alert SELESAI ditutup: ditangani (SELESAI) atau diabaikan (DIABAIKAN)
--   ews_riwayat                append-only: jejak status tidak bisa diubah atau dihapus sendiri-sendiri
-- Ditambah tiga aturan awal untuk metrik baru; nilainya diubah lewat halaman Peringatan Dini.

-- +goose Up
-- +goose StatementBegin
ALTER TABLE ews_alert
    ADD COLUMN IF NOT EXISTS nilai_ambang double precision,
    ADD COLUMN IF NOT EXISTS sumber_data varchar(20),
    ADD COLUMN IF NOT EXISTS meta jsonb NOT NULL DEFAULT '{}'::jsonb,
    ADD COLUMN IF NOT EXISTS diperbarui_pada timestamptz NOT NULL DEFAULT now(),
    ADD COLUMN IF NOT EXISTS penutupan varchar(12);

UPDATE ews_alert SET diperbarui_pada = GREATEST(dibuat_pada, diakui_pada, dieskalasi_pada, selesai_pada);
UPDATE ews_alert SET sumber_data = CASE
    WHEN sumber = 'Pipeline ML' THEN 'ML'
    WHEN jenis = 'LONJAKAN_HARGA' THEN 'HARGA'
    WHEN jenis = 'KELANGKAAN_STOK' THEN 'STOK'
    WHEN jenis = 'ANOMALI_CUACA' THEN 'BMKG'
END WHERE sumber_data IS NULL;

ALTER TABLE ews_alert
    ADD CONSTRAINT chk_ews_alert_sumber_data CHECK (sumber_data IS NULL OR sumber_data IN
        ('HARGA', 'PREDIKSI', 'BMKG', 'OPEN_METEO', 'GANGGUAN_JALAN', 'STOK', 'ENTRI', 'ML')),
    ADD CONSTRAINT chk_ews_alert_penutupan CHECK (penutupan IS NULL OR
        (penutupan IN ('SELESAI', 'DIABAIKAN') AND status = 'SELESAI')),
    ADD CONSTRAINT chk_ews_alert_meta CHECK (jsonb_typeof(meta) = 'object');
-- +goose StatementEnd

-- +goose StatementBegin
CREATE OR REPLACE FUNCTION ews_alert_sentuh() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.diperbarui_pada := now();
    RETURN NEW;
END $$;
CREATE TRIGGER trg_ews_alert_sentuh BEFORE UPDATE ON ews_alert
    FOR EACH ROW EXECUTE FUNCTION ews_alert_sentuh();
-- +goose StatementEnd

-- +goose StatementBegin
-- Dua perubahan tetap diizinkan karena datang dari kunci asing, bukan dari penyuntingan jejak: pelaku yang akunnya
-- dihapus menjadi NULL, dan jejak ikut terhapus bila alertnya sendiri dihapus.
CREATE OR REPLACE FUNCTION ews_riwayat_tolak_perubahan() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF NOT EXISTS (SELECT 1 FROM ews_alert WHERE id = OLD.alert_id) THEN
            RETURN OLD;
        END IF;
    ELSIF NEW.oleh IS NULL AND (to_jsonb(NEW) - 'oleh') = (to_jsonb(OLD) - 'oleh') THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'ews_riwayat bersifat append-only (% ditolak)', TG_OP USING ERRCODE = 'restrict_violation';
END $$;
CREATE TRIGGER trg_ews_riwayat_append_only BEFORE UPDATE OR DELETE ON ews_riwayat
    FOR EACH ROW EXECUTE FUNCTION ews_riwayat_tolak_perubahan();
-- +goose StatementEnd

-- +goose StatementBegin
INSERT INTO aturan_ews (kode, komoditas_kode, kabupaten_kode, jenis, ambang_waspada, ambang_siaga, ambang_kritis,
                        jendela_hari, cooldown_jam, keterangan, aktif) VALUES
    ('ATR-DP', NULL, NULL, 'DEVIASI_PREDIKSI', 10, 20, 30, 7, 24,
     'Selisih harga aktual terhadap proyeksi model untuk tanggal yang sama. Ambang awal, harus dikalibrasi bersama BI/BPS.', TRUE),
    ('ATR-GL', NULL, NULL, 'GANGGUAN_LOGISTIK', 1, 2, 4, 1, 24,
     'Poin gangguan jalan aktif per kabupaten: ruas terhambat 1, ruas tertutup total 2. Ambang awal, harus dikalibrasi bersama Dishub/BPBA.', TRUE),
    ('ATR-AD', NULL, NULL, 'ANOMALI_DATA', 10, 25, 40, 7, 24,
     'Bagian entri harga yang mencurigakan atau ditolak dalam jendela (minimal 10 entri). Ambang awal.', TRUE)
ON CONFLICT (kode) DO NOTHING;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DELETE FROM aturan_ews WHERE kode IN ('ATR-DP', 'ATR-GL', 'ATR-AD') AND versi = 1;
DROP TRIGGER IF EXISTS trg_ews_riwayat_append_only ON ews_riwayat;
DROP FUNCTION IF EXISTS ews_riwayat_tolak_perubahan();
DROP TRIGGER IF EXISTS trg_ews_alert_sentuh ON ews_alert;
DROP FUNCTION IF EXISTS ews_alert_sentuh();
ALTER TABLE ews_alert
    DROP CONSTRAINT IF EXISTS chk_ews_alert_meta,
    DROP CONSTRAINT IF EXISTS chk_ews_alert_penutupan,
    DROP CONSTRAINT IF EXISTS chk_ews_alert_sumber_data,
    DROP COLUMN IF EXISTS penutupan,
    DROP COLUMN IF EXISTS diperbarui_pada,
    DROP COLUMN IF EXISTS meta,
    DROP COLUMN IF EXISTS sumber_data,
    DROP COLUMN IF EXISTS nilai_ambang;
-- +goose StatementEnd
