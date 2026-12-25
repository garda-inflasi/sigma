//! Field work: closing finished tasks, offline reference data, the code of ethics and enumerator performance.

use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_05_10::PgOps0510;
use crate::ops_secondary::CakupanPeran;

/// Offline price check: median of the last week, when enough entries stand behind it, plus or minus a quarter.
const HARI_ACUAN: i32 = 7;
const MIN_SAMPEL_ACUAN: i64 = 3;
const TOLERANSI_ACUAN: f64 = 0.25;

/// A task as the field application reads it. An open task past its deadline is late whatever its stored status says.
const TUGAS: &str = "jsonb_build_object(
        'id', t.id::text, 'kode', t.kode, 'judul', t.judul, 'pasar_id', t.pasar_id, 'pasar_nama', p.nama,
        'komoditas', t.komoditas, 'tenggat', t.tenggat, 'target', t.target, 'terisi', t.jumlah_selesai, 'tipe', t.tipe,
        'status', CASE WHEN t.status = 'SELESAI' THEN 'SELESAI' WHEN t.tenggat < NOW() THEN 'TERLAMBAT'
                       WHEN t.jumlah_selesai > 0 THEN 'BERJALAN' ELSE t.status::text END)";

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

impl PgOps0510 {
    /// Tasks in the scope, the finished ones last.
    pub async fn lapangan_tugas(&self, cakupan: &CakupanPeran) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(&format!(
            "SELECT {TUGAS} FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
              WHERE $1 OR p.kabupaten_kode = $2 OR t.petugas_id = $3
              ORDER BY (t.status = 'SELESAI'), t.tenggat, t.id"
        ))
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("tugas_daftar", e))
    }

    /// One task by its id or by its older code (`TGS-…`), with the name and state of each commodity. `None` also when it
    /// lies outside the scope, so that a caller cannot learn which tasks exist.
    pub async fn lapangan_tugas_detail(
        &self,
        rujukan: &str,
        cakupan: &CakupanPeran,
    ) -> Result<Option<Value>, KernelError> {
        let id = rujukan.parse::<i64>().ok().filter(|n| *n > 0 && n.to_string() == rujukan);
        sqlx::query_scalar(&format!(
            "SELECT {TUGAS} || jsonb_build_object('rincian_komoditas', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object('kode', k.kode, 'nama', k.nama, 'terisi', EXISTS (
                                   SELECT 1 FROM tugas_entri te JOIN entri_harga e ON e.id = te.entri_id
                                    WHERE te.tugas_id = t.id AND e.komoditas_kode = k.kode)) ORDER BY u.urutan)
                          FROM unnest(t.komoditas) WITH ORDINALITY u(kode, urutan) JOIN komoditas k ON k.kode = u.kode), '[]'))
               FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
              WHERE (t.id = $1 OR ($1 IS NULL AND t.kode = $2))
                AND ($3 OR p.kabupaten_kode = $4 OR t.petugas_id = $5)"
        ))
        .bind(id)
        .bind(rujukan)
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("tugas_detail", e))
    }

    /// Closes the tasks among `ids` that lie in the scope and have all their entries; returns how many.
    pub async fn lapangan_tandai_selesai(
        &self,
        ids: &[i64],
        cakupan: &CakupanPeran,
        aktor: Uuid,
        principal: &Principal,
    ) -> Result<usize, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("tugas_selesai_begin", e))?;
        let selesai: Vec<i64> = sqlx::query_scalar(
            "UPDATE tugas_lapangan t SET status = 'SELESAI', selesai_pada = NOW() FROM pasar p
              WHERE p.kode = t.pasar_id AND t.id = ANY($1) AND t.status <> 'SELESAI' AND t.jumlah_selesai >= t.target
                AND ($2 OR p.kabupaten_kode = $3 OR t.petugas_id = $4)
              RETURNING t.id",
        )
        .bind(ids)
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("tugas_selesai", e))?;
        if !selesai.is_empty() {
            let id: Vec<String> = selesai.iter().map(i64::to_string).collect();
            let event = AuditWriteEvent {
                metadata: Some(json!({ "ids": id, "gagal": ids.len() - selesai.len() })),
                ..AuditWriteEvent::baru(
                    Some(aktor),
                    "TUGAS_TANDAI_SELESAI",
                    "tugas_lapangan",
                    format!("{} tugas", selesai.len()),
                )
            }
            .with_principal(Some(principal));
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("tugas_selesai_commit", e))?;
        Ok(selesai.len())
    }

    /// How many of the tasks in `ids` the caller can see.
    pub async fn lapangan_tugas_terjangkau(&self, ids: &[i64], cakupan: &CakupanPeran) -> Result<usize, KernelError> {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
              WHERE t.id = ANY($1) AND ($2 OR p.kabupaten_kode = $3 OR t.petugas_id = $4)",
        )
        .bind(ids)
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("tugas_terjangkau", e))?;
        Ok(n as usize)
    }

    /// Reference data the entry form keeps on the device; the caller adds its version.
    pub async fn lapangan_acuan(&self) -> Result<Value, KernelError> {
        sqlx::query_scalar(
            "SELECT jsonb_build_object(
                'toleransi', $3::float8,
                'komoditas', COALESCE((SELECT jsonb_agg(jsonb_build_object(
                        'kode', kode, 'nama', nama, 'satuan', satuan, 'harga_acuan', harga_acuan) ORDER BY kode)
                    FROM komoditas WHERE status = 'AKTIF'), '[]'),
                'pasar', COALESCE((SELECT jsonb_agg(jsonb_build_object(
                        'id', kode, 'nama', nama, 'kabupaten_kode', kabupaten_kode, 'lat', lat, 'lng', lng,
                        'radius_meter', radius_meter) ORDER BY kode)
                    FROM pasar WHERE aktif), '[]'),
                'harga_acuan', COALESCE((SELECT jsonb_agg(jsonb_build_object(
                        'komoditas_kode', komoditas_kode, 'kabupaten_kode', kabupaten_kode, 'tipe', tipe,
                        'median', ROUND(median)::int, 'bawah', (ROUND(median * (1 - $3::float8) / 100) * 100)::int,
                        'atas', (ROUND(median * (1 + $3::float8) / 100) * 100)::int, 'sampel', sampel)
                        ORDER BY komoditas_kode, kabupaten_kode, tipe)
                    FROM (SELECT e.komoditas_kode, p.kabupaten_kode, e.tipe::text AS tipe, COUNT(*) AS sampel,
                                 percentile_cont(0.5) WITHIN GROUP (ORDER BY e.harga) AS median
                            FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
                           WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.dicatat_pada >= NOW() - make_interval(days => $1)
                           GROUP BY 1, 2, 3 HAVING COUNT(*) >= $2) m), '[]'))",
        )
        .bind(HARI_ACUAN)
        .bind(MIN_SAMPEL_ACUAN)
        .bind(TOLERANSI_ACUAN)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("lapangan_acuan", e))
    }

    /// Code of ethics in force and whether this user agreed to it; `None` when there is none.
    pub async fn lapangan_kode_etik(&self, user_id: Uuid) -> Result<Option<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT jsonb_strip_nulls(jsonb_build_object('versi', k.versi, 'judul', k.judul, 'isi', k.isi,
                        'sudah_setuju', p.id IS NOT NULL, 'disetujui_pada', p.disetujui_pada))
               FROM kode_etik k LEFT JOIN persetujuan_kode_etik p ON p.versi = k.versi AND p.user_id = $1
              WHERE k.aktif ORDER BY k.dibuat_pada DESC LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("kode_etik", e))
    }

    /// Records the agreement once; answers `{id, versi, disetujui_pada}`.
    pub async fn lapangan_setujui_kode_etik(
        &self,
        user_id: Uuid,
        versi: &str,
        principal: &Principal,
    ) -> Result<Value, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("kode_etik_begin", e))?;
        let baru: Option<i64> = sqlx::query_scalar(
            "INSERT INTO persetujuan_kode_etik (user_id, versi) SELECT $1, versi FROM kode_etik WHERE versi = $2 AND aktif
             ON CONFLICT (user_id, versi) DO NOTHING RETURNING id",
        )
        .bind(user_id)
        .bind(versi)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("kode_etik_setuju", e))?;
        let persetujuan: Option<Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('id', id::text, 'versi', versi, 'disetujui_pada', disetujui_pada)
               FROM persetujuan_kode_etik WHERE user_id = $1 AND versi = $2",
        )
        .bind(user_id)
        .bind(versi)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("kode_etik_baca", e))?;
        let Some(persetujuan) = persetujuan else {
            return Err(KernelError::NotFound("Versi kode etik tidak ditemukan atau tidak aktif".into()));
        };
        if let Some(id) = baru {
            let event = AuditWriteEvent {
                metadata: Some(json!({ "versi": versi })),
                ..AuditWriteEvent::baru(Some(user_id), "SETUJUI_KODE_ETIK", "persetujuan_kode_etik", id.to_string())
            }
            .with_principal(Some(principal));
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("kode_etik_commit", e))?;
        Ok(persetujuan)
    }

    /// Entries and tasks per enumerator within the scope.
    pub async fn lapangan_kinerja(&self, cakupan: &CakupanPeran) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT jsonb_strip_nulls(to_jsonb(k)) FROM kinerja_petugas k
              WHERE $1 OR k.kabupaten_kode = $2 OR k.petugas_id = $3
              ORDER BY k.total_entri DESC, k.nama_petugas",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("kinerja_petugas", e))
    }
}
