-- Status run crawler yang akurat:
--   SKIPPED            = sengaja tidak diambil (robots.txt, anti-bot, kunci API belum diisi)
--   SKIPPED_DUPLICATE  = sudah diambil, isinya identik dengan data yang tersimpan
-- run_id dilebarkan karena nama tabel BPS terpanjang menghasilkan id > 80 karakter, sehingga barisnya hilang.
-- sumber_sha256 = hash respons sumber (deteksi duplikat); payload_sha256 tetap hash berkas Parquet.

-- +goose Up
-- +goose StatementBegin
ALTER TABLE public.crawl_runs
    ALTER COLUMN run_id TYPE VARCHAR(160),
    ADD COLUMN IF NOT EXISTS sumber_sha256 VARCHAR(64) NOT NULL DEFAULT '';
ALTER TABLE public.crawl_runs DROP CONSTRAINT IF EXISTS crawl_runs_status_check;
ALTER TABLE public.crawl_runs ADD CONSTRAINT crawl_runs_status_check
    CHECK (status IN ('FRESH', 'STALE_CARRIED_FORWARD', 'ERROR', 'SKIPPED', 'SKIPPED_DUPLICATE'));
CREATE INDEX IF NOT EXISTS idx_crawl_runs_sumber_sha
    ON public.crawl_runs (sumber, dataset, sumber_sha256)
    WHERE sumber_sha256 <> '';
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
-- run_id sengaja tidak dipersempit lagi: baris dengan id panjang akan gagal dikonversi.
UPDATE public.crawl_runs SET status = 'ERROR' WHERE status = 'SKIPPED';
UPDATE public.crawl_runs SET status = 'STALE_CARRIED_FORWARD' WHERE status = 'SKIPPED_DUPLICATE';
ALTER TABLE public.crawl_runs DROP CONSTRAINT IF EXISTS crawl_runs_status_check;
ALTER TABLE public.crawl_runs ADD CONSTRAINT crawl_runs_status_check
    CHECK (status IN ('FRESH', 'STALE_CARRIED_FORWARD', 'ERROR'));
DROP INDEX IF EXISTS public.idx_crawl_runs_sumber_sha;
ALTER TABLE public.crawl_runs DROP COLUMN IF EXISTS sumber_sha256;
-- +goose StatementEnd
