-- +goose Up
-- Transactional outbox table for at-least-once cross-module event delivery
-- (e.g. `EwsAlertTriggered` -> `intervensi` & `siklus`) with retry backoff and dead-letter tracking.
CREATE TABLE IF NOT EXISTS outbox (
    id             BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    event_id       UUID NOT NULL,
    event_type     VARCHAR(64) NOT NULL,
    aggregate_type VARCHAR(64) NOT NULL,
    aggregate_id   VARCHAR(128) NOT NULL,
    payload        JSONB NOT NULL,
    status         VARCHAR(16) NOT NULL DEFAULT 'PENDING',
    attempts       INTEGER NOT NULL DEFAULT 0,
    max_attempts   INTEGER NOT NULL DEFAULT 5,
    next_retry_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_error     TEXT,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    processed_at   TIMESTAMPTZ,
    CONSTRAINT uq_outbox_event_id UNIQUE (event_id),
    CONSTRAINT chk_outbox_status CHECK (status IN ('PENDING', 'PROCESSED', 'DEAD_LETTER')),
    CONSTRAINT chk_outbox_attempts CHECK (attempts >= 0 AND max_attempts >= 1)
);

CREATE INDEX IF NOT EXISTS idx_outbox_pending
    ON outbox (next_retry_at, id)
    WHERE status = 'PENDING';

CREATE TABLE IF NOT EXISTS outbox_consumer_dedup (
    event_id   UUID NOT NULL,
    consumer   VARCHAR(64) NOT NULL,
    handled_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (event_id, consumer)
);

-- +goose Down
DROP TABLE IF EXISTS outbox_consumer_dedup;
DROP TABLE IF EXISTS outbox;
