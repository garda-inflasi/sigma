//! Impersonation: who may act as whom (policy), the running sessions and their history.
//!
//! The record in `impersonasi_sesi` decides, never the token alone: the `imp` claim only points to it. The
//! acting account comes from that record, so switching targets while impersonating is judged against the
//! original account. ADMIN_SISTEM may act as anyone but can never be a target.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use kernel::KernelError;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::auth_ops::PgAuthOps;
use crate::sesi_ops::{Asal, TokenBaru, simpan_token};

const ADMIN: &str = "ADMIN_SISTEM";
const MAX_REASON: usize = 500;
const DURATION_MINUTES: std::ops::RangeInclusive<i32> = 5..=1440;
const MAX_ACTORS: usize = 100;
const MAX_TARGETS: usize = 200;
/// Policy while none has been saved yet.
const DEFAULT_MINUTES: i32 = 60;

/// Role, label and layer in display order. ADMIN_SISTEM is absent: it is neither actor nor target.
const ROLES: &[(&str, &str, &str)] = &[
    ("STRATEGIS_FMIPA", "Pimpinan FMIPA USK", "STRATEGIS"),
    ("STRATEGIS_BI", "Analis Bank Indonesia", "STRATEGIS"),
    ("STRATEGIS_BPS", "Statistisi BPS", "STRATEGIS"),
    ("STRATEGIS_DJPB", "Analis Kanwil DJPb", "STRATEGIS"),
    ("MANAJER_PROGRAM", "Manajer Program", "MANAJERIAL"),
    ("MANAJER_DATA", "Unit Data & Statistik", "MANAJERIAL"),
    ("MANAJER_KEBIJAKAN", "Unit Hubungan Pemerintah & Kebijakan", "MANAJERIAL"),
    ("MANAJER_PEMBIAYAAN", "Unit Pembiayaan & Investasi", "MANAJERIAL"),
    ("MANAJER_RISIKO", "Unit Monitoring & Risiko", "MANAJERIAL"),
    ("MANAJER_MUTU", "Unit Mutu & Pascapanen", "MANAJERIAL"),
    ("OPS_KOORDINATOR", "Koordinator Lapangan", "OPERASIONAL"),
    ("OPS_AGREGATOR", "Unit Agregator", "OPERASIONAL"),
    ("OPS_MAHASISWA", "Agen Lapangan Mahasiswa", "OPERASIONAL"),
];

#[derive(Debug)]
pub enum GalatImpersonasi {
    Nonaktif,
    Ditolak,
    AlasanWajib,
    AlasanTerlaluPanjang,
    SasaranWajib,
    SasaranTidakAda,
    SasaranAmbigu,
    TidakBerjalan,
    KebijakanTidakValid(String),
    /// The policy changed since it was read; carries the current one.
    VersiBerubah(Value),
    Sistem(KernelError),
}

impl From<KernelError> for GalatImpersonasi {
    fn from(e: KernelError) -> Self {
        Self::Sistem(e)
    }
}

fn db(ctx: &'static str) -> impl FnOnce(sqlx::Error) -> KernelError {
    move |e| KernelError::Internal(format!("{ctx}: {e}"))
}

/// A role or one account, as actor or as target.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
pub struct Pihak {
    pub tipe: String,
    #[serde(default)]
    pub peran: Option<String>,
    #[serde(default)]
    pub pengguna_id: Option<Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PelakuKebijakan {
    #[serde(flatten)]
    pub pihak: Pihak,
    #[serde(default = "yes")]
    pub aktif: bool,
    #[serde(default)]
    pub target: Vec<Pihak>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct KebijakanBaru {
    pub versi: i64,
    pub aktif: bool,
    pub wajib_alasan: bool,
    /// `None`: no limit.
    pub durasi_maks_menit: Option<i32>,
    #[serde(default)]
    pub pelaku: Vec<PelakuKebijakan>,
}

/// The caller of a request: account, session and, while impersonating, the id in the `imp` claim.
#[derive(Debug, Clone, Copy)]
pub struct Pemanggil {
    pub user_id: Uuid,
    pub sid: Option<Uuid>,
    pub impersonasi: Option<Uuid>,
}

#[derive(Debug, Clone, Default)]
pub struct Permintaan {
    pub pengguna_id: Option<Uuid>,
    pub peran: Option<String>,
    pub alasan: Option<String>,
}

/// One row of `impersonasi_sesi`.
#[derive(Debug, Clone)]
pub struct SesiImpersonasi {
    pub id: Uuid,
    pub family_id: Uuid,
    pub pelaku_id: Uuid,
    pub pelaku_nama: String,
    pub pelaku_email: String,
    pub pelaku_peran: String,
    pub sasaran_id: Uuid,
    pub sasaran_nama: String,
    pub sasaran_peran: String,
    pub alasan: Option<String>,
    pub sesi_asal_mulai: DateTime<Utc>,
    pub mulai: DateTime<Utc>,
    pub kedaluwarsa: Option<DateTime<Utc>>,
}

impl SesiImpersonasi {
    /// `None` once the actor or the target account is gone.
    fn from_row(r: &PgRow) -> Option<Self> {
        Some(Self {
            id: r.get("id"),
            family_id: r.get("family_id"),
            pelaku_id: r.get::<Option<Uuid>, _>("pelaku_id")?,
            pelaku_nama: r.get("pelaku_nama"),
            pelaku_email: r.get("pelaku_email"),
            pelaku_peran: r.get("pelaku_peran"),
            sasaran_id: r.get::<Option<Uuid>, _>("sasaran_id")?,
            sasaran_nama: r.get("sasaran_nama"),
            sasaran_peran: r.get("sasaran_peran"),
            alasan: r.get("alasan"),
            sesi_asal_mulai: r.get("sesi_asal_mulai"),
            mulai: r.get("mulai_pada"),
            kedaluwarsa: r.get("kedaluwarsa_pada"),
        })
    }

    /// State shown by the client (banner, `GET /v1/auth/me`).
    pub fn meta(&self) -> Value {
        json!({
            "aktif": true,
            "sesi_id": self.id,
            "pelaku": {
                "id": self.pelaku_id, "nama": self.pelaku_nama, "email": self.pelaku_email, "peran": self.pelaku_peran,
            },
            "sasaran": { "id": self.sasaran_id, "nama": self.sasaran_nama, "peran": self.sasaran_peran },
            "mulai_pada": self.mulai,
            "kedaluwarsa_pada": self.kedaluwarsa,
            "alasan": self.alasan,
        })
    }
}

const COLUMNS: &str = "id, family_id, pelaku_id, pelaku_nama, pelaku_email, pelaku_peran::text AS pelaku_peran,
    sasaran_id, sasaran_nama, sasaran_peran::text AS sasaran_peran, alasan, sesi_asal_mulai, mulai_pada,
    kedaluwarsa_pada";

/// Accounts `$1` (role `$2`) may act as, optionally only of role `$3` or only account `$4`.
const TARGETS: &str = "SELECT g.id, g.nama, g.email, g.peran::text AS peran, g.lembaga, g.kabupaten_kode
      FROM pengguna g
     WHERE g.status = 'AKTIF' AND g.peran <> 'ADMIN_SISTEM' AND g.id <> $1
       AND ($3::text IS NULL OR g.peran::text = $3)
       AND ($4::uuid IS NULL OR g.id = $4)
       AND ($2 = 'ADMIN_SISTEM' OR EXISTS (
             SELECT 1 FROM impersonasi_pelaku p JOIN impersonasi_target t ON t.pelaku_id = p.id
              WHERE p.aktif AND (p.pengguna_id = $1 OR p.peran::text = $2)
                AND (t.pengguna_id = g.id OR t.peran = g.peran)))
     ORDER BY g.peran, lower(g.nama), g.id LIMIT 1000";

struct Pengaturan {
    aktif: bool,
    wajib_alasan: bool,
    durasi: Option<i32>,
}

struct Pelaku {
    id: Uuid,
    peran: String,
}

fn invalid(text: impl Into<String>) -> GalatImpersonasi {
    GalatImpersonasi::KebijakanTidakValid(text.into())
}

/// One kind with exactly its own field, never ADMIN_SISTEM.
fn check_party(p: &Pihak) -> Result<Pihak, GalatImpersonasi> {
    match (p.tipe.as_str(), &p.peran, p.pengguna_id) {
        ("PERAN", Some(role), _) if ROLES.iter().any(|r| r.0 == role) => {
            Ok(Pihak { pengguna_id: None, ..p.clone() })
        }
        ("PERAN", Some(role), _) if role == ADMIN => {
            Err(invalid(format!("{ADMIN} tidak boleh menjadi pelaku maupun sasaran")))
        }
        ("PERAN", role, _) => Err(invalid(format!("peran {:?} tidak dikenal", role.as_deref().unwrap_or_default()))),
        ("PENGGUNA", _, Some(_)) => Ok(Pihak { peran: None, ..p.clone() }),
        ("PENGGUNA", _, None) => Err(invalid("id akun wajib diisi")),
        (other, _, _) => Err(invalid(format!("jenis {other:?} tidak dikenal (PERAN atau PENGGUNA)"))),
    }
}

fn check_policy(new: &KebijakanBaru) -> Result<Vec<PelakuKebijakan>, GalatImpersonasi> {
    if new.durasi_maks_menit.is_some_and(|m| !DURATION_MINUTES.contains(&m)) {
        return Err(invalid("durasi maksimal harus 5 sampai 1440 menit, atau kosong untuk tanpa batas"));
    }
    if new.pelaku.len() > MAX_ACTORS {
        return Err(invalid(format!("maksimal {MAX_ACTORS} pelaku")));
    }
    let mut actors = HashSet::new();
    new.pelaku
        .iter()
        .map(|p| {
            let pihak = check_party(&p.pihak)?;
            if !actors.insert(pihak.clone()) {
                return Err(invalid("pelaku duplikat"));
            }
            if p.target.len() > MAX_TARGETS {
                return Err(invalid(format!("maksimal {MAX_TARGETS} sasaran per pelaku")));
            }
            let target = p.target.iter().map(check_party).collect::<Result<Vec<_>, _>>()?;
            if target.iter().collect::<HashSet<_>>().len() != target.len() {
                return Err(invalid("sasaran duplikat untuk satu pelaku"));
            }
            Ok(PelakuKebijakan { pihak, aktif: p.aktif, target })
        })
        .collect()
}

/// Policy as written to the audit trail: account ids instead of names and e-mail addresses.
fn snapshot(policy: &Value) -> Value {
    let party = |p: &Value| {
        let id = p["peran"].as_str().or(p["pengguna_id"].as_str()).unwrap_or_default();
        json!(format!("{}:{id}", p["tipe"].as_str().unwrap_or_default()))
    };
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let actors: Vec<Value> = list(&policy["pelaku"])
        .iter()
        .map(|p| json!({ "pelaku": party(p), "aktif": p["aktif"], "target": list(&p["target"]).iter().map(party).collect::<Vec<_>>() }))
        .collect();
    json!({
        "aktif": policy["aktif"], "wajib_alasan": policy["wajib_alasan"], "versi": policy["versi"],
        "durasi_maks_menit": policy["durasi_maks_menit"], "pelaku": actors,
    })
}

async fn revoke_family(tx: &mut Transaction<'_, Postgres>, family: Uuid) -> Result<(), KernelError> {
    sqlx::query("UPDATE refresh_tokens SET revoked_at = NOW() WHERE family_id = $1 AND revoked_at IS NULL")
        .bind(family)
        .execute(&mut **tx)
        .await
        .map_err(db("cabut sesi"))?;
    Ok(())
}

/// Close a running record and its session; `None` when it has already ended.
async fn close(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    reason: &str,
) -> Result<Option<(Option<Uuid>, Option<Uuid>, Uuid)>, KernelError> {
    let row = sqlx::query(
        "UPDATE impersonasi_sesi SET berakhir_pada = NOW(), alasan_berakhir = $2
          WHERE id = $1 AND berakhir_pada IS NULL RETURNING pelaku_id, sasaran_id, family_id",
    )
    .bind(id)
    .bind(reason)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db("akhiri impersonasi"))?;
    let Some(row) = row else { return Ok(None) };
    let family: Uuid = row.get("family_id");
    revoke_family(tx, family).await?;
    Ok(Some((row.get("pelaku_id"), row.get("sasaran_id"), family)))
}

impl PgAuthOps {
    pub async fn impersonation_policy(&self) -> Result<Value, KernelError> {
        let party = |alias: &str| {
            format!(
                "'tipe', {alias}.tipe, 'peran', {alias}.peran, 'pengguna_id', {alias}.pengguna_id,
                 'pengguna_nama', u.nama, 'pengguna_email', u.email, 'pengguna_peran', u.peran"
            )
        };
        let sql = format!(
            "SELECT jsonb_build_object(
                'aktif', COALESCE(k.aktif, TRUE), 'wajib_alasan', COALESCE(k.wajib_alasan, TRUE),
                'durasi_maks_menit', CASE WHEN k.id IS NULL THEN {DEFAULT_MINUTES} ELSE k.durasi_maks_menit END,
                'versi', COALESCE(k.versi, 0), 'diperbarui_pada', k.diperbarui_pada,
                'diperbarui_oleh', k.diperbarui_oleh,
                'diperbarui_oleh_nama', (SELECT nama FROM pengguna WHERE id = k.diperbarui_oleh),
                'pelaku', COALESCE((
                    SELECT jsonb_agg(jsonb_build_object({}, 'aktif', p.aktif, 'target', COALESCE((
                               SELECT jsonb_agg(jsonb_build_object({}) ORDER BY t.tipe DESC, t.peran, lower(u.nama), t.id)
                                 FROM impersonasi_target t LEFT JOIN pengguna u ON u.id = t.pengguna_id
                                WHERE t.pelaku_id = p.id), '[]')) ORDER BY p.dibuat_pada, p.id)
                      FROM impersonasi_pelaku p LEFT JOIN pengguna u ON u.id = p.pengguna_id), '[]'))
               FROM (SELECT 1) satu LEFT JOIN impersonasi_kebijakan k ON k.id = 1",
            party("p"),
            party("t"),
        );
        sqlx::query_scalar(&sql).fetch_one(&self.pool).await.map_err(db("baca kebijakan impersonasi"))
    }

    /// Replace the whole policy. Returns it with the sessions it no longer allows, which are closed at once.
    pub async fn save_impersonation_policy(
        &self,
        actor: Uuid,
        new: &KebijakanBaru,
        asal: &Asal,
    ) -> Result<(Value, Vec<SesiImpersonasi>), GalatImpersonasi> {
        let actors = check_policy(new)?;
        let accounts: Vec<Uuid> = actors
            .iter()
            .flat_map(|p| p.target.iter().chain([&p.pihak]))
            .filter_map(|p| p.pengguna_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let usable: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pengguna WHERE id = ANY($1) AND peran <> 'ADMIN_SISTEM'")
            .bind(&accounts)
            .fetch_one(&self.pool)
            .await
            .map_err(db("periksa akun kebijakan"))?;
        if usable != accounts.len() as i64 {
            return Err(invalid(format!("ada akun yang tidak ditemukan atau berperan {ADMIN}")));
        }

        let before = self.impersonation_policy().await?;
        let mut tx = self.pool.begin().await.map_err(db("mulai simpan kebijakan"))?;
        // Matches no row, or conflicts, exactly when somebody else saved in between.
        let saved = sqlx::query(
            "INSERT INTO impersonasi_kebijakan AS k
                    (id, aktif, wajib_alasan, durasi_maks_menit, versi, diperbarui_pada, diperbarui_oleh)
             SELECT 1, $1, $2, $3, 1, NOW(), $4
              WHERE $5 = 0 OR EXISTS (SELECT 1 FROM impersonasi_kebijakan WHERE id = 1)
             ON CONFLICT (id) DO UPDATE
                SET aktif = EXCLUDED.aktif, wajib_alasan = EXCLUDED.wajib_alasan,
                    durasi_maks_menit = EXCLUDED.durasi_maks_menit, versi = k.versi + 1,
                    diperbarui_pada = NOW(), diperbarui_oleh = EXCLUDED.diperbarui_oleh
              WHERE k.versi = $5",
        )
        .bind(new.aktif)
        .bind(new.wajib_alasan)
        .bind(new.durasi_maks_menit)
        .bind(actor)
        .bind(new.versi)
        .execute(&mut *tx)
        .await
        .map_err(db("simpan kebijakan"))?;
        if saved.rows_affected() == 0 {
            drop(tx);
            return Err(GalatImpersonasi::VersiBerubah(self.impersonation_policy().await?));
        }
        sqlx::query("DELETE FROM impersonasi_pelaku").execute(&mut *tx).await.map_err(db("hapus pelaku lama"))?;
        for p in &actors {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO impersonasi_pelaku (tipe, peran, pengguna_id, aktif, dibuat_pada)
                 VALUES ($1, $2::peran, $3, $4, clock_timestamp()) RETURNING id",
            )
            .bind(&p.pihak.tipe)
            .bind(&p.pihak.peran)
            .bind(p.pihak.pengguna_id)
            .bind(p.aktif)
            .fetch_one(&mut *tx)
            .await
            .map_err(db("simpan pelaku"))?;
            for t in &p.target {
                sqlx::query("INSERT INTO impersonasi_target (pelaku_id, tipe, peran, pengguna_id) VALUES ($1, $2, $3::peran, $4)")
                    .bind(id)
                    .bind(&t.tipe)
                    .bind(&t.peran)
                    .bind(t.pengguna_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db("simpan sasaran"))?;
            }
        }
        tx.commit().await.map_err(db("simpan kebijakan"))?;

        let after = self.impersonation_policy().await?;
        self.audit(AuditWriteEvent {
            ip: asal.ip.clone(),
            user_agent: asal.user_agent.clone(),
            sebelum: Some(snapshot(&before)),
            sesudah: Some(snapshot(&after)),
            ..AuditWriteEvent::baru(Some(actor), "IMPERSONASI_KEBIJAKAN_UBAH", "impersonasi_kebijakan", "1")
        })
        .await?;

        let running = sqlx::query(&format!("SELECT {COLUMNS} FROM impersonasi_sesi WHERE berakhir_pada IS NULL"))
            .fetch_all(&self.pool)
            .await
            .map_err(db("sesi impersonasi berjalan"))?;
        let mut closed = Vec::new();
        for rec in running.iter().filter_map(SesiImpersonasi::from_row) {
            if self.close_if_invalid(&rec).await? {
                closed.push(rec);
            }
        }
        Ok((after, closed))
    }

    async fn audit(&self, event: AuditWriteEvent) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(db("mulai audit"))?;
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(db("simpan audit"))
    }

    async fn settings(&self) -> Result<Pengaturan, KernelError> {
        let row = sqlx::query("SELECT aktif, wajib_alasan, durasi_maks_menit FROM impersonasi_kebijakan WHERE id = 1")
            .fetch_optional(&self.pool)
            .await
            .map_err(db("baca pengaturan impersonasi"))?;
        Ok(row.map_or(Pengaturan { aktif: true, wajib_alasan: true, durasi: Some(DEFAULT_MINUTES) }, |r| Pengaturan {
            aktif: r.get("aktif"),
            wajib_alasan: r.get("wajib_alasan"),
            durasi: r.get("durasi_maks_menit"),
        }))
    }

    /// The running record of this session.
    pub async fn impersonation_of(&self, caller: Pemanggil) -> Result<Option<SesiImpersonasi>, KernelError> {
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM impersonasi_sesi
              WHERE id = $1 AND family_id = $2 AND sasaran_id = $3 AND berakhir_pada IS NULL"
        ))
        .bind(caller.impersonasi)
        .bind(caller.sid)
        .bind(caller.user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("baca impersonasi"))?;
        Ok(row.as_ref().and_then(SesiImpersonasi::from_row))
    }

    /// Record behind a token that may still be used. One that expired, or whose accounts or policy no longer
    /// allow it, is closed here.
    pub async fn check_impersonation(&self, caller: Pemanggil) -> Result<Option<SesiImpersonasi>, KernelError> {
        let Some(rec) = self.impersonation_of(caller).await? else { return Ok(None) };
        Ok(if self.close_if_invalid(&rec).await? { None } else { Some(rec) })
    }

    async fn close_if_invalid(&self, rec: &SesiImpersonasi) -> Result<bool, KernelError> {
        let reason = if rec.kedaluwarsa.is_some_and(|at| at <= Utc::now()) {
            "KEDALUWARSA"
        } else if !self.settings().await?.aktif {
            "KEBIJAKAN"
        } else {
            let active: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pengguna WHERE id = ANY($1) AND status = 'AKTIF'")
                .bind([rec.pelaku_id, rec.sasaran_id])
                .fetch_one(&self.pool)
                .await
                .map_err(db("periksa akun impersonasi"))?;
            let actor = self.active_account(rec.pelaku_id).await?;
            match actor {
                Some(actor) if active == 2 => {
                    if !self.targets(&actor, None, Some(rec.sasaran_id)).await?.is_empty() {
                        return Ok(false);
                    }
                    "KEBIJAKAN"
                }
                _ => "DICABUT",
            }
        };
        self.end_impersonation(rec.id, reason, None, &Asal::default()).await?;
        Ok(true)
    }

    /// End a running impersonation and its session. `admin` is set when somebody ends it by force; otherwise the
    /// acting account is recorded. Returns the session id, `None` when it is not running.
    pub async fn end_impersonation(
        &self,
        id: Uuid,
        reason: &str,
        admin: Option<Uuid>,
        asal: &Asal,
    ) -> Result<Option<Uuid>, KernelError> {
        let mut tx = self.pool.begin().await.map_err(db("mulai akhiri impersonasi"))?;
        let Some((actor, target, family)) = close(&mut tx, id, reason).await? else { return Ok(None) };
        let action = if admin.is_some() { "IMPERSONASI_DIAKHIRI" } else { "IMPERSONASI_BERAKHIR" };
        let event = AuditWriteEvent {
            ip: asal.ip.clone(),
            user_agent: asal.user_agent.clone(),
            metadata: Some(json!({ "sesi_id": id, "sebab": reason, "pelaku_id": actor, "sasaran_id": target })),
            ..AuditWriteEvent::baru(admin.or(actor), action, "impersonasi_sesi", id.to_string())
        };
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(db("akhiri impersonasi"))?;
        Ok(Some(family))
    }

    async fn active_account(&self, id: Uuid) -> Result<Option<Pelaku>, KernelError> {
        let role: Option<String> =
            sqlx::query_scalar("SELECT peran::text FROM pengguna WHERE id = $1 AND status = 'AKTIF'")
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(db("baca pelaku"))?;
        Ok(role.map(|peran| Pelaku { id, peran }))
    }

    /// The account really acting, and the running record when the caller is already impersonating.
    async fn actor(&self, caller: Pemanggil) -> Result<Option<(Pelaku, Option<SesiImpersonasi>)>, KernelError> {
        let running = match caller.impersonasi {
            Some(_) => match self.impersonation_of(caller).await? {
                Some(rec) => Some(rec),
                None => return Ok(None),
            },
            None => None,
        };
        let id = running.as_ref().map_or(caller.user_id, |r| r.pelaku_id);
        Ok(self.active_account(id).await?.map(|a| (a, running)))
    }

    async fn targets(&self, actor: &Pelaku, role: Option<&str>, id: Option<Uuid>) -> Result<Vec<PgRow>, KernelError> {
        sqlx::query(TARGETS)
            .bind(actor.id)
            .bind(&actor.peran)
            .bind(role)
            .bind(id)
            .fetch_all(&self.pool)
            .await
            .map_err(db("daftar sasaran impersonasi"))
    }

    /// Whom the caller may act as. Having no right is an answer (`boleh: false`), not an error.
    pub async fn impersonation_targets(&self, caller: Pemanggil) -> Result<Value, KernelError> {
        let settings = self.settings().await?;
        let mut allowed = false;
        let mut roles = Vec::new();
        if settings.aktif
            && let Some((actor, _)) = self.actor(caller).await?
        {
            allowed = actor.peran == ADMIN
                || sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM impersonasi_pelaku
                                     WHERE aktif AND (pengguna_id = $1 OR peran::text = $2))",
                )
                .bind(actor.id)
                .bind(&actor.peran)
                .fetch_one(&self.pool)
                .await
                .map_err(db("hak impersonasi"))?;
            let rows = self.targets(&actor, None, None).await?;
            for (role, label, layer) in ROLES {
                let accounts: Vec<Value> = rows
                    .iter()
                    .filter(|r| r.get::<String, _>("peran") == *role)
                    .map(|r| {
                        json!({
                            "id": r.get::<Uuid, _>("id"),
                            "nama": r.get::<String, _>("nama"),
                            "email": r.get::<String, _>("email"),
                            "lembaga": r.get::<Option<String>, _>("lembaga").unwrap_or_default(),
                            "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
                        })
                    })
                    .collect();
                if !accounts.is_empty() {
                    roles.push(json!({ "peran": role, "label": label, "lapis": layer, "akun": accounts }));
                }
            }
        }
        Ok(json!({
            "boleh": allowed, "aktif": settings.aktif, "wajib_alasan": settings.wajib_alasan,
            "durasi_maks_menit": settings.durasi, "peran": roles,
        }))
    }

    async fn choose_target(&self, actor: &Pelaku, wanted: &Permintaan) -> Result<Uuid, GalatImpersonasi> {
        if let Some(id) = wanted.pengguna_id {
            if self.active_account(id).await?.is_none() {
                return Err(GalatImpersonasi::SasaranTidakAda);
            }
            let rows = self.targets(actor, None, Some(id)).await?;
            return rows.first().map(|r| r.get("id")).ok_or(GalatImpersonasi::Ditolak);
        }
        let Some(role) = wanted.peran.as_deref() else { return Err(GalatImpersonasi::SasaranWajib) };
        if role == ADMIN {
            return Err(GalatImpersonasi::Ditolak);
        }
        match self.targets(actor, Some(role), None).await?.as_slice() {
            [one] => Ok(one.get("id")),
            [] if actor.peran == ADMIN => Err(GalatImpersonasi::SasaranTidakAda),
            [] => Err(GalatImpersonasi::Ditolak),
            _ => Err(GalatImpersonasi::SasaranAmbigu),
        }
    }

    /// Start acting as another account, or switch when already doing so. The caller's session is replaced by the
    /// returned one, whose refresh token is stored as `new_hash`. Also returns the session it replaced.
    pub async fn start_impersonation(
        &self,
        caller: Pemanggil,
        wanted: &Permintaan,
        new_hash: &str,
        ttl_hours: i64,
        asal: &Asal,
    ) -> Result<(SesiImpersonasi, Option<Uuid>), GalatImpersonasi> {
        let (actor, running) = self.actor(caller).await?.ok_or(GalatImpersonasi::Ditolak)?;
        let settings = self.settings().await?;
        let reason = wanted.alasan.as_deref().map(str::trim).filter(|r| !r.is_empty());
        let target = if !settings.aktif {
            Err(GalatImpersonasi::Nonaktif)
        } else if settings.wajib_alasan && reason.is_none() {
            return Err(GalatImpersonasi::AlasanWajib);
        } else if reason.is_some_and(|r| r.chars().count() > MAX_REASON) {
            return Err(GalatImpersonasi::AlasanTerlaluPanjang);
        } else {
            self.choose_target(&actor, wanted).await
        };
        let target = match target {
            Ok(id) => id,
            Err(GalatImpersonasi::Sistem(e)) => return Err(e.into()),
            Err(refused) => {
                let subject = wanted.pengguna_id.map(|id| id.to_string()).or_else(|| wanted.peran.clone());
                self.audit(AuditWriteEvent {
                    hasil: "DITOLAK".into(),
                    ip: asal.ip.clone(),
                    user_agent: asal.user_agent.clone(),
                    metadata: Some(json!({ "alasan_ditolak": format!("{refused:?}") })),
                    ..AuditWriteEvent::baru(
                        Some(actor.id),
                        "IMPERSONASI_MULAI",
                        "pengguna",
                        subject.unwrap_or_else(|| actor.id.to_string()),
                    )
                })
                .await?;
                return Err(refused);
            }
        };

        let now = Utc::now();
        let mut tx = self.pool.begin().await.map_err(db("mulai impersonasi"))?;
        let replaced = match &running {
            Some(rec) => {
                close(&mut tx, rec.id, "BERGANTI").await?.ok_or(GalatImpersonasi::TidakBerjalan)?;
                Some(rec.family_id)
            }
            None => caller.sid,
        };
        let origin_started: Option<DateTime<Utc>> = match &running {
            Some(rec) => Some(rec.sesi_asal_mulai),
            None => sqlx::query_scalar("SELECT MIN(session_started_at) FROM refresh_tokens WHERE family_id = $1 AND user_id = $2")
                .bind(caller.sid)
                .bind(actor.id)
                .fetch_one(&mut *tx)
                .await
                .map_err(db("awal sesi asal"))?,
        };
        if running.is_none()
            && let Some(sid) = caller.sid
        {
            revoke_family(&mut tx, sid).await?;
        }
        let row = sqlx::query(&format!(
            "INSERT INTO impersonasi_sesi
                    (pelaku_id, pelaku_nama, pelaku_email, pelaku_peran, sasaran_id, sasaran_nama, sasaran_email,
                     sasaran_peran, alasan, family_id, sesi_asal_mulai, mulai_pada, kedaluwarsa_pada, ip, user_agent)
             SELECT p.id, p.nama, p.email, p.peran, s.id, s.nama, s.email, s.peran, $3, $4, $5, $6, $7, $8, $9
               FROM pengguna p, pengguna s WHERE p.id = $1 AND s.id = $2
             RETURNING {COLUMNS}"
        ))
        .bind(actor.id)
        .bind(target)
        .bind(reason)
        .bind(Uuid::new_v4())
        .bind(origin_started.unwrap_or(now))
        .bind(now)
        .bind(settings.durasi.map(|m| now + Duration::minutes(m.into())))
        .bind(&asal.ip)
        .bind(&asal.user_agent)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db("simpan impersonasi"))?;
        let rec = row.as_ref().and_then(SesiImpersonasi::from_row).ok_or(GalatImpersonasi::SasaranTidakAda)?;
        let token = TokenBaru {
            user_id: rec.sasaran_id,
            family_id: rec.family_id,
            hash: new_hash,
            mulai: now,
            ttl_hours,
            impersonasi: Some((rec.id, rec.kedaluwarsa)),
        };
        simpan_token(&mut tx, token, asal).await?;
        let action = if running.is_some() { "IMPERSONASI_GANTI" } else { "IMPERSONASI_MULAI" };
        let event = AuditWriteEvent {
            ip: asal.ip.clone(),
            user_agent: asal.user_agent.clone(),
            metadata: Some(json!({
                "sesi_id": rec.id, "sasaran_peran": rec.sasaran_peran, "sasaran_nama": rec.sasaran_nama,
                "alasan": rec.alasan, "kedaluwarsa_pada": rec.kedaluwarsa,
                "sesi_sebelumnya": running.as_ref().map(|r| r.id),
            })),
            ..AuditWriteEvent::baru(Some(actor.id), action, "pengguna", rec.sasaran_id.to_string())
        };
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(db("mulai impersonasi"))?;
        Ok((rec, replaced))
    }

    /// Back to the own account without signing in again: the running record is the proof. Returns the ended record
    /// and the id of the new session of the acting account.
    pub async fn stop_impersonation(
        &self,
        caller: Pemanggil,
        new_hash: &str,
        ttl_hours: i64,
        asal: &Asal,
    ) -> Result<(SesiImpersonasi, Uuid), GalatImpersonasi> {
        let rec = self.impersonation_of(caller).await?.ok_or(GalatImpersonasi::TidakBerjalan)?;
        if self.active_account(rec.pelaku_id).await?.is_none() {
            self.end_impersonation(rec.id, "DICABUT", None, asal).await?;
            return Err(GalatImpersonasi::Ditolak);
        }
        let mut tx = self.pool.begin().await.map_err(db("mulai berhenti impersonasi"))?;
        close(&mut tx, rec.id, "STOP").await?.ok_or(GalatImpersonasi::TidakBerjalan)?;
        let family_id = Uuid::new_v4();
        let token = TokenBaru {
            user_id: rec.pelaku_id,
            family_id,
            hash: new_hash,
            mulai: rec.sesi_asal_mulai,
            ttl_hours,
            impersonasi: None,
        };
        simpan_token(&mut tx, token, asal).await?;
        let event = AuditWriteEvent {
            ip: asal.ip.clone(),
            user_agent: asal.user_agent.clone(),
            metadata: Some(json!({
                "sesi_id": rec.id, "sasaran_peran": rec.sasaran_peran,
                "lama_detik": (Utc::now() - rec.mulai).num_seconds(),
            })),
            ..AuditWriteEvent::baru(Some(rec.pelaku_id), "IMPERSONASI_BERHENTI", "pengguna", rec.sasaran_id.to_string())
        };
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(db("berhenti impersonasi"))?;
        Ok((rec, family_id))
    }

    /// Impersonations, newest first, starting after `after`. One whose session ended another way (forced sign-out,
    /// password change of the target) counts as revoked.
    pub async fn impersonation_history(
        &self,
        only_running: bool,
        after: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    ) -> Result<Vec<RiwayatImpersonasi>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, mulai_pada, user_agent, jsonb_build_object(
                    'id', id,
                    'pelaku', jsonb_build_object('id', pelaku_id, 'nama', pelaku_nama, 'email', pelaku_email, 'peran', pelaku_peran),
                    'sasaran', jsonb_build_object('id', sasaran_id, 'nama', sasaran_nama, 'email', sasaran_email, 'peran', sasaran_peran),
                    'alasan', alasan, 'mulai_pada', mulai_pada, 'kedaluwarsa_pada', kedaluwarsa_pada, 'ip', ip, 'aktif', hidup,
                    'berakhir_pada', CASE WHEN hidup THEN NULL ELSE COALESCE(berakhir_pada,
                        CASE WHEN kedaluwarsa_pada <= NOW() THEN kedaluwarsa_pada END, dicabut, habis, mulai_pada) END,
                    'alasan_berakhir', CASE WHEN hidup THEN NULL ELSE COALESCE(alasan_berakhir,
                        CASE WHEN kedaluwarsa_pada <= NOW() OR dicabut IS NULL THEN 'KEDALUWARSA' ELSE 'DICABUT' END) END) AS isi
               FROM (SELECT s.*, t.dicabut, t.habis,
                            s.berakhir_pada IS NULL AND (s.kedaluwarsa_pada IS NULL OR s.kedaluwarsa_pada > NOW())
                                AND COALESCE(t.ada, FALSE) AS hidup
                       FROM impersonasi_sesi s
                       CROSS JOIN LATERAL (
                            SELECT BOOL_OR(revoked_at IS NULL AND expires_at > NOW()) AS ada,
                                   MAX(revoked_at) FILTER (WHERE rotated_at IS NULL) AS dicabut,
                                   MAX(expires_at) AS habis
                              FROM refresh_tokens r WHERE r.family_id = s.family_id) t
                      WHERE $1::timestamptz IS NULL OR (s.mulai_pada, s.id) < ($1, $2::uuid)) x
              WHERE hidup OR NOT $3
              ORDER BY mulai_pada DESC, id DESC LIMIT $4",
        )
        .bind(after.map(|a| a.0))
        .bind(after.map(|a| a.1))
        .bind(only_running)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(db("riwayat impersonasi"))?;
        Ok(rows
            .into_iter()
            .map(|r| RiwayatImpersonasi {
                id: r.get("id"),
                mulai: r.get("mulai_pada"),
                user_agent: r.get("user_agent"),
                isi: r.get("isi"),
            })
            .collect())
    }

    /// Safety net: every change requested while impersonating leaves a trace, also a refused one.
    pub async fn record_impersonated_request(
        &self,
        event: AuditWriteEvent,
    ) -> Result<(), KernelError> {
        self.audit(event).await
    }
}

#[derive(Debug, Clone)]
pub struct RiwayatImpersonasi {
    pub id: Uuid,
    pub mulai: DateTime<Utc>,
    pub user_agent: Option<String>,
    /// The row as the API returns it, without the device name.
    pub isi: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(value: Value) -> Result<Vec<PelakuKebijakan>, GalatImpersonasi> {
        let mut base = json!({ "versi": 0, "aktif": true, "wajib_alasan": true, "durasi_maks_menit": null });
        base.as_object_mut().unwrap().extend(value.as_object().unwrap().clone());
        check_policy(&serde_json::from_value(base).unwrap())
    }

    #[test]
    fn a_policy_names_known_parties_once_and_never_the_administrator() {
        let actor = |target: Value| json!({ "tipe": "PERAN", "peran": "MANAJER_DATA", "target": target });
        let ops = json!({ "tipe": "PERAN", "peran": "OPS_MAHASISWA" });
        let ok = policy(json!({ "pelaku": [actor(json!([ops]))] })).unwrap();
        assert!(ok[0].aktif, "an actor without `aktif` is active");
        for bad in [
            json!({ "durasi_maks_menit": 4 }),
            json!({ "pelaku": [actor(json!([])), actor(json!([]))] }),
            json!({ "pelaku": [actor(json!([ops, ops]))] }),
            json!({ "pelaku": [actor(json!([{ "tipe": "PERAN", "peran": "ADMIN_SISTEM" }]))] }),
            json!({ "pelaku": [{ "tipe": "PERAN", "peran": "TIDAK_ADA" }] }),
            json!({ "pelaku": [{ "tipe": "PENGGUNA" }] }),
            json!({ "pelaku": [{ "tipe": "LAIN", "peran": "MANAJER_DATA" }] }),
        ] {
            assert!(policy(bad.clone()).is_err(), "{bad}");
        }
    }
}
