-- Superadmin (ADMIN_SISTEM) boleh memublikasikan entri harga yang ia validasi sendiri. Peran lain tetap dua orang berbeda.
-- CHECK 000128 tidak bisa membaca peran, jadi bagian "penerbit bukan validator" pindah ke trigger. CHECK yang tersisa tetap
-- melarang siapa pun, termasuk superadmin, menerbitkan harga yang ia catat sendiri.

-- +goose Up
-- +goose StatementBegin
ALTER TABLE entri_harga DROP CONSTRAINT IF EXISTS chk_entri_harga_pemisahan_penerbit;
ALTER TABLE entri_harga ADD CONSTRAINT chk_entri_harga_pemisahan_penerbit
    CHECK (dipublikasi_oleh IS NULL OR dipublikasi_oleh IS DISTINCT FROM petugas_id) NOT VALID;

CREATE FUNCTION garda_entri_harga_penerbit() RETURNS trigger
    LANGUAGE plpgsql SET search_path = public, pg_temp AS $fn$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pengguna WHERE id = NEW.dipublikasi_oleh AND peran = 'ADMIN_SISTEM') THEN
        RAISE EXCEPTION 'penerbit entri harga % adalah validatornya', NEW.id
            USING ERRCODE = 'check_violation', CONSTRAINT = 'trg_entri_harga_penerbit';
    END IF;
    RETURN NEW;
END
$fn$;

CREATE TRIGGER trg_entri_harga_penerbit
    BEFORE INSERT OR UPDATE OF dipublikasi_oleh, divalidasi_oleh ON entri_harga
    FOR EACH ROW WHEN (NEW.dipublikasi_oleh IS NOT NULL AND NEW.dipublikasi_oleh = NEW.divalidasi_oleh)
    EXECUTE FUNCTION garda_entri_harga_penerbit();
-- +goose StatementEnd

-- +goose Down
-- Entri yang sudah divalidasi dan diterbitkan superadmin yang sama tetap ada (NOT VALID), tetapi tidak bisa diubah lagi.
-- +goose StatementBegin
DROP TRIGGER IF EXISTS trg_entri_harga_penerbit ON entri_harga;
DROP FUNCTION IF EXISTS garda_entri_harga_penerbit();
ALTER TABLE entri_harga DROP CONSTRAINT IF EXISTS chk_entri_harga_pemisahan_penerbit;
ALTER TABLE entri_harga ADD CONSTRAINT chk_entri_harga_pemisahan_penerbit
    CHECK (
        dipublikasi_oleh IS NULL
        OR (dipublikasi_oleh IS DISTINCT FROM petugas_id AND dipublikasi_oleh IS DISTINCT FROM divalidasi_oleh)
    ) NOT VALID;
-- +goose StatementEnd
