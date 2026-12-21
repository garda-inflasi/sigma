//! Reading the audit trail: filtered pages, one row with its changes, the CSV export, and the state of the hash chain.

use backoffice::perubahan::{perubahan, samarkan};
use backoffice::{AuditIssue, AuditLogRow, AuditVerifier, SegmenArsip};
use chrono::{DateTime, Utc};
use kernel::{KernelError, Principal, mask_ip_partial};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::domain::{PgDomainRepo, escape_like_pattern};
use crate::iam_master_ops::csv_field;

/// Rows a CSV export holds at most; beyond that it is cut off and says so.
const MAKS_EKSPOR: i64 = 20_000;
/// Rows read at a time while verifying the chain.
const HALAMAN_VERIFIKASI: i64 = 5_000;

const KONDISI: &str = "FROM audit_log
    WHERE ($1::text IS NULL OR entitas = $1)
      AND ($2::text IS NULL OR entitas_id = $2)
      AND ($3::text IS NULL OR aksi = $3)
      AND ($4::text IS NULL OR hasil = $4)
      AND ($5::text IS NULL OR LOWER(aktor_email) LIKE $5 OR LOWER(aktor_nama) LIKE $5 OR aktor_id::text LIKE $5)
      AND ($6::text IS NULL OR LOWER(aksi) LIKE $6 OR LOWER(entitas) LIKE $6 OR LOWER(entitas_id) LIKE $6
           OR LOWER(aktor_nama) LIKE $6 OR LOWER(aktor_email) LIKE $6 OR LOWER(correlation_id) LIKE $6)
      AND ($7::text IS NULL OR correlation_id = $7)
      AND ($8::text IS NULL OR aktor_peran = $8)
      AND ($9::timestamptz IS NULL OR waktu >= $9)
      AND ($10::timestamptz IS NULL OR waktu < $10)
      AND ($11::bigint IS NULL OR id < $11)";

const KOLOM: &str = "jsonb_build_object('id', id::text, 'kode', kode, 'waktu', waktu, 'aktor_id', aktor_id,
    'aktor_nama', aktor_nama, 'aktor_email', aktor_email, 'aktor_peran', aktor_peran, 'aksi', aksi, 'entitas', entitas,
    'entitas_id', entitas_id, 'hasil', hasil, 'ip', ip, 'user_agent', user_agent, 'correlation_id', correlation_id,
    'metadata', metadata)";

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Filters of the list and the export; empty texts count as not given.
#[derive(Debug, Clone, Default)]
pub struct AuditListQuery<'a> {
    pub entitas: Option<&'a str>,
    pub entitas_id: Option<&'a str>,
    pub aksi: Option<&'a str>,
    pub hasil: Option<&'a str>,
    pub aktor: Option<&'a str>,
    pub q: Option<&'a str>,
    pub correlation_id: Option<&'a str>,
    pub peran: Option<&'a str>,
    /// From this moment on.
    pub dari: Option<DateTime<Utc>>,
    /// Before this moment.
    pub sebelum: Option<DateTime<Utc>>,
    /// Rows older than this id.
    pub cursor: Option<i64>,
    pub limit: i64,
    pub offset: i64,
}

fn isi(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

/// Binds the filters of `KONDISI`.
macro_rules! dengan_filter {
    ($query:expr, $f:expr) => {
        $query
            .bind(isi($f.entitas))
            .bind(isi($f.entitas_id))
            .bind(isi($f.aksi))
            .bind(isi($f.hasil))
            .bind(isi($f.aktor).map(escape_like_pattern))
            .bind(isi($f.q).map(escape_like_pattern))
            .bind(isi($f.correlation_id))
            .bind(isi($f.peran))
            .bind($f.dari)
            .bind($f.sebelum)
            .bind($f.cursor)
    };
}

/// Fields without a value are left out, and phone numbers of users are masked.
fn rapikan(mut baris: Value) -> Value {
    let entitas = baris["entitas"].as_str().unwrap_or_default().to_string();
    if let Some(isi) = baris.as_object_mut() {
        isi.retain(|_, v| !v.is_null());
        if let Some(m) = isi.get_mut("metadata") {
            samarkan(&entitas, m);
        }
    }
    baris
}

impl PgDomainRepo {
    /// A page, newest first, and the number of rows that match (older than the cursor when one is given).
    pub async fn list_audit_query(&self, q: AuditListQuery<'_>) -> Result<(Vec<Value>, i64), KernelError> {
        let total: i64 = dengan_filter!(sqlx::query_scalar(&format!("SELECT COUNT(*) {KONDISI}")), q)
            .fetch_one(self.pool())
            .await
            .map_err(|e| map_db("audit_jumlah", e))?;
        let sql = format!("SELECT {KOLOM} {KONDISI} ORDER BY id DESC LIMIT $12 OFFSET $13");
        let baris: Vec<Value> = dengan_filter!(sqlx::query_scalar(&sql), q)
            .bind(q.limit.clamp(1, 200))
            .bind(q.offset.max(0))
            .fetch_all(self.pool())
            .await
            .map_err(|e| map_db("audit_daftar", e))?;
        Ok((baris.into_iter().map(rapikan).collect(), total))
    }

    /// One row by its number, or by the text id it had before the numbers, with the fields that changed.
    pub async fn get_audit(&self, rujukan: &str) -> Result<Option<Value>, KernelError> {
        let sql = format!(
            "SELECT {KOLOM}, sebelum, sesudah FROM audit_log WHERE id = $1 OR ($1 IS NULL AND kode = $2) ORDER BY id LIMIT 1"
        );
        let Some(baris) = sqlx::query(&sql)
            .bind(rujukan.parse::<i64>().ok())
            .bind(rujukan)
            .fetch_optional(self.pool())
            .await
            .map_err(|e| map_db("audit_detail", e))?
        else {
            return Ok(None);
        };
        let mut data = rapikan(baris.get(0));
        let entitas = data["entitas"].as_str().unwrap_or_default().to_string();
        let keadaan: [Option<Value>; 2] = [baris.get("sebelum"), baris.get("sesudah")];
        // Compared before masking: two different numbers can look the same once masked.
        let mut ubah = perubahan(keadaan[0].as_ref(), keadaan[1].as_ref());
        for u in &mut ubah {
            let kunci = u.path.rsplit('.').next().unwrap_or_default();
            for nilai in [&mut u.sebelum, &mut u.sesudah].into_iter().flatten() {
                let mut wadah = json!({ kunci: nilai.take() });
                samarkan(&entitas, &mut wadah);
                *nilai = wadah[kunci].take();
            }
        }
        data["perubahan"] = json!(ubah);
        for (kolom, nilai) in ["sebelum", "sesudah"].into_iter().zip(keadaan) {
            if let Some(mut nilai) = nilai {
                samarkan(&entitas, &mut nilai);
                data[kolom] = nilai;
            }
        }
        Ok(Some(data))
    }

    /// CSV of the matching rows, how many there are, and whether the export was cut off. The export itself is audited.
    pub async fn ekspor_audit(
        &self,
        q: AuditListQuery<'_>,
        kueri: &str,
        principal: Option<&Principal>,
    ) -> Result<(String, usize, bool), KernelError> {
        let sql = format!("SELECT {KOLOM} || jsonb_build_object('sebelum', sebelum, 'sesudah', sesudah) {KONDISI} ORDER BY id DESC LIMIT $12");
        let mut tx = self.pool().begin().await.map_err(|e| map_db("audit_ekspor_begin", e))?;
        let mut baris: Vec<Value> = dengan_filter!(sqlx::query_scalar(&sql), q)
            .bind(MAKS_EKSPOR + 1)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| map_db("audit_ekspor", e))?;
        let terpotong = baris.len() as i64 > MAKS_EKSPOR;
        baris.truncate(MAKS_EKSPOR as usize);

        const KEPALA: [&str; 14] = [
            "waktu", "aktor_nama", "aktor_email", "aktor_peran", "aksi", "entitas", "entitas_id", "hasil", "ip",
            "user_agent", "correlation_id", "sebelum", "sesudah", "metadata",
        ];
        // As the other exports: semicolons, which Excel expects in Indonesian, and a mark that says UTF-8.
        let mut csv = format!("\u{feff}{}\n", KEPALA.join(";"));
        for r in &mut baris {
            let entitas = r["entitas"].as_str().unwrap_or_default().to_string();
            for kolom in ["sebelum", "sesudah", "metadata"] {
                samarkan(&entitas, &mut r[kolom]);
            }
            let sel = KEPALA.map(|k| match &r[k] {
                Value::Null => String::new(),
                Value::String(s) if k == "ip" => csv_field(&mask_ip_partial(s)),
                Value::String(s) => csv_field(s),
                lain => csv_field(&lain.to_string()),
            });
            csv.push_str(&sel.join(";"));
            csv.push('\n');
        }
        let event = AuditWriteEvent {
            metadata: Some(json!({ "baris": baris.len(), "terpotong": terpotong, "query": kueri })),
            ..AuditWriteEvent::baru(None, "EKSPOR_DATA", "audit_log", "export")
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("audit_ekspor_commit", e))?;
        Ok((csv, baris.len(), terpotong))
    }

    /// Last verification of the chain, the monthly partitions and the archives. Verifying is the worker's job.
    pub async fn audit_integritas(&self) -> Result<Value, KernelError> {
        sqlx::query_scalar(
            "SELECT jsonb_build_object(
                'verifikasi_terakhir', (SELECT to_jsonb(v) - 'masalah' || jsonb_build_object('id', v.id::text,
                        'id_awal', v.id_awal::text, 'id_akhir', v.id_akhir::text, 'hash_akhir', encode(v.hash_akhir, 'hex'),
                        'masalah', COALESCE(v.masalah, '[]'), 'masalah_pertama', v.masalah -> 0)
                    FROM audit_log_verifikasi v ORDER BY v.mulai DESC, v.id DESC LIMIT 1),
                'partisi', COALESCE((SELECT jsonb_agg(jsonb_build_object('nama', nama, 'dari', dari, 'sampai', dari + interval '1 month',
                        'perkiraan_baris', baris) ORDER BY nama DESC)
                    FROM (SELECT c.relname AS nama, CASE WHEN c.reltuples >= 0 THEN c.reltuples::bigint END AS baris,
                                 to_timestamp(substring(c.relname from '_p(\\d{6})$') || '01', 'YYYYMMDD') AS dari
                            FROM pg_inherits i JOIN pg_class c ON c.oid = i.inhrelid
                           WHERE i.inhparent = 'audit_log'::regclass) p), '[]'),
                'arsip', COALESCE((SELECT jsonb_agg(jsonb_build_object('id', a.id::text, 'partisi', a.partisi, 'dari', a.dari,
                        'sampai', a.sampai, 'jumlah_baris', a.jumlah_baris, 'id_pertama', a.id_pertama::text,
                        'id_terakhir', a.id_terakhir::text, 'berkas', a.berkas, 'sha256', a.sha256_berkas,
                        'retensi_bulan', a.retensi_bulan, 'diarsipkan_pada', a.diarsipkan_pada) ORDER BY a.dari DESC, a.id DESC)
                    FROM audit_log_arsip a), '[]'))",
        )
        .fetch_one(self.pool())
        .await
        .map_err(|e| map_db("audit_integritas", e))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditIntegrityReport {
    pub valid: bool,
    pub jumlah_baris: i64,
    pub jumlah_segmen: i64,
    pub jumlah_masalah: i64,
    pub id_awal: i64,
    pub id_akhir: i64,
    /// Hash of the last row, in hexadecimal.
    pub hash_akhir: Option<String>,
    pub masalah: Vec<AuditIssue>,
}

/// Verifies the whole `garda-audit-v1` chain in order of id, bridging the segments moved to archives.
pub async fn verify_audit_chain_live(pool: &PgPool) -> Result<AuditIntegrityReport, KernelError> {
    // One snapshot for all pages, so rows committed meanwhile cannot look like a gap.
    let mut tx = pool.begin().await.map_err(|e| map_db("audit_verify_begin", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("audit_verify_snapshot", e))?;
    let segmen = sqlx::query(
        "SELECT arsip_id, id_awal, id_akhir, jumlah_baris, hash_masuk, hash_keluar FROM audit_log_arsip_segmen ORDER BY id_awal, id",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| map_db("audit_segmen", e))?
    .into_iter()
    .map(|r| SegmenArsip {
        arsip_id: r.get("arsip_id"),
        id_awal: r.get("id_awal"),
        id_akhir: r.get("id_akhir"),
        jumlah_baris: r.get("jumlah_baris"),
        hash_masuk: r.get("hash_masuk"),
        hash_keluar: r.get("hash_keluar"),
    })
    .collect();
    let mut verifier = AuditVerifier::new(segmen);
    let mut sesudah = i64::MIN;
    loop {
        let baris = sqlx::query(
            "SELECT id, waktu, kode, aktor_nama, aktor_email, aktor_peran, aksi, entitas, entitas_id,
                    hasil, ip, user_agent, correlation_id, sebelum::text AS sebelum, sesudah::text AS sesudah,
                    metadata::text AS metadata, hash_sebelumnya, hash
               FROM audit_log WHERE id > $1 ORDER BY id LIMIT $2",
        )
        .bind(sesudah)
        .bind(HALAMAN_VERIFIKASI)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("audit_verify", e))?;
        for r in &baris {
            let item = AuditLogRow {
                id: r.get("id"),
                waktu: r.get("waktu"),
                kode: r.get("kode"),
                aktor_nama: r.get("aktor_nama"),
                aktor_email: r.get("aktor_email"),
                aktor_peran: r.get("aktor_peran"),
                aksi: r.get("aksi"),
                entitas: r.get("entitas"),
                entitas_id: r.get("entitas_id"),
                hasil: r.get("hasil"),
                ip: r.get("ip"),
                user_agent: r.get("user_agent"),
                correlation_id: r.get("correlation_id"),
                sebelum: r.get("sebelum"),
                sesudah: r.get("sesudah"),
                metadata: r.get("metadata"),
                hash_sebelumnya: r.get("hash_sebelumnya"),
                hash: r.get("hash"),
            };
            verifier.verify_row(&item).map_err(KernelError::Internal)?;
            sesudah = item.id;
        }
        if (baris.len() as i64) < HALAMAN_VERIFIKASI {
            break;
        }
    }
    let hash_akhir = verifier.finish().map(|h| h.iter().map(|b| format!("{b:02x}")).collect());
    Ok(AuditIntegrityReport {
        valid: verifier.jumlah_masalah == 0,
        jumlah_baris: verifier.jumlah_baris,
        jumlah_segmen: verifier.jumlah_segmen,
        jumlah_masalah: verifier.jumlah_masalah,
        id_awal: verifier.id_awal,
        id_akhir: verifier.id_akhir,
        hash_akhir,
        masalah: verifier.masalah,
    })
}
