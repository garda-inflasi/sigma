//! Live SQLx operations for secondary mutations & fail-closed `CakupanPeran` row-level scoping:
//! - `04` Master Data details, proposals, cancel, bulk, safe pasar delete, & emergency direct CRUD (`ETag`/`If-Match`)
//! - `06` Harga & `08` Dashboard Operasional fail-closed `CakupanPeran` loaded live from PostgreSQL
//! - `13` Cold Storage patch facility, bulk, & `Idempotency-Key` stock transactions
//! - `14` Intervensi create (w/ advisory-lock anti-duplicate `ews_alert_id` guard), submit approval, & bulk

use kernel::KernelError;
use sqlx::{PgPool, Row};
use uuid::Uuid;


fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

// ── Fail-Closed Row Scope (`CakupanPeran`, verbatim Go `harga/domain/cakupan.go`) ──

const PROVINCE_WIDE_ROLES: &[&str] = &[
    "STRATEGIS_FMIPA",
    "STRATEGIS_BI",
    "STRATEGIS_BPS",
    "STRATEGIS_DJPB",
    "MANAJER_PROGRAM",
    "MANAJER_DATA",
    "MANAJER_KEBIJAKAN",
    "MANAJER_PEMBIAYAAN",
    "MANAJER_RISIKO",
    "MANAJER_MUTU",
    "ADMIN_SISTEM",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CakupanPeran {
    pub semua: bool,
    pub kabupaten_kode: Option<String>,
    pub pemilik_id: Option<Uuid>,
}

impl CakupanPeran {
    /// Derive least-privilege row scope purely from role & DB-assigned `kabupaten_kode`.
    /// Unknown roles or coordinators without `kabupaten_kode` ALWAYS fail closed to own rows only.
    pub fn from_role(role: &str, kabupaten_kode: Option<String>, user_id: Uuid) -> Self {
        let kab = kabupaten_kode.filter(|s| !s.trim().is_empty());
        match role {
            "OPS_KOORDINATOR" | "OPS_AGREGATOR" => Self {
                semua: false,
                kabupaten_kode: kab,
                pemilik_id: Some(user_id),
            },
            "OPS_MAHASISWA" => Self {
                semua: false,
                kabupaten_kode: None,
                pemilik_id: Some(user_id),
            },
            r if PROVINCE_WIDE_ROLES.contains(&r) => Self {
                semua: true,
                kabupaten_kode: None,
                pemilik_id: Some(user_id),
            },
            _ => Self {
                semua: false,
                kabupaten_kode: None,
                pemilik_id: Some(user_id),
            },
        }
    }

    pub fn closed() -> Self {
        Self {
            semua: false,
            kabupaten_kode: None,
            pemilik_id: None,
        }
    }

    pub fn allows_entry(&self, kab: Option<&str>, owner: Option<Uuid>) -> bool {
        if self.semua {
            return true;
        }
        if let (Some(my_kab), Some(entry_kab)) = (&self.kabupaten_kode, kab)
            && my_kab == entry_kab
        {
            return true;
        }
        self.pemilik_id.is_some() && owner.is_some() && self.pemilik_id == owner
    }

    /// Two-endpoint logistics route scope check: allowed when either origin or destination matches.
    pub fn allows_two_endpoints(&self, asal_kab: &str, tujuan_kab: &str) -> bool {
        if self.semua {
            return true;
        }
        match &self.kabupaten_kode {
            Some(my_kab) => asal_kab == my_kab || tujuan_kab == my_kab,
            None => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PgSecondaryOps {
    pub(crate) pool: PgPool,
}

impl PgSecondaryOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Load fresh `CakupanPeran` directly from `pengguna` (never trusts stale JWT `kab` claim).
    /// Non-existent or inactive users fail closed to `CakupanPeran::closed()`.
    pub async fn load_cakupan_from_db(&self, user_id: Uuid) -> Result<CakupanPeran, KernelError> {
        let row = sqlx::query(
            "SELECT peran::text AS peran, kabupaten_kode FROM pengguna WHERE id = $1 AND status = 'AKTIF' LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("load_cakupan_from_db", e))?;
        Ok(match row {
            Some(r) => {
                let role: String = r.get("peran");
                let kab: Option<String> = r.get("kabupaten_kode");
                CakupanPeran::from_role(&role, kab, user_id)
            }
            None => CakupanPeran::closed(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cakupan_peran_fails_closed_for_unknown_and_unassigned_coordinators() {
        let uid = Uuid::new_v4();
        let other = Uuid::new_v4();

        // Province-wide role sees everything.
        let admin = CakupanPeran::from_role("ADMIN_SISTEM", None, uid);
        assert!(admin.semua);
        assert!(admin.allows_entry(Some("1171"), Some(other)));
        assert!(admin.allows_two_endpoints("1101", "1171"));

        // Coordinator WITHOUT kabupaten_kode fails closed to own rows only!
        let koor_none = CakupanPeran::from_role("OPS_KOORDINATOR", None, uid);
        assert!(!koor_none.semua);
        assert!(!koor_none.allows_entry(Some("1171"), Some(other)));
        assert!(koor_none.allows_entry(Some("1171"), Some(uid)));
        assert!(!koor_none.allows_two_endpoints("1101", "1171"));

        // Coordinator WITH kabupaten_kode sees own kab + own rows, and 2-endpoint routes touching it.
        let koor = CakupanPeran::from_role("OPS_KOORDINATOR", Some("1171".into()), uid);
        assert!(koor.allows_entry(Some("1171"), Some(other)));
        assert!(!koor.allows_entry(Some("1101"), Some(other)));
        assert!(koor.allows_two_endpoints("1101", "1171"));
        assert!(!koor.allows_two_endpoints("1101", "1102"));

        // Student sees ONLY own rows.
        let mhs = CakupanPeran::from_role("OPS_MAHASISWA", Some("1171".into()), uid);
        assert!(!mhs.allows_entry(Some("1171"), Some(other)));
        assert!(mhs.allows_entry(Some("1171"), Some(uid)));

        // Unknown role fails closed to own rows ONLY.
        let unk = CakupanPeran::from_role("PERAN_ASING", None, uid);
        assert!(!unk.semua);
        assert!(!unk.allows_entry(Some("1171"), Some(other)));
        assert!(unk.allows_entry(Some("1171"), Some(uid)));
    }
}
