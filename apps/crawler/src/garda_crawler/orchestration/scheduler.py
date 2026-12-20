"""Daily (06:00 WIB) & hourly field-sync worker scheduler + healthcheck heartbeat."""

import logging
import os
import threading
import urllib.request
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from pymongo import MongoClient
from pymongo.database import Database

from garda_crawler.adapters.field_entries import sync_field_entries
from garda_crawler.adapters.registry import DEFAULT_ACTIVE_SOURCES
from garda_crawler.config.settings import CrawlerSettings
from garda_crawler.domain.enums import TriggerType
from garda_crawler.orchestration.control_server import (
    CrawlerControlState,
    notify_ml_pipeline,
    start_control_server_background,
)
from garda_crawler.orchestration.orchestrator import CrawlOrchestrator
from garda_crawler.storage.bronze_store import BronzeOnlyRepository, BronzeStore
from garda_crawler.storage.crawl_log_repository import PostgresCrawlLogRepository
from garda_crawler.storage.lock_manager import MongoLeaseLock, default_lock_owner
from garda_crawler.storage.run_ledger import SCHEDULE_COLLECTION, RunLedger
from garda_crawler.storage.unseen_repository import UnseenRepository
from garda_crawler.domain.entities import RawBronzeCapture
from garda_crawler.transport.postgres_reader import PostgresFieldReader
from garda_crawler.transport.time_utils import WIB_TZ, to_wib_date, utc_now

logger = logging.getLogger(__name__)

DAILY_RUN_HOUR_WIB = 6
HEARTBEAT_INTERVAL_SECONDS = 30
HEARTBEAT_MAX_AGE_SECONDS = 900


def write_heartbeat(path: str | Path, moment: datetime | None = None) -> None:
    """Persist ISO UTC timestamp for container HEALTHCHECK probing."""
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text((moment or utc_now()).isoformat(), encoding="utf-8")


def is_heartbeat_healthy(
    path: str | Path,
    max_age_seconds: int = HEARTBEAT_MAX_AGE_SECONDS,
    now_utc: datetime | None = None,
) -> bool:
    """Return True if the worker heartbeat file exists and is within the freshness window."""
    target = Path(path)
    if not target.exists():
        return False
    try:
        raw = target.read_text(encoding="utf-8").strip()
        recorded = datetime.fromisoformat(raw)
        if recorded.tzinfo is None:
            recorded = recorded.replace(tzinfo=UTC)
        age = ((now_utc or utc_now()) - recorded.astimezone(UTC)).total_seconds()
        return 0 <= age <= max_age_seconds or age < 0
    except ValueError:
        return False


def run_if_due(
    db: Database,
    slot_name: str,
    slot_key: str,
    task_fn: Callable[[], Any],
    owner_id: str | None = None,
) -> bool:
    """Execute `task_fn` atomically under distributed lock if `slot_key` has not yet completed."""
    ledger = RunLedger(db)
    if ledger.get_schedule_slot(slot_name) == slot_key:
        return False

    owner = owner_id or default_lock_owner()
    with MongoLeaseLock(db, f"jadwal:{slot_name}", owner=owner) as lock:
        if not lock.acquired:
            return False
        if ledger.get_schedule_slot(slot_name) == slot_key:
            return False
        task_fn()
        ledger.mark_schedule_slot(slot_name, slot_key, utc_now())
        return True


def _run_daily_cycle(settings: CrawlerSettings, db: Database | None) -> None:
    repo = BronzeOnlyRepository() if (settings.bronze_only or db is None) else UnseenRepository(db)
    orchestrator = CrawlOrchestrator(settings, repo)
    orchestrator.run_sources(DEFAULT_ACTIVE_SOURCES, trigger=TriggerType.SCHEDULED, now_utc=utc_now())
    if settings.bronze_only:
        notify_ml_pipeline()


def _run_field_sync_cycle(settings: CrawlerSettings, db: Database | None) -> None:
    if settings.bronze_only or db is None:
        if not settings.postgres_url:
            return
        now = utc_now()
        with PostgresFieldReader(settings.postgres_url) as reader:
            index = reader.fetch_index()
            entries = reader.fetch_rows_by_ids([row["id"] for row in index])
        if not entries:
            return
        logs = PostgresCrawlLogRepository(settings.postgres_url)
        store = BronzeStore(
            local_dir=settings.bronze_dir,
            minio_endpoint=settings.minio_endpoint,
            minio_access_key=settings.minio_access_key,
            minio_secret_key=settings.minio_secret_key,
            minio_bucket=settings.minio_bucket_raw,
            minio_secure=settings.minio_secure,
            crawl_logs=logs,
        )
        store.persist_capture(
            RawBronzeCapture(
                source_code="LAPANGAN",
                dataset_name="entri_harga",
                endpoint="postgres://entri_harga",
                params={"sumber": "LAPANGAN"},
                payload={"records": entries},
                capture_date=to_wib_date(now),
            ),
            to_wib_date(now),
        )
        return

    repo = UnseenRepository(db)
    repo.ensure_indexes()
    reader = PostgresFieldReader(settings.postgres_url) if settings.postgres_url else None
    sync_field_entries(reader, repo, utc_now(), TriggerType.SCHEDULED)


class CrawlerWorker:
    """Long-running background scheduler with embedded HTTP control plane."""

    def __init__(
        self,
        settings: CrawlerSettings,
        *,
        db: Database | None = None,
    ) -> None:
        self._settings = settings
        self._mongo_client: MongoClient[Any] | None = None
        if db is None and not settings.bronze_only and settings.mongo_uri:
            self._mongo_client = MongoClient(settings.mongo_uri, tz_aware=True)
            self._db: Database | None = self._mongo_client[settings.mongo_db_unseen]
        else:
            self._db = db
        self._local_slots: dict[str, str] = {}
        if self._db is None and settings.bronze_only and settings.postgres_url:
            try:
                import psycopg

                with psycopg.connect(settings.postgres_url, connect_timeout=5) as conn:
                    with conn.cursor() as cur:
                        cur.execute(
                            """
                            SELECT to_char(max((crawled_at AT TIME ZONE 'Asia/Jakarta')::date), 'YYYY-MM-DD')
                            FROM crawl_logs
                            WHERE source_code = 'BPS_TABLES'
                              AND status IN ('WRITTEN', 'SKIPPED_DUPLICATE')
                            """
                        )
                        row = cur.fetchone()
                        if row and row[0]:
                            self._local_slots["harian"] = str(row[0])
            except Exception as exc:
                logger.debug("skip restore harian slot from crawl_logs: %s", exc)
        self._stop_event = threading.Event()
        self.control_state = CrawlerControlState(self._db)

    def tick(self, now_utc: datetime | None = None) -> None:
        """Evaluate scheduled daily/hourly slots once and update heartbeat."""
        moment = now_utc or utc_now()
        write_heartbeat(self._settings.heartbeat_path, moment)
        local_wib = moment.astimezone(WIB_TZ)
        daily_slot = local_wib.date().isoformat()
        hourly_slot = local_wib.strftime("%Y-%m-%dT%H")

        try:
            if self._db is not None:
                run_if_due(
                    self._db,
                    "lapangan",
                    hourly_slot,
                    lambda: _run_field_sync_cycle(self._settings, self._db),
                )
            elif self._local_slots.get("lapangan") != hourly_slot:
                _run_field_sync_cycle(self._settings, None)
                self._local_slots["lapangan"] = hourly_slot
        except Exception as exc:
            logger.exception("hourly field sync error: %s", exc)

        bronze_kosong = self._settings.bronze_only and not any(
            Path(self._settings.bronze_dir).rglob("*.json.gz")
        )
        if local_wib.hour >= DAILY_RUN_HOUR_WIB or bronze_kosong:
            try:
                if self._db is not None:
                    run_if_due(
                        self._db,
                        "harian",
                        daily_slot,
                        lambda: _run_daily_cycle(self._settings, self._db),
                    )
                elif self._local_slots.get("harian") != daily_slot or bronze_kosong:
                    _run_daily_cycle(self._settings, None)
                    self._local_slots["harian"] = daily_slot
            except Exception as exc:
                logger.exception("daily scheduled crawl error: %s", exc)

        write_heartbeat(self._settings.heartbeat_path, moment)

    def run_forever(self) -> None:
        """Start internal HTTP control server and block until stopped."""
        if self._db is not None and not self._settings.bronze_only:
            UnseenRepository(self._db).ensure_indexes()
        server = start_control_server_background(
            self.control_state,
            settings=self._settings,
            port=self._settings.control_port,
        )
        logger.info(
            "garda-crawler worker started (control HTTP on :%d, schedule collection=%s)",
            self._settings.control_port,
            SCHEDULE_COLLECTION,
        )
        try:
            write_heartbeat(self._settings.heartbeat_path)
            while not self._stop_event.is_set():
                self.tick()
                self._stop_event.wait(HEARTBEAT_INTERVAL_SECONDS)
        finally:
            server.shutdown()
            server.server_close()
            if self._mongo_client is not None:
                self._mongo_client.close()

    def stop(self) -> None:
        """Signal worker loop to exit gracefully."""
        self._stop_event.set()
