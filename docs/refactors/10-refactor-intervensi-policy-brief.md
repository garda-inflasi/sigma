# 10 — Refactor `intervensi` (#14) & `policy-brief` (#15)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 2 (Core Domain & Jobs) |
| **Requirement ID** | `CTX-14`, `CTX-15` |
| **Jenis PR** | Refactor Arsitektur |
| **Prasyarat** | `06` *(Golden Slice)* |
| **Dapat Paralel Dengan** | `07`, `09`, `11` |
| **ADR Terkait** | **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-04**, **ADR-06** (atomic `audit_tx`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.3, §2.4, §2.5, §5.3 (`CTX-14`, `CTX-15`), §7, §9.3 |
| **Status** | `[~]` Selesai `domain::intervensi`, `pg-app/repos/intervensi.rs`, & perbaikan ETag fallback; cutover route dari `G1LiveDeps` dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/10-refactor-intervensi-policy-brief.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-14, CTX-15).

Prasyarat: Golden Slice `06` sudah selesai.

Sumber existing:
- Context lama: `crates/contexts/intervensi`, `crates/contexts/policy-brief` (`BriefGenerator`)
- SQL lama: `crates/adapters/postgres-primary/src/{domain,ops_11_16,ops_secondary}.rs`
- Route lama: `crates/adapters/http-api/src/intervensi.rs` (1× `if let Ok`), `crates/adapters/http-api/src/policy_brief.rs`, `crates/adapters/http-api/src/brief_memory.rs`
- LLM adapter lama: `crates/adapters/llm-claude`

Tujuan PR ini (ikuti pola Golden Slice `06`, tanpa mengubah kontrak API publik):
1. Buat `crates/domain/src/intervensi.rs` + `intervensi/{domain,ports,service}.rs` (self-named, tanpa `mod.rs`, 0 `axum`/`sqlx`/`redis`):
   - `domain.rs` (facade) + `domain/intervensi.rs` (transisi status kanban, kode `INT-*`, validasi judul non-whitespace, aturan SoD & persetujuan berjenjang, guard anti-duplikat dari alert EWS) + `domain/policy_brief.rs` (struktur & aturan publikasi brief).
   - `ports.rs`: `IntervensiRepository`, `PolicyBriefRepository`, `BriefGenerator`, dan port memori historis brief (`BriefMemoryPort` opsional/ter-wire eksplisit — jangan sembunyikan di `Option` tanpa fallback yang jelas).
   - `service.rs`: `IntervensiService` konkret (create/move/decide/bulk/SoD + `policy-brief` orchestration dengan **panggilan LLM wajib di LUAR transaksi DB**!).
   - Tambahkan `#[tracing::instrument]`.
2. Buat `crates/pg-app/src/repos/intervensi.rs`:
   - Pindahkan seluruh query tulis/baca `intervensi` & `policy_brief` dari `domain.rs`, `ops_11_16.rs`, dan `ops_secondary.rs`.
   - Pertahankan `ETag`/`If-Match` optimistic locking, riwayat `intervensi_riwayat` (`'BUAT'`, dll.), unique guard anti-duplikat alert EWS, dan **atomic `audit_tx` dual-actor impersonasi**.
   - Hapus ketergantungan fallback `Option<secondary>`.
3. Wire adapter `BriefGenerator` di `crates/infra-clients/src/claude.rs` (feature `claude`), pastikan `ANTHROPIC_API_KEY` bertipe `SecretString` (teredaksi 100% di log), fallback template tetap aktif saat key kosong/gagal, dan **panggilan HTTP Claude tidak pernah berada di dalam transaksi DB terbuka**.
4. Migrasikan seluruh route `/v1/intervensi*` (7+ route) dan `/v1/policy-brief*` (4 route) ke `State<AppState>` + `FromRef` dengan `#[deny(deprecated)]` (nol `G1LiveDeps`). Hilangkan `if let Ok(...)` di `intervensi.rs`.
5. Pastikan kontrak kanban (`GET /v1/intervensi?siklus=...`, definisi `/v1/intervensi/tahap`, elemen `[data-tahap-id]`) tetap paritas penuh dengan Go & Next.js BFF.
6. Tulis:
   - Unit test murni di `crates/domain/tests/` untuk SoD intervensi, transisi kanban, anti-duplikat alert EWS, dan fallback template brief saat LLM error,
   - Integration test mock Anthropic API + verifikasi redaksi `ANTHROPIC_API_KEY` di log JSON,
   - Verifikasi Playwright `intervensi.spec.ts` (8/8 hijau) bila container dev tersedia.

Guardrails:
- Jangan hapus `crates/contexts/{intervensi,policy-brief}` sebelum Task `16`.
- Jangan ubah atau tampilkan isi `.env` (khususnya `ANTHROPIC_API_KEY`).
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/domain/src/intervensi.rs
  crates/domain/src/intervensi/{domain,ports,service}.rs
  crates/domain/src/intervensi/domain/{intervensi,policy_brief}.rs
  crates/pg-app/src/repos/intervensi.rs
  crates/infra-clients/src/claude.rs           # impl BriefGenerator (feature = "claude")
  ```
- **Perhatian khusus:**
  - `brief_memory.rs` (`http-api/src/brief_memory.rs`): pastikan tidak menarik `ml-core` ke `apiv2` (ingat Matriks Isolasi: `apiv2` dilarang mengimpor `ml-core`!). Jika perlu, jembatani lewat `ml_client` HTTP ke `mlv2` atau port read-only yang tetap memenuhi `cargo xtask check-arch`.

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah implementasi `ml-memory` (`19`).
- Tidak mengubah `apps/web` (UI kanban sudah lulus 8/8 pada baseline).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features
cargo test -p domain -p pg-app -p infra-clients -p apiv2
cargo deny check
cargo xtask check-arch
# Opsional bila stack dev berjalan:
# (cd apps/web && E2E_BASE_URL=http://localhost pnpm e2e intervensi.spec.ts)
```

---

## Definition of Done (DoD 5 Poin PRD §9.3)
- [x] `IntervensiRepository`, `PolicyBriefRepository`, dan `BriefGenerator` selesai di `crates/domain/src/intervensi/ports.rs`; `IntervensiService` memanggil LLM di luar transaksi DB dengan fallback template eksplisit.
- [ ] Route `intervensi` & `policy-brief` bebas `G1LiveDeps` dengan `#[deny(deprecated)]` *(fallback ETag aman di `http-api/src/intervensi.rs` selesai; cutover penuh `AppState` menunggu Task `16`)*.
- [x] Unit test domain (`crates/domain/tests/intervensi_service.rs`: SoD approval & fallback template LLM saat error) hijau tanpa DB/Redis/Axum.
- [ ] Redaksi `ANTHROPIC_API_KEY` mock integration test & parity `intervensi.spec.ts` pasca cutover `AppState`.
- [~] Helper `find_card_by_ews_alert` tersedia di `crates/pg-app/src/repos/intervensi.rs` & `cargo xtask check-arch` lulus (`[WARN-LEGACY]` tercatat hingga Task `16`); pemindahan penuh SQL lama menunggu cutover route.
