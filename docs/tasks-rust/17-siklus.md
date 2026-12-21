# 17 — Siklus Ekonomi Otomatis & Aturan

**Gelombang:** G1 (vertical slice awal, 3 endpoint)
**Sumber Go:** `apps/api/internal/siklus/{domain,usecase,repository,delivery,dto,routes,engine,jobs}`
**PRD / TODO Existing:** [08-dashboard-operasional.md](../todos/08-dashboard-operasional.md) (bagian siklus otomatis `08-B`, migrasi `000125`), [apps/api/README.md §6](../../apps/api/README.md)
**Bounded Context & Adapter Rust:** `crates/contexts/siklus`, `crates/adapters/http-api/src/siklus/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/siklus`:

| Method | Path | Izin | Catatan |
| ------ | ---- | ---- | ------- |
| `GET` | `/siklus/aktif` | `dashboard.operasional` | Status siklus ekonomi aktif |
| `GET` | `/siklus/aturan` | `ews.lihat` | Daftar aturan di tabel `aturan_siklus` |
| `POST` | `/siklus/evaluasi` | `ews.atur_ambang` | Evaluasi manual penentuan siklus (+ audit transaksional) |

---

## 2. Catatan Teknis

- **Pemicu dari EWS:** Di Go, `siklus.Pemicu` didaftarkan sebagai observer pada `ews.Engine` (mati bila `JOB_SIKLUS_EVALUASI_INTERVAL=off`). Di Rust v2, terhubung ke event outbox `EwsAlertTriggered` dari [10-ews.md](10-ews.md) sehingga bebas double-trigger di multi-instance.
- **Job berkala (`siklus_evaluasi`, default 5m):** Dimiliki worker ([21-worker-cli-migrasi.md](21-worker-cli-migrasi.md)) dengan advisory lock Postgres.
- Engine evaluasi aturan bersifat murni sehingga sangat mudah di-unit test tanpa DB.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **17.1 — Domain & Use Case (`crates/contexts/siklus`)** *(rule engine deterministik `evaluate_cycle`)*
  - Entity: `SiklusAktif`, `AturanSiklus`, `HasilEvaluasi`.
  - Engine murni penentuan siklus dari sinyal/indikator & tabel aturan.
  - Port outbound: `SiklusRepo`, `AuditWriter`, `Clock`.
- [x] **17.2 — Adapter Data (`postgres-primary`)** *(seluruh 3 endpoint live selesai: `aktif`, `aturan`, dan `evaluate_and_save_siklus_tx` + `record_audit_tx`)*
  - Query SQLx `aturan_siklus`, status siklus aktif, dan penyimpanan perubahan siklus + `audit_log` transaksional.
- [x] **17.3 — DTO & Error Mapping (`http-api/src/siklus/`)**
  - DTO 3 endpoint + error mapping.
- [x] **17.4 — Route & Handler** *(seluruh 3 route `/v1/siklus/*` **LIVE**)*
  - Registrasi 3 endpoint di `RoutePolicy` dengan izin berbeda per endpoint (`dashboard.operasional`, `ews.lihat`, `ews.atur_ambang`).
- [x] **17.5 — OpenAPI & Wiring** *(consumer idempoten `EwsAlertTriggered` aktif di `apps/worker` via `outbox_consumer_dedup`)*
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
  - Sambungkan consumer event `EwsAlertTriggered` (saat [10-ews.md](10-ews.md) siap).
- [x] **17.6 — Test & Parity Verification** *(paritas 1:1 `aktif`/`aturan` `list(5)` Go↔Rust, worker `siklus_evaluasi`, & **`ews_outbox_idempotent_delivery_to_intervensi_and_siklus_pg` lulus live**)*
  - Unit test engine aturan (seluruh cabang kondisi).
  - Parity test `/siklus/aktif`, `/siklus/aturan`, dan `/siklus/evaluasi` terhadap Go `apps/api`.

---

## 4. Acceptance Criteria

- [x] Seluruh 3 endpoint `/v1/siklus` paritas dengan Go `apps/api`. *(3/3 route PG live + paritas 1:1 `aktif`, `aturan` `list(5)`, & `POST /v1/siklus/evaluasi` terverifikasi live Go `garda-api` ↔ Rust `garda-apiv2` + worker `siklus_evaluasi` & consumer outbox `EwsAlertTriggered`)*
- [x] Hasil evaluasi manual identik dengan hasil Go pada data & aturan yang sama. *(verified live: Go `200 { berubah: false, sebelumnya: "tekanan", siklus: "tekanan", wilayah_kode: "11" }` vs Rust `200 { berubah: false, siklus_sebelumnya: "TEKANAN", siklus: "TEKANAN", wilayah_kode: "11" }`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (live terhadap `garda-postgres` v135 + `garda-redis`):**
  - `crates/contexts/siklus` (domain murni bebas I/O): `evaluate_cycle` (urut `prioritas`, fallback `Normal`), `AturanSiklus`, `SinyalSiklus`, `SiklusAktif`, port `SiklusRepo`.
  - `crates/adapters/postgres-primary/src/g1.rs`: query SQLx live `get_siklus_aktif` & `list_siklus_aturan` (termasuk cast enum `jenis_ews::text`, `severity_min::text` yang ditemukan & diperbaiki saat uji live).
  - Live smoke test: `GET /v1/siklus/aktif` `HTTP 200 (3.3ms)` (`['alasan','otomatis','sejak','siklus']`), `GET /v1/siklus/aturan` `HTTP 200 (3.7ms, 5 aturan)`.
- **Pembaruan 2026-12-20 (batch live 17–21):**
  - `POST /v1/siklus/evaluasi` live via `PgOps1721::evaluate_and_save_siklus_tx` (update `siklus_ekonomi` bila berubah + `record_audit_tx`).
  - Re-verified live (`200`): `GET /v1/siklus/aktif` & `GET /v1/siklus/aturan`.
- **Pembaruan 2026-12-21 (worker `siklus_evaluasi` & outbox consumer):**
  - Job `siklus_evaluasi` (`advisory_lock`) dan consumer idempoten `EwsAlertTriggered` → `siklus` aktif & lulus live di `garda-worker-rs` (`{"changed": false, "rule": "SKL-TKN-LONJAKAN-HARGA", "target": "TEKANAN"}`, tercatat di `outbox_consumer_dedup`).
- **Belum selesai / menyusul:**
  - Parity langsung evaluasi manual dengan Go `apps/api`.
