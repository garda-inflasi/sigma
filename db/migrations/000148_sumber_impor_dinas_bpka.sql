-- +goose Up
-- +goose StatementBegin

-- "Impor data resmi" (`POST /v1/impor-data/{jenis}`) also takes figures from two Aceh offices:
--
-- * DINAS : Dinas Pangan / Distanbun Aceh (food balance);
-- * BPKA  : Badan Pengelolaan Keuangan Aceh (fiscal space).
--
-- Both fit `sumber VARCHAR(10)`. `neraca_wilayah.sumber` has no CHECK and needs nothing. `DEMO` stays allowed for
-- the seeder; the import itself never writes it.
ALTER TABLE inflasi_bulanan DROP CONSTRAINT IF EXISTS chk_inflasi_bulanan_sumber;
ALTER TABLE inflasi_bulanan ADD CONSTRAINT chk_inflasi_bulanan_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DINAS', 'BPKA', 'DEMO'));

ALTER TABLE andil_inflasi DROP CONSTRAINT IF EXISTS chk_andil_inflasi_sumber;
ALTER TABLE andil_inflasi ADD CONSTRAINT chk_andil_inflasi_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DINAS', 'BPKA', 'DEMO'));

ALTER TABLE neraca_pangan DROP CONSTRAINT IF EXISTS chk_neraca_pangan_sumber;
ALTER TABLE neraca_pangan ADD CONSTRAINT chk_neraca_pangan_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DINAS', 'BPKA', 'DEMO'));

ALTER TABLE ruang_fiskal DROP CONSTRAINT IF EXISTS chk_ruang_fiskal_sumber;
ALTER TABLE ruang_fiskal ADD CONSTRAINT chk_ruang_fiskal_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DINAS', 'BPKA', 'DEMO'));
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin

-- Rows from the two offices cannot satisfy the narrower CHECK; they are not rewritten under another name, so the
-- rollback stops and says which table still holds them.
DO $$
DECLARE
    t TEXT;
    ada BOOLEAN;
BEGIN
    FOREACH t IN ARRAY ARRAY['inflasi_bulanan', 'andil_inflasi', 'neraca_pangan', 'ruang_fiskal'] LOOP
        EXECUTE format('SELECT EXISTS (SELECT 1 FROM %I WHERE sumber IN (''DINAS'', ''BPKA''))', t) INTO ada;
        IF ada THEN
            RAISE EXCEPTION 'Tabel % masih memuat baris bersumber DINAS/BPKA; hapus atau ubah dulu sebelum rollback 000148', t;
        END IF;
    END LOOP;
END $$;

ALTER TABLE inflasi_bulanan DROP CONSTRAINT IF EXISTS chk_inflasi_bulanan_sumber;
ALTER TABLE inflasi_bulanan ADD CONSTRAINT chk_inflasi_bulanan_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DEMO'));

ALTER TABLE andil_inflasi DROP CONSTRAINT IF EXISTS chk_andil_inflasi_sumber;
ALTER TABLE andil_inflasi ADD CONSTRAINT chk_andil_inflasi_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DEMO'));

ALTER TABLE neraca_pangan DROP CONSTRAINT IF EXISTS chk_neraca_pangan_sumber;
ALTER TABLE neraca_pangan ADD CONSTRAINT chk_neraca_pangan_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DEMO'));

ALTER TABLE ruang_fiskal DROP CONSTRAINT IF EXISTS chk_ruang_fiskal_sumber;
ALTER TABLE ruang_fiskal ADD CONSTRAINT chk_ruang_fiskal_sumber
    CHECK (sumber IN ('BPS', 'BI', 'DJPB', 'BAPANAS', 'DEMO'));
-- +goose StatementEnd
