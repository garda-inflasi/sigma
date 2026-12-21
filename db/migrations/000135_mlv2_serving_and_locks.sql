-- ML v2 & S3 Parquet crawler metadata, distributed worker locks, and PostgreSQL hot-serving tables.
-- Replaces MongoDB (dataunseen/datasafe) so the entire stack runs on PostgreSQL + Redis + S3/MinIO.

-- +goose Up
-- +goose StatementBegin
CREATE TABLE IF NOT EXISTS crawl_runs (
    run_id               VARCHAR(80) PRIMARY KEY,
    crawler              VARCHAR(64) NOT NULL,
    sumber               VARCHAR(32) NOT NULL,
    dataset              VARCHAR(80) NOT NULL,
    crawl_date           DATE NOT NULL,
    mulai                TIMESTAMPTZ NOT NULL,
    selesai              TIMESTAMPTZ NULL,
    status               VARCHAR(32) NOT NULL CHECK (status IN ('FRESH', 'STALE_CARRIED_FORWARD', 'ERROR')),
    jumlah_baru          INTEGER NOT NULL DEFAULT 0 CHECK (jumlah_baru >= 0),
    jumlah_diteruskan    INTEGER NOT NULL DEFAULT 0 CHECK (jumlah_diteruskan >= 0),
    last_available_date  DATE NULL,
    s3_prefix            TEXT NOT NULL DEFAULT '',
    schema_version       VARCHAR(24) NOT NULL DEFAULT 'v1',
    payload_sha256       CHAR(64) NOT NULL DEFAULT '',
    pesan                TEXT NOT NULL DEFAULT '',
    pemicu               VARCHAR(24) NOT NULL CHECK (pemicu IN ('JADWAL', 'MANUAL', 'BACKFILL')),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_crawl_runs_freshness
    ON crawl_runs (sumber, dataset, crawl_date DESC, selesai DESC);
CREATE INDEX IF NOT EXISTS idx_crawl_runs_status
    ON crawl_runs (status, pemicu, crawl_date DESC);

CREATE TABLE IF NOT EXISTS ml_worker_locks (
    lock_name       VARCHAR(64) PRIMARY KEY,
    owner_id        VARCHAR(120) NOT NULL,
    fencing_token   BIGINT NOT NULL DEFAULT 1,
    acquired_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    kedaluwarsa     TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS ml_training_cycles (
    cycle_id            VARCHAR(40) PRIMARY KEY,
    cycle_timestamp     TIMESTAMPTZ NOT NULL,
    data_cutoff         DATE NOT NULL,
    duration_ms         BIGINT NULL CHECK (duration_ms IS NULL OR duration_ms >= 0),
    status              VARCHAR(24) NOT NULL CHECK (status IN ('BERJALAN', 'BERHASIL', 'SEBAGIAN', 'GAGAL')),
    pesan               TEXT NOT NULL DEFAULT '',
    versi_kode          VARCHAR(64) NOT NULL DEFAULT '',
    target_inflasi      VARCHAR(32) NULL CHECK (target_inflasi IS NULL OR target_inflasi IN ('RESMI_BPS', 'INDEKS_PANGAN')),
    jumlah              JSONB NOT NULL DEFAULT '{}'::jsonb,
    source_freshness    JSONB NOT NULL DEFAULT '[]'::jsonb,
    model_metrics       JSONB NOT NULL DEFAULT '{}'::jsonb,
    s3_serving_prefix   TEXT NOT NULL DEFAULT '',
    manifest_uri        TEXT NOT NULL DEFAULT '',
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_ml_training_cycles_latest
    ON ml_training_cycles (status, cycle_timestamp DESC);

CREATE TABLE IF NOT EXISTS ml_inflasi_signals (
    id                  BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    cycle_id            VARCHAR(40) NOT NULL REFERENCES ml_training_cycles(cycle_id) ON DELETE CASCADE,
    cycle_timestamp     TIMESTAMPTZ NOT NULL,
    wilayah_kode        VARCHAR(16) NOT NULL,
    periode             DATE NOT NULL,
    target              VARCHAR(32) NOT NULL CHECK (target IN ('RESMI_BPS', 'INDEKS_PANGAN')),
    kelas               VARCHAR(24) NULL,
    probabilitas        DOUBLE PRECISION NOT NULL,
    skor_tekanan        DOUBLE PRECISION NULL,
    siklus              VARCHAR(24) NULL,
    layak               BOOLEAN NOT NULL DEFAULT false,
    alasan              TEXT NOT NULL DEFAULT '',
    proyeksi            JSONB NULL,
    aktual              JSONB NULL,
    penyumbang          JSONB NOT NULL DEFAULT '[]'::jsonb,
    kalibrasi           JSONB NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (cycle_id, wilayah_kode)
);

CREATE INDEX IF NOT EXISTS idx_ml_inflasi_signals_lookup
    ON ml_inflasi_signals (wilayah_kode, cycle_timestamp DESC);

CREATE TABLE IF NOT EXISTS ml_xai_explanations (
    id                  BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    cycle_id            VARCHAR(40) NOT NULL REFERENCES ml_training_cycles(cycle_id) ON DELETE CASCADE,
    cycle_timestamp     TIMESTAMPTZ NOT NULL,
    target              VARCHAR(24) NOT NULL CHECK (target IN ('forecast', 'inflasi')),
    komoditas_kode      VARCHAR(32) NOT NULL DEFAULT '',
    wilayah_kode        VARCHAR(16) NOT NULL,
    metode              VARCHAR(24) NOT NULL CHECK (metode IN ('shap', 'dekomposisi')),
    satuan_kontribusi   VARCHAR(40) NOT NULL CHECK (satuan_kontribusi IN ('poin_persen_harga', 'poin_persen_probabilitas')),
    faktor              JSONB NOT NULL DEFAULT '[]'::jsonb,
    narasi              TEXT NOT NULL DEFAULT '',
    probabilitas        DOUBLE PRECISION NULL,
    probabilitas_dasar  DOUBLE PRECISION NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (cycle_id, target, komoditas_kode, wilayah_kode)
);

CREATE INDEX IF NOT EXISTS idx_ml_xai_explanations_lookup
    ON ml_xai_explanations (target, wilayah_kode, komoditas_kode, cycle_timestamp DESC);

CREATE TABLE IF NOT EXISTS ml_ews_signals (
    id              BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    cycle_id        VARCHAR(40) NOT NULL REFERENCES ml_training_cycles(cycle_id) ON DELETE CASCADE,
    cycle_timestamp TIMESTAMPTZ NOT NULL,
    sinyal_kunci    VARCHAR(160) NOT NULL,
    severity        VARCHAR(16) NOT NULL CHECK (severity IN ('KRITIS', 'SIAGA', 'WASPADA', 'INFO')),
    jenis           VARCHAR(32) NOT NULL CHECK (jenis IN ('ANOMALI_HARGA', 'PROYEKSI_LONJAKAN', 'TEKANAN_INFLASI', 'SUMBER_DATA')),
    komoditas_kode  VARCHAR(32) NULL,
    kabupaten_kode  VARCHAR(16) NULL,
    nilai           DOUBLE PRECISION NULL,
    ambang          DOUBLE PRECISION NULL,
    metode          VARCHAR(64) NOT NULL DEFAULT '',
    judul           TEXT NOT NULL,
    pesan           TEXT NOT NULL DEFAULT '',
    aktif           BOOLEAN NOT NULL DEFAULT true,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (cycle_id, sinyal_kunci)
);

CREATE INDEX IF NOT EXISTS idx_ml_ews_signals_active
    ON ml_ews_signals (aktif, severity, cycle_timestamp DESC);
CREATE INDEX IF NOT EXISTS idx_ml_ews_signals_key
    ON ml_ews_signals (sinyal_kunci, cycle_timestamp DESC);

CREATE TABLE IF NOT EXISTS ml_macro_indicators (
    id                  BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    cycle_id            VARCHAR(40) NOT NULL REFERENCES ml_training_cycles(cycle_id) ON DELETE CASCADE,
    cycle_timestamp     TIMESTAMPTZ NOT NULL,
    domain              VARCHAR(32) NOT NULL,
    indikator           VARCHAR(120) NOT NULL,
    wilayah_kode        VARCHAR(16) NOT NULL,
    periode             DATE NOT NULL,
    nilai               DOUBLE PRECISION NULL,
    satuan              VARCHAR(32) NOT NULL DEFAULT '',
    perubahan           DOUBLE PRECISION NULL,
    sumber              VARCHAR(32) NOT NULL,
    is_carried_forward  BOOLEAN NOT NULL DEFAULT false,
    last_available_date DATE NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_ml_macro_indicators_lookup
    ON ml_macro_indicators (domain, wilayah_kode, periode DESC, cycle_timestamp DESC);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'garda_aplikasi') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON
            public.crawl_runs,
            public.ml_worker_locks,
            public.ml_training_cycles,
            public.ml_inflasi_signals,
            public.ml_xai_explanations,
            public.ml_ews_signals,
            public.ml_macro_indicators
        TO garda_aplikasi;
        GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO garda_aplikasi;
    END IF;
END $$;
-- +goose StatementEnd

-- +goose Down
-- +goose StatementBegin
DROP TABLE IF EXISTS ml_macro_indicators;
DROP TABLE IF EXISTS ml_ews_signals;
DROP TABLE IF EXISTS ml_xai_explanations;
DROP TABLE IF EXISTS ml_inflasi_signals;
DROP TABLE IF EXISTS ml_training_cycles;
DROP TABLE IF EXISTS ml_worker_locks;
DROP TABLE IF EXISTS crawl_runs;
-- +goose StatementEnd
