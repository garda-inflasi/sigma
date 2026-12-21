//! Interventions: the board, tiered approvals, bulk actions and the cards that alerts open by themselves.
//!
//! Every write locks the card first and the approval request after it, so a move and a decision cannot cross.

use chrono::{DateTime, Utc};
use intervensi::papan::{self, Halangan, Tahap};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_11_16::PgOps1116;
use crate::ops_secondary::CakupanPeran;

type Tx<'a> = Transaction<'a, Postgres>;

const MAKS_JUDUL: usize = 255;
const MAKS_PERSETUJUAN: i64 = 200;
/// Holds every permission, so it is kept from approving by dragging a card.
const PERAN_ADMIN: &str = "ADMIN_SISTEM";
const PERAN_PENANGGUNG_JAWAB: &str = "MANAJER_PROGRAM";

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

fn tidak_ada() -> KernelError {
    KernelError::NotFound("Kartu intervensi tidak ditemukan".into())
}

/// Who acts, and where they may act.
#[derive(Debug, Clone)]
pub struct Pelaku {
    pub id: Uuid,
    pub principal: Principal,
    pub cakupan: CakupanPeran,
}

#[derive(Debug, Clone)]
pub struct KartuBaru {
    pub siklus: String,
    pub judul: String,
    pub deskripsi: String,
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub prioritas: String,
    pub tenggat: DateTime<Utc>,
    pub ews_alert_id: Option<i64>,
    pub penanggung_jawab: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AksiKartu {
    Tugaskan,
    Eskalasi,
}

/// A locked card.
struct Kartu {
    id: Uuid,
    siklus: String,
    tahap: String,
    urutan: i32,
    versi: i32,
    kabupaten: String,
    selesai: bool,
    dieskalasi: bool,
}

const SQL_PERSETUJUAN: &str = "
    SELECT to_jsonb(t) FROM (
        SELECT p.id::text AS id, p.intervensi_id::text AS intervensi_id, i.judul AS kartu_judul, i.tahap AS kartu_tahap,
               p.jenis, p.tahap_tujuan, p.status, p.langkah_kini,
               COALESCE((SELECT l.izin_dibutuhkan FROM intervensi_persetujuan_langkah l
                          WHERE l.persetujuan_id = p.id AND l.urutan = p.langkah_kini), 'intervensi.setujui') AS izin_langkah_kini,
               p.diajukan_oleh::text AS diajukan_oleh_id, u.nama AS diajukan_oleh_nama, p.diajukan_pada, p.selesai_pada,
               p.catatan,
               COALESCE((SELECT jsonb_agg(jsonb_build_object(
                                    'urutan', l.urutan, 'label', l.label, 'izin_dibutuhkan', l.izin_dibutuhkan,
                                    'keputusan', l.keputusan, 'oleh_id', l.oleh::text, 'oleh_nama', o.nama,
                                    'waktu', l.waktu, 'catatan', l.catatan) ORDER BY l.urutan)
                           FROM intervensi_persetujuan_langkah l LEFT JOIN pengguna o ON o.id = l.oleh
                          WHERE l.persetujuan_id = p.id), '[]'::jsonb) AS langkah
          FROM intervensi_persetujuan p
          JOIN intervensi i ON i.id = p.intervensi_id
          LEFT JOIN pengguna u ON u.id = p.diajukan_oleh
         WHERE ($1::text IS NULL OR p.status = $1) AND ($2::bigint IS NULL OR p.id = $2)
         ORDER BY p.diajukan_pada DESC, p.id DESC LIMIT $3) t";

async fn kunci(tx: &mut Tx<'_>, id: Uuid) -> Result<Option<Kartu>, KernelError> {
    let r = sqlx::query(
        "SELECT siklus::text AS siklus, tahap, urutan, versi, kabupaten_kode, selesai_pada IS NOT NULL AS selesai,
                dieskalasi_pada IS NOT NULL AS dieskalasi
           FROM intervensi WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("intervensi_kunci", e))?;
    Ok(r.map(|r| Kartu {
        id,
        siklus: r.get("siklus"),
        tahap: r.get("tahap"),
        urutan: r.get("urutan"),
        versi: r.get("versi"),
        kabupaten: r.get("kabupaten_kode"),
        selesai: r.get("selesai"),
        dieskalasi: r.get("dieskalasi"),
    }))
}

/// Locks a card the caller may work on; one outside their scope counts as missing.
async fn kunci_dalam_cakupan(tx: &mut Tx<'_>, id: Uuid, cakupan: &CakupanPeran) -> Result<Kartu, KernelError> {
    match kunci(tx, id).await? {
        Some(k) if cakupan.allows_entry(Some(&k.kabupaten), None) => Ok(k),
        _ => Err(tidak_ada()),
    }
}

/// Stages of one cycle, in order.
async fn tahap_siklus(tx: &mut Tx<'_>, siklus: &str) -> Result<Vec<Tahap>, KernelError> {
    let rows: Vec<(String, String, i32, String)> = sqlx::query_as(
        "SELECT kode_tahap, label, urutan, izin_dibutuhkan FROM tahap_intervensi_def WHERE siklus::text = $1 ORDER BY urutan",
    )
    .bind(siklus)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| map_db("intervensi_tahap", e))?;
    Ok(rows.into_iter().map(|(kode, label, urutan, izin)| Tahap { kode, label, urutan, izin }).collect())
}

async fn riwayat(
    tx: &mut Tx<'_>,
    id: Uuid,
    aksi: &str,
    dari: Option<&str>,
    ke: Option<&str>,
    oleh: Option<Uuid>,
    alasan: &str,
) -> Result<(), KernelError> {
    sqlx::query("INSERT INTO intervensi_riwayat (intervensi_id, aksi, dari, ke, oleh, alasan) VALUES ($1, $2, $3, $4, $5, $6)")
        .bind(id)
        .bind(aksi)
        .bind(dari)
        .bind(ke)
        .bind(oleh)
        .bind(alasan)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| map_db("intervensi_riwayat", e))
}

/// Puts a locked card at `posisi` of a column, renumbers that column and returns the new version.
async fn pindahkan(
    tx: &mut Tx<'_>,
    k: &Kartu,
    tahap: &str,
    posisi: usize,
    penutup: bool,
    oleh: Uuid,
    alasan: &str,
) -> Result<i32, KernelError> {
    let mut kolom: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM intervensi WHERE siklus::text = $1 AND tahap = $2 AND id <> $3
          ORDER BY urutan, dibuat_pada, id FOR UPDATE",
    )
    .bind(&k.siklus)
    .bind(tahap)
    .bind(k.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| map_db("intervensi_kolom", e))?;
    kolom.insert(posisi.min(kolom.len()), k.id);

    let versi = sqlx::query_scalar(
        "UPDATE intervensi
            SET tahap_sejak = CASE WHEN tahap <> $2 THEN NOW() ELSE tahap_sejak END, tahap = $2, versi = versi + 1,
                selesai_pada = CASE WHEN $3 THEN COALESCE(selesai_pada, NOW()) END
          WHERE id = $1 RETURNING versi",
    )
    .bind(k.id)
    .bind(tahap)
    .bind(penutup)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| map_db("intervensi_pindah", e))?;
    sqlx::query(
        "UPDATE intervensi i SET urutan = b.posisi - 1 FROM unnest($1::uuid[]) WITH ORDINALITY AS b (id, posisi)
          WHERE i.id = b.id AND i.urutan <> b.posisi - 1",
    )
    .bind(&kolom)
    .execute(&mut **tx)
    .await
    .map_err(|e| map_db("intervensi_urutan", e))?;
    if k.tahap != tahap {
        riwayat(tx, k.id, "PINDAH_TAHAP", Some(&k.tahap), Some(tahap), Some(oleh), alasan).await?;
    }
    Ok(versi)
}

enum Permintaan<'a> {
    PindahTahap(&'a str),
    Eskalasi,
}

/// Opens an approval request with the steps of every approval stage between the card and its target. `None` when an
/// escalation has nothing to wait for: no active flow, or a request that is still open.
async fn buka_persetujuan(
    tx: &mut Tx<'_>,
    k: &Kartu,
    minta: Permintaan<'_>,
    oleh: Uuid,
    catatan: &str,
) -> Result<Option<(i64, usize)>, KernelError> {
    let terbuka: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM intervensi_persetujuan WHERE intervensi_id = $1 AND status = 'MENUNGGU')",
    )
    .bind(k.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| map_db("persetujuan_terbuka", e))?;
    let (jenis, tujuan) = match minta {
        Permintaan::PindahTahap(_) if terbuka => {
            return Err(KernelError::Conflict("Kartu masih memiliki permintaan persetujuan yang menunggu".into()));
        }
        Permintaan::Eskalasi if terbuka => return Ok(None),
        Permintaan::PindahTahap(t) => ("PINDAH_TAHAP", Some(t)),
        Permintaan::Eskalasi => ("ESKALASI", None),
    };
    let langkah: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT a.kode, l.label, l.izin_dibutuhkan
           FROM alur_persetujuan a
           JOIN alur_persetujuan_langkah l ON l.alur_kode = a.kode
           LEFT JOIN tahap_intervensi_def d ON d.siklus = a.siklus AND d.kode_tahap = a.tahap_tujuan
           LEFT JOIN tahap_intervensi_def asal ON asal.siklus::text = $2 AND asal.kode_tahap = $3
           LEFT JOIN tahap_intervensi_def tujuan ON tujuan.siklus::text = $2 AND tujuan.kode_tahap = $4
          WHERE a.aktif AND a.jenis = $1
            AND ($1 = 'ESKALASI' OR (a.siklus::text = $2 AND d.urutan > asal.urutan AND d.urutan <= tujuan.urutan))
          ORDER BY d.urutan, a.kode, l.urutan",
    )
    .bind(jenis)
    .bind(&k.siklus)
    .bind(&k.tahap)
    .bind(tujuan)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| map_db("persetujuan_langkah", e))?;
    let Some((alur, ..)) = langkah.last() else {
        return match tujuan {
            None => Ok(None),
            Some(_) => Err(KernelError::Validation(
                "Perpindahan ini tidak melewati tahap persetujuan; pindahkan kartu langsung".into(),
            )),
        };
    };
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO intervensi_persetujuan (intervensi_id, alur_kode, jenis, tahap_tujuan, diajukan_oleh, catatan)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(k.id)
    .bind(alur)
    .bind(jenis)
    .bind(tujuan)
    .bind(oleh)
    .bind(catatan)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| map_db("persetujuan_simpan", e))?;
    let (label, izin): (Vec<_>, Vec<_>) = langkah.iter().map(|(_, l, i)| (l.as_str(), i.as_str())).unzip();
    sqlx::query(
        "INSERT INTO intervensi_persetujuan_langkah (persetujuan_id, urutan, label, izin_dibutuhkan)
         SELECT $1, posisi, label, izin FROM unnest($2::text[], $3::text[]) WITH ORDINALITY AS l (label, izin, posisi)",
    )
    .bind(id)
    .bind(&label)
    .bind(&izin)
    .execute(&mut **tx)
    .await
    .map_err(|e| map_db("persetujuan_langkah_simpan", e))?;
    riwayat(tx, k.id, "AJUKAN", None, tujuan, Some(oleh), catatan).await?;
    Ok(Some((id, langkah.len())))
}

/// Records a refusal on its own, as the refused change is rolled back, and hands the error on.
async fn tolak(tx: Tx<'_>, p: &Pelaku, aksi: &str, kartu: Uuid, metadata: Value, galat: KernelError) -> KernelError {
    let mut tx = tx;
    let event = AuditWriteEvent {
        hasil: "DITOLAK".into(),
        metadata: Some(metadata),
        ..AuditWriteEvent::baru(Some(p.id), aksi, "intervensi", kartu.to_string())
    }
    .with_principal(Some(&p.principal));
    if let Err(e) = record_audit_tx(&mut tx, &event).await {
        return e;
    }
    match tx.commit().await {
        Ok(()) => galat,
        Err(e) => map_db("intervensi_tolak", e),
    }
}

impl PgOps1116 {
    pub async fn intervensi_daftar(
        &self,
        siklus: Option<&str>,
        tahap: Option<&str>,
        prioritas: Option<&str>,
    ) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                 SELECT i.id::text AS id, i.kode, i.siklus::text AS siklus, i.tahap, i.urutan, i.judul, i.deskripsi,
                        i.komoditas_kode, i.kabupaten_kode, i.prioritas::text AS prioritas, i.tenggat, i.rekomendasi_ai,
                        jsonb_build_object('selesai', i.checklist_selesai, 'total', i.checklist_total) AS progres,
                        i.ews_alert_id::text AS ews_alert_id, a.kode AS ews_alert_kode,
                        COALESCE((SELECT jsonb_agg(jsonb_build_object('id', u.id::text, 'nama', u.nama) ORDER BY u.nama, u.id)
                                    FROM intervensi_pj p JOIN pengguna u ON u.id = p.pengguna_id
                                   WHERE p.intervensi_id = i.id), '[]'::jsonb) AS penanggung_jawab,
                        i.dibuat_pada, i.selesai_pada, i.versi, i.dieskalasi_pada
                   FROM intervensi i LEFT JOIN ews_alert a ON a.id = i.ews_alert_id
                  WHERE ($1::text IS NULL OR i.siklus::text = $1) AND ($2::text IS NULL OR i.tahap = $2)
                    AND ($3::text IS NULL OR i.prioritas::text = $3)
                  ORDER BY i.siklus, i.tahap, i.urutan, i.dibuat_pada, i.id) t",
        )
        .bind(siklus)
        .bind(tahap)
        .bind(prioritas)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("intervensi_daftar", e))
    }

    pub async fn intervensi_riwayat(&self, id: Uuid) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                 SELECT r.id::text AS id, r.aksi, r.dari, r.ke, r.oleh::text AS oleh_id, u.nama AS oleh_nama, r.waktu, r.alasan
                   FROM intervensi_riwayat r LEFT JOIN pengguna u ON u.id = r.oleh
                  WHERE r.intervensi_id = $1 ORDER BY r.waktu, r.id) t",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("intervensi_riwayat_daftar", e))
    }

    pub async fn intervensi_persetujuan(&self, status: Option<&str>) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(SQL_PERSETUJUAN)
            .bind(status)
            .bind(None::<i64>)
            .bind(MAKS_PERSETUJUAN)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("persetujuan_daftar", e))
    }

    async fn persetujuan(&self, id: i64) -> Result<Value, KernelError> {
        sqlx::query_scalar(SQL_PERSETUJUAN)
            .bind(None::<&str>)
            .bind(id)
            .bind(1_i64)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("persetujuan_baca", e))
    }

    /// New card at the end of the first stage of its cycle; answers `{id, kode, tahap}`.
    pub async fn intervensi_buat(&self, p: &Pelaku, k: &KartuBaru) -> Result<Value, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("intervensi_buat_begin", e))?;
        if let Some(alert) = k.ews_alert_id {
            // Two people answering the same alert must not open two cards.
            sqlx::query("SELECT 1 FROM ews_alert WHERE id = $1 FOR UPDATE")
                .bind(alert)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("intervensi_alert", e))?;
            let ada: Option<String> = sqlx::query_scalar(
                "SELECT COALESCE(kode, id::text) FROM intervensi WHERE ews_alert_id = $1 AND selesai_pada IS NULL LIMIT 1",
            )
            .bind(alert)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("intervensi_alert_kartu", e))?;
            if let Some(kode) = ada {
                return Err(KernelError::Conflict(format!("Alert ini sudah ditangani kartu {kode}")));
            }
        }
        let tahap = tahap_siklus(&mut tx, &k.siklus)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| KernelError::Validation("Tahap tidak valid untuk siklus ini".into()))?;
        let rujukan_salah = |e: sqlx::Error| match e.as_database_error().and_then(|d| d.code()).as_deref() {
            Some("23503") => {
                KernelError::Validation("Komoditas, kabupaten, alert, atau penanggung jawab tidak ditemukan".into())
            }
            _ => map_db("intervensi_buat", e),
        };
        let (id, kode): (Uuid, String) = sqlx::query_as(
            "INSERT INTO intervensi (kode, siklus, tahap, urutan, judul, deskripsi, komoditas_kode, kabupaten_kode, prioritas,
                                     tenggat, ews_alert_id, dibuat_oleh_id)
             VALUES ('INT-' || nextval('intervensi_kode_seq'), $1::siklus, $2,
                     (SELECT COALESCE(MAX(urutan) + 1, 0) FROM intervensi WHERE siklus = $1::siklus AND tahap = $2),
                     $3, $4, $5, $6, $7::prioritas, $8, $9, $10)
             RETURNING id, kode",
        )
        .bind(&k.siklus)
        .bind(&tahap.kode)
        .bind(&k.judul)
        .bind(&k.deskripsi)
        .bind(&k.komoditas_kode)
        .bind(&k.kabupaten_kode)
        .bind(&k.prioritas)
        .bind(k.tenggat)
        .bind(k.ews_alert_id)
        .bind(p.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(rujukan_salah)?;
        riwayat(&mut tx, id, "BUAT", None, Some(&tahap.kode), Some(p.id), "").await?;
        sqlx::query("INSERT INTO intervensi_pj (intervensi_id, pengguna_id) SELECT $1, unnest($2::uuid[]) ON CONFLICT DO NOTHING")
            .bind(id)
            .bind(&k.penanggung_jawab)
            .execute(&mut *tx)
            .await
            .map_err(rujukan_salah)?;
        let event = AuditWriteEvent {
            sesudah: Some(json!({ "siklus": k.siklus, "tahap": tahap.kode, "judul": k.judul, "prioritas": k.prioritas })),
            ..AuditWriteEvent::baru(Some(p.id), "BUAT", "intervensi", id.to_string())
        }
        .with_principal(Some(&p.principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("intervensi_buat_commit", e))?;
        Ok(json!({ "id": id, "kode": kode, "tahap": tahap.kode }))
    }

    /// Moves a card the caller saw at `versi`; returns the new version.
    pub async fn intervensi_pindah(
        &self,
        p: &Pelaku,
        id: Uuid,
        tahap: &str,
        posisi: usize,
        versi: i32,
    ) -> Result<i32, KernelError> {
        const AKSI: &str = "PINDAH_TAHAP";
        let mut tx = self.pool.begin().await.map_err(|e| map_db("intervensi_pindah_begin", e))?;
        let k = kunci_dalam_cakupan(&mut tx, id, &p.cakupan).await?;
        let daftar = tahap_siklus(&mut tx, &k.siklus).await?;
        let admin = p.principal.has_role(PERAN_ADMIN);
        let penutup = match papan::periksa_pindah(&daftar, &k.tahap, tahap, |i| p.principal.has_permission(i), admin) {
            Ok(penutup) => penutup,
            Err(Halangan::TahapTidakValid) => {
                return Err(KernelError::Validation("Tahap tidak valid untuk siklus kartu ini".into()));
            }
            Err(Halangan::Izin { izin, tahap: dilewati }) => {
                let pesan = match &dilewati {
                    Some(t) => format!("Tidak dapat memindahkan kartu: melewati tahap \"{t}\" memerlukan izin {izin}"),
                    None => format!("Tidak dapat memindahkan kartu: tahap tujuan memerlukan izin {izin}"),
                };
                let meta = json!({ "tahap": tahap, "izin": izin, "dilewati": dilewati });
                return Err(tolak(tx, p, AKSI, id, meta, KernelError::Forbidden(pesan)).await);
            }
            Err(Halangan::WajibAlur { dilintasi }) => {
                let meta = json!({ "tahap": tahap, "dilintasi": dilintasi, "sebab": "pemisahan_tugas" });
                let galat = KernelError::Forbidden(
                    "Pemisahan tugas: ajukan persetujuan agar tahap ini diputuskan oleh orang lain".into(),
                );
                return Err(tolak(tx, p, AKSI, id, meta, galat).await);
            }
        };
        if k.versi != versi {
            return Err(KernelError::Conflict(
                "Kartu telah diubah pengguna lain. Papan dimuat ulang; ulangi pemindahan bila masih perlu.".into(),
            ));
        }
        let baru = pindahkan(&mut tx, &k, tahap, posisi, penutup, p.id, "").await?;
        let event = AuditWriteEvent {
            sebelum: Some(json!({ "tahap": k.tahap, "urutan": k.urutan, "versi": versi })),
            sesudah: Some(json!({ "tahap": tahap, "urutan": posisi, "versi": baru })),
            ..AuditWriteEvent::baru(Some(p.id), AKSI, "intervensi", id.to_string())
        }
        .with_principal(Some(&p.principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("intervensi_pindah_commit", e))?;
        Ok(baru)
    }

    /// Asks for approval to move a card; answers with the request.
    pub async fn intervensi_ajukan(&self, p: &Pelaku, id: Uuid, tujuan: &str, catatan: &str) -> Result<Value, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("persetujuan_ajukan_begin", e))?;
        let k = kunci_dalam_cakupan(&mut tx, id, &p.cakupan).await?;
        if !tahap_siklus(&mut tx, &k.siklus).await?.iter().any(|t| t.kode == tujuan) {
            return Err(KernelError::Validation("Tahap tidak valid untuk siklus kartu ini".into()));
        }
        if k.selesai {
            return Err(KernelError::Conflict("Kartu sudah selesai".into()));
        }
        let (pid, langkah) = buka_persetujuan(&mut tx, &k, Permintaan::PindahTahap(tujuan), p.id, catatan)
            .await?
            .ok_or_else(|| KernelError::Internal("permintaan persetujuan tidak terbentuk".into()))?;
        let event = AuditWriteEvent {
            metadata: Some(json!({ "persetujuan": pid.to_string(), "tahap_tujuan": tujuan, "langkah": langkah })),
            ..AuditWriteEvent::baru(Some(p.id), "AJUKAN_PERSETUJUAN", "intervensi", id.to_string())
        }
        .with_principal(Some(&p.principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("persetujuan_ajukan_commit", e))?;
        self.persetujuan(pid).await
    }

    /// Decides the waiting step. The last approval moves the card; a refusal closes the request.
    pub async fn intervensi_putus(&self, p: &Pelaku, pid: i64, setuju: bool, catatan: &str) -> Result<Value, KernelError> {
        const AKSI: &str = "PUTUS_PERSETUJUAN";
        let hilang = || KernelError::NotFound("Permintaan persetujuan tidak ditemukan".into());
        if !setuju && catatan.is_empty() {
            return Err(KernelError::Validation("Penolakan wajib disertai catatan".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("persetujuan_putus_begin", e))?;
        let kartu: Uuid = sqlx::query_scalar("SELECT intervensi_id FROM intervensi_persetujuan WHERE id = $1")
            .bind(pid)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("persetujuan_cari", e))?
            .ok_or_else(hilang)?;
        let k = kunci_dalam_cakupan(&mut tx, kartu, &p.cakupan).await.map_err(|e| match e {
            KernelError::NotFound(_) => hilang(),
            e => e,
        })?;
        let r = sqlx::query(
            "SELECT p.status, p.jenis, p.tahap_tujuan, p.langkah_kini,
                    COALESCE(l.izin_dibutuhkan, 'intervensi.setujui') AS izin,
                    (SELECT COUNT(*)::int FROM intervensi_persetujuan_langkah WHERE persetujuan_id = p.id) AS jumlah,
                    p.diajukan_oleh IS NOT DISTINCT FROM $2 OR EXISTS (
                        SELECT 1 FROM intervensi_persetujuan_langkah WHERE persetujuan_id = p.id AND oleh = $2) AS terlibat
               FROM intervensi_persetujuan p
               LEFT JOIN intervensi_persetujuan_langkah l ON l.persetujuan_id = p.id AND l.urutan = p.langkah_kini
              WHERE p.id = $1 FOR UPDATE OF p",
        )
        .bind(pid)
        .bind(p.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("persetujuan_kunci", e))?;
        let (status, jenis, izin): (String, String, String) = (r.get("status"), r.get("jenis"), r.get("izin"));
        let tujuan: Option<String> = r.get("tahap_tujuan");
        let (langkah, jumlah): (i32, i32) = (r.get("langkah_kini"), r.get("jumlah"));
        if status != "MENUNGGU" {
            return Err(KernelError::Conflict(
                "Permintaan sudah diputuskan atau langkahnya telah berpindah. Muat ulang daftar.".into(),
            ));
        }
        if !p.principal.has_permission(&izin) {
            let meta = json!({ "persetujuan": pid.to_string(), "izin": izin });
            let galat = KernelError::Forbidden(format!("Langkah ini memerlukan izin {izin}"));
            return Err(tolak(tx, p, AKSI, kartu, meta, galat).await);
        }
        if r.get::<bool, _>("terlibat") {
            let meta = json!({ "persetujuan": pid.to_string(), "langkah": langkah, "sebab": "pemisahan_tugas" });
            let galat = KernelError::Forbidden(
                "Pemisahan tugas: pengaju dan pemutus langkah sebelumnya tidak boleh memutus langkah ini".into(),
            );
            return Err(tolak(tx, p, AKSI, kartu, meta, galat).await);
        }

        let keputusan = if setuju { "SETUJU" } else { "TOLAK" };
        sqlx::query(
            "UPDATE intervensi_persetujuan_langkah SET keputusan = $3, oleh = $4, waktu = NOW(), catatan = $5
              WHERE persetujuan_id = $1 AND urutan = $2",
        )
        .bind(pid)
        .bind(langkah)
        .bind(keputusan)
        .bind(p.id)
        .bind(catatan)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("persetujuan_keputusan", e))?;
        let akhir = match (setuju, langkah < jumlah) {
            (false, _) => "DITOLAK",
            (true, true) => "MENUNGGU",
            (true, false) => "DISETUJUI",
        };
        sqlx::query(
            "UPDATE intervensi_persetujuan
                SET status = $2, langkah_kini = langkah_kini + CASE WHEN $2 = 'MENUNGGU' THEN 1 ELSE 0 END,
                    selesai_pada = CASE WHEN $2 <> 'MENUNGGU' THEN NOW() END
              WHERE id = $1",
        )
        .bind(pid)
        .bind(akhir)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("persetujuan_status", e))?;
        riwayat(&mut tx, kartu, keputusan, None, tujuan.as_deref(), Some(p.id), catatan).await?;
        if akhir == "DITOLAK" && jenis == "ESKALASI" {
            sqlx::query("UPDATE intervensi SET dieskalasi_pada = NULL, dieskalasi_oleh_id = NULL, versi = versi + 1 WHERE id = $1")
                .bind(kartu)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("persetujuan_cabut_eskalasi", e))?;
        }
        if akhir == "DISETUJUI"
            && let Some(tujuan) = tujuan.as_deref().filter(|t| *t != k.tahap)
        {
            if k.selesai {
                return Err(KernelError::Conflict("Kartu sudah selesai; pemindahan tidak dapat dilakukan".into()));
            }
            let penutup = tahap_siklus(&mut tx, &k.siklus).await?.last().is_some_and(|t| t.kode == tujuan);
            let alasan = format!("Disetujui melalui permintaan #{pid}");
            pindahkan(&mut tx, &k, tujuan, usize::MAX, penutup, p.id, &alasan).await?;
        }
        let event = AuditWriteEvent {
            metadata: Some(json!({
                "persetujuan": pid.to_string(), "langkah": langkah, "keputusan": keputusan, "status": akhir,
                "jenis": jenis, "tahap_tujuan": tujuan,
            })),
            ..AuditWriteEvent::baru(Some(p.id), AKSI, "intervensi", kartu.to_string())
        }
        .with_principal(Some(&p.principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("persetujuan_putus_commit", e))?;
        self.persetujuan(pid).await
    }

    /// Takes on, or escalates, several cards; each one that cannot be changed is reported with its reason.
    pub async fn intervensi_bulk(&self, p: &Pelaku, aksi: AksiKartu, ids: &[Uuid]) -> Result<Value, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("intervensi_bulk_begin", e))?;
        let (mut hasil, mut berubah) = (Vec::with_capacity(ids.len()), Vec::new());
        for id in ids {
            let alasan = terapkan(&mut tx, p, aksi, *id).await?;
            match alasan {
                None => {
                    berubah.push(id.to_string());
                    hasil.push(json!({ "id": id, "berhasil": true }));
                }
                Some(alasan) => hasil.push(json!({ "id": id, "berhasil": false, "alasan": alasan })),
            }
        }
        let nama = match aksi {
            AksiKartu::Tugaskan => "BULK_TUGASKAN",
            AksiKartu::Eskalasi => "BULK_ESKALASI",
        };
        if !berubah.is_empty() {
            let event = AuditWriteEvent {
                metadata: Some(json!({ "ids": berubah, "diminta": ids.len() })),
                ..AuditWriteEvent::baru(Some(p.id), nama, "intervensi", format!("{} kartu", berubah.len()))
            }
            .with_principal(Some(&p.principal));
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("intervensi_bulk_commit", e))?;
        Ok(json!({ "berhasil": berubah.len(), "gagal": ids.len() - berubah.len(), "hasil": hasil }))
    }
}

/// Applies a bulk action to one card; the answer is the reason when the card stays as it was.
async fn terapkan(tx: &mut Tx<'_>, p: &Pelaku, aksi: AksiKartu, id: Uuid) -> Result<Option<&'static str>, KernelError> {
    let k = match kunci_dalam_cakupan(tx, id, &p.cakupan).await {
        Ok(k) => k,
        Err(KernelError::NotFound(_)) => return Ok(Some("Kartu tidak ditemukan")),
        Err(e) => return Err(e),
    };
    if k.selesai {
        return Ok(Some("Kartu sudah selesai"));
    }
    match aksi {
        AksiKartu::Tugaskan => {
            let baru = sqlx::query(
                "WITH pj AS (INSERT INTO intervensi_pj (intervensi_id, pengguna_id) VALUES ($1, $2) ON CONFLICT DO NOTHING RETURNING 1)
                 UPDATE intervensi SET versi = versi + 1 WHERE id = $1 AND EXISTS (SELECT 1 FROM pj)",
            )
            .bind(id)
            .bind(p.id)
            .execute(&mut **tx)
            .await
            .map_err(|e| map_db("intervensi_tugaskan", e))?;
            if baru.rows_affected() == 0 {
                return Ok(Some("Anda sudah menjadi penanggung jawab"));
            }
            riwayat(tx, id, "TUGASKAN", None, None, Some(p.id), "").await?;
        }
        AksiKartu::Eskalasi => {
            if k.dieskalasi {
                return Ok(Some("Kartu sudah dieskalasi"));
            }
            let alasan = "Dieskalasi ke Dewan Pengarah";
            sqlx::query(
                "UPDATE intervensi SET dieskalasi_pada = NOW(), dieskalasi_oleh_id = $2, prioritas = 'TINGGI', versi = versi + 1
                  WHERE id = $1",
            )
            .bind(id)
            .bind(p.id)
            .execute(&mut **tx)
            .await
            .map_err(|e| map_db("intervensi_eskalasi", e))?;
            riwayat(tx, id, "ESKALASI", None, None, Some(p.id), alasan).await?;
            buka_persetujuan(tx, &k, Permintaan::Eskalasi, p.id, alasan).await?;
        }
    }
    Ok(None)
}

/// Opens the card of an alert, at most one per alert. Nothing happens for a mild alert, one without a commodity or
/// regency, or a kind that asks for no intervention.
pub(crate) async fn buat_kartu_otomatis(tx: &mut Tx<'_>, alert_id: i64) -> Result<Option<Uuid>, KernelError> {
    let r = sqlx::query(
        "SELECT a.jenis::text AS jenis, a.severity::text AS severity, a.nilai, a.judul, a.pesan, a.komoditas_kode,
                a.kabupaten_kode, COALESCE(a.kode, a.id::text) AS kode, INITCAP(k.nama) AS kabupaten
           FROM ews_alert a JOIN kabupaten k ON k.kode = a.kabupaten_kode
          WHERE a.id = $1 AND a.komoditas_kode IS NOT NULL AND a.status <> 'SELESAI'",
    )
    .bind(alert_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("kartu_otomatis_alert", e))?;
    let Some(r) = r else { return Ok(None) };
    let siklus = papan::siklus_untuk(r.get("jenis"), r.get("nilai"));
    let (Some(siklus), Some(prioritas)) = (siklus, papan::prioritas_untuk(r.get("severity"))) else {
        return Ok(None);
    };
    let judul: String = format!("{} — {}", r.get::<&str, _>("judul"), r.get::<&str, _>("kabupaten"));
    let judul: String = judul.chars().take(MAKS_JUDUL).collect();
    let baru: Option<(Uuid, String)> = sqlx::query_as(
        "INSERT INTO intervensi (kode, siklus, tahap, urutan, judul, deskripsi, komoditas_kode, kabupaten_kode, prioritas,
                                 tenggat, ews_alert_id)
         SELECT 'INT-' || nextval('intervensi_kode_seq'), t.siklus, t.kode_tahap,
                (SELECT COALESCE(MAX(urutan) + 1, 0) FROM intervensi WHERE siklus = t.siklus AND tahap = t.kode_tahap),
                $2, $3, $4, $5, $6::prioritas, NOW() + COALESCE(t.sla_hari, $7) * INTERVAL '1 day', $8
           FROM (SELECT siklus, kode_tahap, sla_hari FROM tahap_intervensi_def WHERE siklus::text = $1 ORDER BY urutan LIMIT 1) t
          WHERE NOT EXISTS (SELECT 1 FROM intervensi WHERE ews_alert_id = $8)
         ON CONFLICT (ews_alert_id) WHERE dibuat_oleh_id IS NULL AND ews_alert_id IS NOT NULL DO NOTHING
         RETURNING id, tahap",
    )
    .bind(siklus)
    .bind(&judul)
    .bind(r.get::<&str, _>("pesan"))
    .bind(r.get::<&str, _>("komoditas_kode"))
    .bind(r.get::<&str, _>("kabupaten_kode"))
    .bind(prioritas)
    .bind(papan::HARI_TENGGAT_CADANGAN)
    .bind(alert_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("kartu_otomatis", e))?;
    let Some((id, tahap)) = baru else { return Ok(None) };
    sqlx::query(
        "INSERT INTO intervensi_pj (intervensi_id, pengguna_id)
         SELECT $1, id FROM pengguna WHERE status = 'AKTIF' AND peran::text = $2 ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(PERAN_PENANGGUNG_JAWAB)
    .execute(&mut **tx)
    .await
    .map_err(|e| map_db("kartu_otomatis_pj", e))?;
    let alasan = format!("Dibuat otomatis dari alert {}", r.get::<&str, _>("kode"));
    riwayat(tx, id, "BUAT", None, Some(&tahap), None, &alasan).await?;
    let event = AuditWriteEvent {
        sesudah: Some(json!({ "siklus": siklus, "tahap": tahap, "judul": judul, "prioritas": prioritas })),
        metadata: Some(json!({ "ews_alert_id": alert_id.to_string() })),
        ..AuditWriteEvent::baru(None, "BUAT_OTOMATIS", "intervensi", id.to_string())
    };
    record_audit_tx(tx, &event).await?;
    Ok(Some(id))
}
