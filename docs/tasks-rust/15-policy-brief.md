# 15 — Policy Brief (Generator Claude API + Fallback Template)

**Gelombang:** G3 (integrasi eksternal LLM)
**Sumber Go:** `apps/api/internal/policy-brief/{domain,usecase,repository,delivery,dto,routes,generator}`
**PRD / TODO Existing:** [15-policy-brief.md](../todos/15-policy-brief.md)
**Bounded Context & Adapter Rust:** `crates/contexts/policy-brief`, `crates/adapters/http-api/src/policy_brief/`, `crates/adapters/{postgres-primary,llm-claude}`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/policy-brief` (dasar: `brief.lihat`):

| Method | Path | Izin Tambahan | Timeout L3 | Catatan |
| ------ | ---- | ------------- | ---------- | ------- |
| `GET` | `/policy-brief` | — | `10s` | Daftar policy brief |
| `GET` | `/policy-brief/:id` | — | `10s` | Detail policy brief |
| `POST` | `/policy-brief/generate` | **`brief.susun`** | Khusus (mis. `30s`–`60s` untuk LLM) | Generate brief via Claude API atau fallback template |
| `POST` | `/policy-brief/bulk` | — (`brief.setujui`/`brief.susun` dicek per aksi) | `15s` | Aksi massal (setujui/terbitkan/arsip) |

---

## 2. Hal Kritis & Pattern Blueprint

- **Integrasi Anthropic Claude (`crates/adapters/llm-claude`):**
  - `ANTHROPIC_API_KEY` disimpan sebagai `SecretString` (anti-leak di log).
  - Bila `ANTHROPIC_API_KEY` kosong atau API Anthropic timeout/gagal, otomatis jatuh ke **generator template** deterministik (paritas perilaku Go).
  - Gunakan timeout eksplisit & propagasi `RequestDeadline` pada panggilan LLM; jangan menahan transaksi DB selama panggilan HTTP ke Claude berlangsung!
- **Audit transaksional:** `generate` dan aksi `bulk` (terutama persetujuan `brief.setujui`) dicatat di `audit_log`.
- **Sanitasi prompt & output:** Pastikan data user yang masuk ke prompt dibatasi jelas, dan output markdown/teks tidak dirender sebagai HTML mentah dari sisi API.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **15.1 — Domain & Use Case (`crates/contexts/policy-brief`)** *(`generate_template_fallback` & port `BriefGenerator`)*
  - Entity: `PolicyBrief`, `StatusBrief`, `KonteksDataBrief`, `GenerateRequest`.
  - Port outbound: `BriefRepo`, `BriefGenerator`, `AuditWriter`, `Clock`.
  - Use case list, get, generate (kumpulkan fakta → panggil generator di luar transaksi DB → simpan + audit), bulk (cek izin per aksi).
- [x] **15.2 — Adapter Data & LLM** *(PG live + HTTP Anthropic Messages API `llm-claude` selesai: `SecretString` `ANTHROPIC_API_KEY` redacted `Debug`, dipanggil di luar transaksi DB, fallback template deterministik saat kosong/gagal)*
  - `postgres-primary`: repository SQLx `policy_brief`.
  - `llm-claude`: client Anthropic Messages API (`reqwest`) + fallback template generator (paritas struktur template Go).
- [x] **15.3 — DTO & Error Mapping (`http-api/src/policy_brief/`)**
  - DTO list, detail, generate, bulk + error mapping.
- [x] **15.4 — Route & Handler** *(seluruh 4 route `/v1/policy-brief*` **LIVE**, timeout `45s` pada `/generate`, guard `brief.setujui` terverifikasi `403`)*
  - Registrasi 4 endpoint di `RoutePolicy` (timeout L3 khusus pada `POST /generate`).
- [x] **15.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **15.6 — Test & Parity Verification** *(template fallback, `brief.susun` `403`, GET live, & **`policy_brief_mock_anthropic_and_key_redaction` lulus** header `x-api-key`, redaksi `Debug`, dan fallback saat endpoint down; uji kunci produksi riil belum)*
  - Unit & integration test generator dengan mock server Anthropic + skenario API key kosong (fallback template aktif).
  - Test redaksi log: `ANTHROPIC_API_KEY` tidak pernah muncul di log.
  - Test izin: `brief.susun` wajib untuk `/generate`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 4 endpoint `/v1/policy-brief` paritas dengan Go `apps/api`. *(4/4 route PG live + `ClaudeBriefAdapter` + `BriefMemoryRetriever` RAG `ml-memory` + fallback template; uji roundtrip dengan `ANTHROPIC_API_KEY` riil & Playwright belum)*
- [x] Fallback template deterministik tersedia & lulus unit test (`generate_template_fallback` saat `ANTHROPIC_API_KEY` kosong / Claude gagal).
- [x] Transaksi database tidak pernah ditahan saat menunggu respons LLM. *(`ClaudeBriefAdapter::generate_async` dipanggil di luar transaksi DB sebelum commit `policy_brief` + `policy_brief_versi` + `audit_log`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/policy-brief` (domain murni bebas I/O): `generate_template_fallback` (markdown terstruktur, status `Draf`, `sumber_generator = "template_fallback"`) dan port `BriefGenerator`.
  - `crates/adapters/http-api/src/policy_brief.rs`: 4 endpoint `/v1/policy-brief*` (`POST /generate` wajib `brief.susun`, timeout L3 `45s`, `bulk` = `256 KB / 15s`) + OpenAPI (`x-timeout-secs: 45`).
  - Integration test: user `brief.lihat` tanpa `brief.susun` ditolak `403`.
- **Pembaruan 2026-12-20 (batch live 11–16):**
  - Live verified: `GET /v1/policy-brief`, `GET /v1/policy-brief/{id}` (`200`), guard `POST /v1/policy-brief/bulk` `DISETUJUI` tanpa `brief.setujui` (**`403`**).
  - `POST /v1/policy-brief/generate` live (memanggil `generate_template_fallback` di luar transaksi DB lalu commit `policy_brief` + `policy_brief_versi` + `record_audit_tx`).
- **Pembaruan 2026-12-21 (adapter Anthropic Claude):**
  - `crates/adapters/llm-claude`: panggilan HTTP `POST https://api.anthropic.com/v1/messages` (`x-api-key`, `anthropic-version: 2023-06-01`, `SecretString` teredaksi di `Debug`), fallback otomatis ke `template_fallback` saat key kosong/timeout/error.
  - `POST /v1/policy-brief/generate` memanggil `ClaudeBriefAdapter::generate_async` di luar transaksi DB.
  - Verified di `external_adapters_and_ml_enrich.rs` (uji redaksi `sk-ant-...` & fallback offline) + pemeriksaan tidak ada secret bocor di `docker logs garda-apiv2`.
- **Belum selesai / menyusul:**
  - Uji roundtrip live dengan `ANTHROPIC_API_KEY` riil & E2E Playwright `policy-brief`.
