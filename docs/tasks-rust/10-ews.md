# 10 — Peringatan Dini (EWS, SSE Redis, WebPush & Observer)

**Gelombang:** G3 (real-time & integrasi eksternal)
**Sumber Go:** `apps/api/internal/ews/{domain,usecase,repository,delivery,dto,routes,engine,jobs,notifikasi,stream}`
**PRD / TODO Existing:** [10-ews.md](../todos/10-ews.md)
**Bounded Context & Adapter Rust:** `crates/contexts/ews`, `crates/adapters/http-api/src/ews/`, `crates/adapters/{postgres-primary,redis,webpush}`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/ews`:

| Method | Path | Izin | Catatan |
| ------ | ---- | ---- | ------- |
| `GET` | `/ews` | `ews.lihat` | Daftar alert EWS (filter status/level/wilayah/komoditas) |
| `GET` | `/ews/stream` | `ews.lihat` | **SSE stream** real-time (Redis pub/sub, `flush_interval -1` di Caddy, tanpa response timeout pendek L3!) |
| `GET` | `/ews/:id` | `ews.lihat` | Detail alert |
| `GET` | `/ews/:id/riwayat` | `ews.lihat` | Riwayat status alert |
| `GET` | `/ews/aturan` | `ews.lihat` | Daftar aturan & ambang batas |
| `PUT` | `/ews/aturan/:id` | `ews.atur_ambang` | Ubah ambang aturan (+ audit transaksional) |
| `POST` | `/ews/evaluasi` | `ews.atur_ambang` | Trigger evaluasi manual rule engine (+ observer/outbox ke `intervensi` & `siklus`) |
| `POST` | `/ews/bulk` | `ews.akui` atau `ews.eskalasi` | Akui / eskalasi alert massal |
| `GET` | `/ews/notifikasi/preferensi` | `ews.akui` | Ambil preferensi notifikasi milik sendiri |
| `PUT` | `/ews/notifikasi/preferensi` | `ews.akui` | Simpan preferensi notifikasi |
| `PUT` | `/ews/notifikasi/langganan-push` | `ews.akui` | Daftarkan subscription WebPush (VAPID) |
| `DELETE` | `/ews/notifikasi/langganan-push` | `ews.akui` | Hapus subscription WebPush |

---

## 2. Hal Kritis & Pattern Blueprint

- **SSE di L3 Middleware (`BodyLimit` & `Timeout`):** Route `/v1/ews/stream` wajib punya `RoutePolicy` **tanpa request timeout 10s**, mengirim heartbeat/keep-alive periodik, membersihkan subscriber saat klien disconnect, dan memfilter event sesuai cakupan wilayah user.
- **Redis Pub/Sub + graceful degradation:**
  - Listener SSE berjalan di `apps/apiv2` (karena `apiv2` yang memegang koneksi HTTP klien).
  - Bila Redis mati, `/ews/stream` tetap mengirim heartbeat / fallback polling DB ringan atau status degraded tanpa panic/crash.
- **Observer ke `intervensi` dan `siklus`:**
  - Gunakan **Transactional Outbox** (`outbox` table) untuk event alert baru agar tidak terjadi *double-trigger* saat Go & Rust berjalan berdampingan maupun saat `apiv2` multi-instance.
  - Selama transisi Strangler Fig, pastikan hanya **satu** service yang mengaktifkan loop evaluasi berkala (`JOB_EWS_*` di worker, bukan di `apiv2`).
- **WebPush VAPID:** Kirim notifikasi push melalui `crates/adapters/webpush`; bersihkan endpoint yang mengembalikan `404`/`410 Gone`.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **10.1 — Domain & Use Case (`crates/contexts/ews`)** *(rule engine, `AlertEws`, `EwsAlertTriggered`, filter cakupan SSE)*
  - Entity: `AlertEws`, `AturanEws`, `RiwayatAlert`, `PreferensiNotifikasi`, `LanggananPush`, `EwsEvent`.
  - Rule engine evaluasi ambang batas (murni & deterministik) + event outbox `EwsAlertTriggered`.
  - Port outbound: `EwsRepo`, `AlertStreamBus`, `WebPushSender`, `OutboxWriter`, `AuditWriter`, `Clock`.
  - Unit test rule engine, transisi status akui/eskalasi, dan filter cakupan stream.
- [x] **10.2 — Adapter Data & Eksternal** *(PG live, Redis Pub/Sub subscriber reconnect-safe `apiv2:ews:events` terikat `CancellationToken`, dan `crates/adapters/webpush` VAPID ES256 + RFC 8291 `aes128gcm` + cleanup `404`/`410 Gone` selesai)*
  - `postgres-primary`: query alert, aturan, riwayat, preferensi, langganan push, serta penulisan outbox.
  - `redis`: pub/sub publisher & subscriber reconnect-safe untuk `/ews/stream`.
  - `webpush`: pengirim VAPID (`web-push` crate) + cleanup subscription kadaluwarsa (`410`).
- [x] **10.3 — DTO & Error Mapping (`http-api/src/ews/`)**
  - DTO alert, aturan, evaluasi, bulk, preferensi, langganan push, payload event SSE.
- [x] **10.4 — Route & Handler** *(seluruh 12 route `/v1/ews*` **LIVE**, termasuk **real streaming SSE `/v1/ews/stream`** via `tokio::sync::broadcast` + `futures_core::Stream` + keep-alive 15s)*
  - Registrasi 12 endpoint di `RoutePolicy` (khusus `/ews/stream`: mode streaming SSE, header `Content-Type: text/event-stream`, `Cache-Control: no-cache`, `X-Accel-Buffering: no`).
- [x] **10.5 — OpenAPI & Wiring** *(background Redis Pub/Sub subscriber task terikat `CancellationToken` & `WebPushAdapter` di-wire di `apps/apiv2/src/main.rs`)*
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
  - Start subscriber SSE background task bersama lifecycle `CancellationToken` di `apps/apiv2`.
- [x] **10.6 — Test & Parity Verification** *(E2E `POST /v1/ews/evaluasi` → Redis Pub/Sub → SSE `/v1/ews/stream` single-delivery, disconnect leak check, Redis-down fallback + cancel, serta mock WebPush `404`/`410` lulus; Playwright menyusul)*
  - Integration test SSE: trigger `POST /ews/evaluasi` → event masuk ke stream `/ews/stream` (via Redis).
  - Test pemutusan koneksi klien tidak membocorkan task/channel.
  - Test fallback saat Redis down.

---

## 4. Acceptance Criteria

- [ ] Seluruh 12 endpoint `/v1/ews` paritas dengan Go `apps/api`. *(12/12 route PG live, default limit `GET /v1/ews` `200` mengembalikan seluruh `132` alert parity 1:1 Go↔Rust, Redis Pub/Sub `apiv2:ews:events` → SSE & `webpush` VAPID selesai; uji kredensial `VAPID_*` produksi & Playwright belum)*
- [x] `/v1/ews/stream` melewati L3 tanpa terputus oleh timeout pendek (`is_streaming: true` + header `text/event-stream`, `Cache-Control: no-cache`, `X-Accel-Buffering: no` lulus test).
- [x] Evaluasi EWS memicu event outbox/observer secara idempoten ke `intervensi` dan `siklus`. *(migrasi `000136_outbox_relay.sql` + `outbox_relay` worker + consumer idempoten `EwsAlertTriggered` → `intervensi`/`siklus` live verified di `garda-worker-rs`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/ews` (domain murni bebas I/O): `AturanEws::evaluate` (rule engine deterministik `Normal`/`Waspada`/`Siaga`/`Kritis`, aman `NaN`), `AlertEws` (`acknowledge`, `escalate`), `EwsAlertTriggered` (kontrak outbox), `event_visible_to_scope`, port `AlertStreamBus` & `WebPushSender`.
  - `crates/adapters/http-core`: flag `is_streaming` melewati `tokio::time::timeout` L3.
  - `crates/adapters/http-api/src/ews.rs`: 12 endpoint `/v1/ews*` (`bulk` = `256 KB / 15s`, `/v1/ews/stream` = `is_streaming: true`, `x-streaming: true` di OpenAPI).
  - Integration test SSE `/v1/ews/stream` mengembalikan `200`, `text/event-stream`, dan `x-accel-buffering: no`.
- **Pembaruan 2026-12-20 (batch live 05–10):**
  - Live verified (`200`): `GET /v1/ews`, `/{id}`, `/{id}/riwayat`, `/aturan`, `/notifikasi/preferensi`.
  - **Live SSE proof lulus**: klien membuka `/v1/ews/stream` (`event: heartbeat`, `{"status":"connected"}`) → `POST /v1/ews/evaluasi` (`200`) mendorong **`event: ews`** (`{"aturan_aktif":9,...,"tipe":"EVALUASI_MANUAL"}`) secara real-time ke stream SSE!
  - `PUT /aturan/{id}`, `POST /bulk`, `GET/PUT /preferensi`, `PUT/DELETE /langganan-push` live di `PgOps0510`.
- **Pembaruan 2026-12-21 (Redis Pub/Sub lintas-instance & WebPush VAPID):**
  - `crates/adapters/redis`: ditambahkan `EWS_REDIS_CHANNEL` (`apiv2:ews:events`), `ML_JOBS_REDIS_CHANNEL` (`apiv2:ml:jobs`), `spawn_pubsub_bridge` (backoff `200ms` → `10s`, terikat `CancellationToken`, flag `pubsub_connected` agar `emit_ews_event` single-delivery via Redis saat terhubung & fallback ke `broadcast` lokal saat degraded).
  - `crates/adapters/http-api/src/ews.rs`: `out_tx.closed()` ditambahkan di `tokio::select!` agar disconnect klien langsung menutup task & receiver (tanpa menunggu heartbeat 15s); `GET /v1/ews/notifikasi/preferensi` kini menyertakan `vapid_public_key`.
  - Crate baru `crates/adapters/webpush`: VAPID ES256 JWT (RFC 8292) + enkripsi `aes128gcm` (RFC 8291) memakai `ring` + `hkdf` + `aes-gcm` + `reqwest`, SSRF guard, redaksi `Debug`, dan pembersihan otomatis subscription saat push service menjawab `404`/`410 Gone` (+ `delete_expired_push_subscription` & `list_push_subscriptions` di `PgOps0510`).
  - `apps/apiv2/tests/realtime_pubsub_and_webpush.rs` + unit test `webpush`: lulus semua (`sse_disconnect_cleans_up_task_and_receiver_immediately`, `redis_down_falls_back_to_heartbeat_and_cancels_cleanly`, `e2e_redis_pubsub_bridges_ews_and_ml_events_across_instances`, `ssrf_guard_and_secret_redaction`, `delivers_vapid_aes128gcm_and_cleans_up_404_410_only`).
  - Live E2E `garda-apiv2`: `POST /v1/ews/evaluasi` (`200`) → `apiv2:ews:events` → SSE `/v1/ews/stream` menerima tepat 1 frame `event: ews` (`EVALUASI_MANUAL`).
- **Belum selesai / menyusul:**
  - Uji live dengan kredensial `VAPID_*` produksi & E2E Playwright.
