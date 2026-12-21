//! Policy briefs: the figures of a month, stored drafts with their versions, and the review steps.

use chrono::{Months, NaiveDate};
use kernel::{KernelError, Principal};
use policy_brief::{
    Alert, Andil, DataPeriode, HargaBulanan, Inflasi, JumlahAlert, Konten, Konteks, Proyeksi, Sasaran, kode_brief,
    label_penyusun, label_periode,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::kpi_ops::jendela;
use crate::ops_11_16::PgOps1116;

const PROVINSI: &str = "11";
/// Projections in the brief are those of Banda Aceh, two weeks ahead.
const KABUPATEN_PROYEKSI: &str = "1171";
const HORIZON_PROYEKSI: i32 = 14;

const RINGKAS: &str = "jsonb_build_object('id', b.id, 'kode', b.kode, 'periode', b.periode, 'judul', b.judul, 'status', b.status,
    'ringkasan', b.ringkasan, 'disusun_oleh', u.nama, 'jumlah_rekomendasi', jsonb_array_length(b.rekomendasi),
    'halaman', b.halaman, 'sumber_narasi', b.sumber_narasi, 'dibuat_pada', b.dibuat_pada, 'diperbarui', b.diperbarui)";

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

fn dengan_label(mut b: Value) -> Value {
    b["label_draf"] = json!(label_penyusun(b["sumber_narasi"].as_str().unwrap_or_default()));
    b
}

/// A finished draft on its way to the database.
#[derive(Debug, Clone)]
pub struct DrafBrief<'a> {
    pub konteks: &'a Konteks,
    pub konten: &'a Konten,
    /// Model, prompt version and prompt hash when a language model wrote the draft.
    pub llm: Option<(&'a str, &'a str, &'a str)>,
}

impl PgOps1116 {
    /// Figures of a month in Aceh time. What has no data is left out rather than replaced.
    pub async fn brief_data(&self, periode: NaiveDate, tanpa_demo: bool) -> Result<DataPeriode, KernelError> {
        let (awal, akhir) = jendela(periode);
        let (lalu, _) = jendela(periode - Months::new(1));
        let inflasi: Option<(NaiveDate, f64, f64, f64, String)> = sqlx::query_as(
            "SELECT periode, inflasi_mtm::float8, inflasi_yoy::float8, inflasi_ytd::float8, sumber FROM inflasi_bulanan
              WHERE wilayah_kode = $1 AND periode <= $2 AND NOT ($3 AND sumber = 'DEMO') ORDER BY periode DESC LIMIT 1",
        )
        .bind(PROVINSI)
        .bind(periode)
        .bind(tanpa_demo)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("brief_inflasi", e))?;
        let mut d = DataPeriode::default();
        if let Some((bulan, mtm, yoy, ytd, sumber)) = inflasi {
            d.sasaran = sqlx::query_as::<_, (f64, f64)>(
                "SELECT batas_bawah::float8, batas_atas::float8 FROM target_inflasi WHERE tahun = EXTRACT(YEAR FROM $1::date)",
            )
            .bind(bulan)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("brief_sasaran", e))?
            .map(|(bawah, atas)| Sasaran { bawah, atas });
            d.andil = sqlx::query_as::<_, (String, f64, String)>(
                "SELECT k.nama, a.andil::float8, a.sumber FROM andil_inflasi a JOIN komoditas k ON k.kode = a.komoditas_kode
                  WHERE a.wilayah_kode = $1 AND a.periode = $2 AND a.andil > 0 AND NOT ($3 AND a.sumber = 'DEMO')
                  ORDER BY a.andil DESC, k.nama LIMIT 3",
            )
            .bind(PROVINSI)
            .bind(bulan)
            .bind(tanpa_demo)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("brief_andil", e))?
            .into_iter()
            .map(|(komoditas, andil, sumber)| Andil { komoditas, andil, sumber })
            .collect();
            d.inflasi = Some(Inflasi { periode: bulan, mtm, yoy, ytd, sumber });
        }

        // Both months come from the same source: field entries, else the official prices.
        d.harga = sqlx::query_as::<_, (String, f64, f64, String)>(
            "WITH harga AS (
                SELECT komoditas_kode, 'entri_harga (harga konsumen tervalidasi)' AS sumber, 1 AS urut, dicatat_pada AS waktu, harga::float8 AS harga
                  FROM entri_harga
                 WHERE tipe = 'KONSUMEN' AND status IN ('DIVALIDASI', 'DIPUBLIKASI') AND dicatat_pada >= $1 AND dicatat_pada < $3
                UNION ALL
                SELECT h.komoditas_kode, 'harga_eksternal (' || s.nama || ')', 2, h.tanggal::timestamp AT TIME ZONE 'Asia/Jakarta', h.harga::float8
                  FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
                 WHERE h.tanggal::timestamp AT TIME ZONE 'Asia/Jakarta' >= $1 AND h.tanggal::timestamp AT TIME ZONE 'Asia/Jakarta' < $3),
             rata AS (
                SELECT komoditas_kode, sumber, urut, AVG(harga) FILTER (WHERE waktu >= $2) AS ini, AVG(harga) FILTER (WHERE waktu < $2) AS lalu
                  FROM harga GROUP BY 1, 2, 3)
             SELECT DISTINCT ON (r.komoditas_kode) k.nama, r.ini, r.lalu, r.sumber
               FROM rata r JOIN komoditas k ON k.kode = r.komoditas_kode
              WHERE r.ini IS NOT NULL AND r.lalu > 0 ORDER BY r.komoditas_kode, r.urut, r.sumber",
        )
        .bind(lalu)
        .bind(awal)
        .bind(akhir)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("brief_harga", e))?
        .into_iter()
        .map(|(komoditas, rata_ini, rata_lalu, sumber)| HargaBulanan { komoditas, rata_ini, rata_lalu, sumber })
        .collect();

        let (kritis, siaga, waspada) = sqlx::query_as::<_, (i64, i64, i64)>(
            "SELECT COUNT(*) FILTER (WHERE severity = 'KRITIS'), COUNT(*) FILTER (WHERE severity = 'SIAGA'),
                    COUNT(*) FILTER (WHERE severity = 'WASPADA')
               FROM ews_alert WHERE dibuat_pada >= $1 AND dibuat_pada < $2",
        )
        .bind(awal)
        .bind(akhir)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("brief_ews", e))?;
        d.jumlah_alert = JumlahAlert { kritis, siaga, waspada };
        d.alert = sqlx::query_as::<_, (Option<String>, String, String)>(
            "SELECT k.nama, initcap(COALESCE(kb.nama, 'Provinsi Aceh')), a.severity::text
               FROM ews_alert a LEFT JOIN kabupaten kb ON kb.kode = a.kabupaten_kode LEFT JOIN komoditas k ON k.kode = a.komoditas_kode
              WHERE a.dibuat_pada >= $1 AND a.dibuat_pada < $2 AND a.severity >= 'WASPADA'
              ORDER BY a.severity DESC, a.skor_dampak DESC, a.id LIMIT 3",
        )
        .bind(awal)
        .bind(akhir)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("brief_alert", e))?
        .into_iter()
        .map(|(komoditas, wilayah, tingkat)| Alert { komoditas, wilayah, tingkat })
        .collect();

        d.proyeksi = self
            .prediksi()
            .daftar(KABUPATEN_PROYEKSI, HORIZON_PROYEKSI, tanpa_demo)
            .await?
            .iter()
            .filter_map(|p| {
                Some(Proyeksi {
                    komoditas: p["komoditas_nama"].as_str()?.into(),
                    horizon_hari: p["horizon_hari"].as_i64()? as i32,
                    perubahan_pct: p["perubahan_pct"].as_f64()?,
                    model: p["model_nama"].as_str().unwrap_or("tanpa nama").into(),
                    sumber: p["sumber"].as_str()?.into(),
                })
            })
            .collect();
        Ok(d)
    }

    pub async fn brief_daftar(&self) -> Result<Vec<Value>, KernelError> {
        let sql = format!("SELECT {RINGKAS} FROM policy_brief b JOIN pengguna u ON u.id = b.disusun_oleh_id ORDER BY b.kode DESC LIMIT 200");
        let baris: Vec<Value> = sqlx::query_scalar(&sql).fetch_all(&self.pool).await.map_err(|e| map_db("brief_daftar", e))?;
        Ok(baris.into_iter().map(dengan_label).collect())
    }

    /// One brief by id or by its code `PB-YYYY-MM`, with its text and versions, newest first.
    pub async fn brief_detail(&self, rujukan: &str) -> Result<Option<Value>, KernelError> {
        let sql = format!(
            "SELECT {RINGKAS} || jsonb_build_object('konten', b.konten, 'model_llm', b.model_llm, 'prompt_versi', b.prompt_versi,
                    'prompt_hash', b.prompt_hash, 'galat', b.galat, 'riwayat_versi', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object('id', v.id::text, 'versi', v.versi, 'oleh', p.nama, 'waktu', v.waktu) ORDER BY v.versi DESC)
                          FROM policy_brief_versi v JOIN pengguna p ON p.id = v.oleh WHERE v.brief_id = b.id), '[]'))
               FROM policy_brief b JOIN pengguna u ON u.id = b.disusun_oleh_id WHERE b.id = $1 OR ($1 IS NULL AND b.kode = $2)"
        );
        let baris: Option<Value> = sqlx::query_scalar(&sql)
            .bind(Uuid::parse_str(rujukan).ok())
            .bind(rujukan)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("brief_detail", e))?;
        Ok(baris.map(dengan_label))
    }

    /// Whether a draft for this month may be written: there is none yet, or it has not gone to review.
    pub async fn brief_dapat_disusun(&self, periode: NaiveDate) -> Result<bool, KernelError> {
        sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM policy_brief WHERE kode = $1 AND status NOT IN ('DRAF', 'GAGAL', 'DIPROSES'))")
            .bind(kode_brief(periode))
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("brief_periode", e))
    }

    /// Stores the draft of a month as a new version. A brief in review or approved is never overwritten.
    pub async fn brief_simpan(&self, draf: DrafBrief<'_>, aktor: Uuid, principal: &Principal) -> Result<Value, KernelError> {
        let (konteks, konten) = (draf.konteks, draf.konten);
        let label = label_periode(konteks.periode);
        let isi = json!(konten);
        let mut tx = self.pool.begin().await.map_err(|e| map_db("brief_begin", e))?;
        let id: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO policy_brief AS b (kode, periode, judul, status, ringkasan, rekomendasi, halaman, konten, snapshot_data,
                    sumber_narasi, model_llm, prompt_versi, prompt_hash, galat, disusun_oleh_id)
             VALUES ($1, $2, $3, 'DRAF', $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
             ON CONFLICT (kode) DO UPDATE SET judul = EXCLUDED.judul, status = 'DRAF', ringkasan = EXCLUDED.ringkasan,
                    rekomendasi = EXCLUDED.rekomendasi, halaman = EXCLUDED.halaman, konten = EXCLUDED.konten,
                    snapshot_data = EXCLUDED.snapshot_data, sumber_narasi = EXCLUDED.sumber_narasi, model_llm = EXCLUDED.model_llm,
                    prompt_versi = EXCLUDED.prompt_versi, prompt_hash = EXCLUDED.prompt_hash, galat = EXCLUDED.galat,
                    disusun_oleh_id = EXCLUDED.disusun_oleh_id, diperbarui = NOW()
              WHERE b.status IN ('DRAF', 'GAGAL', 'DIPROSES')
             RETURNING id",
        )
        .bind(kode_brief(konteks.periode))
        .bind(&label)
        .bind(format!("Policy brief {label}"))
        .bind(konten.ringkasan())
        .bind(json!(konten.rekomendasi()))
        .bind(konten.halaman())
        .bind(&isi)
        .bind(json!(konteks))
        .bind(&konten.penyusun)
        .bind(draf.llm.map(|l| l.0))
        .bind(draf.llm.map(|l| l.1))
        .bind(draf.llm.map(|l| l.2))
        .bind(&konten.catatan)
        .bind(aktor)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("brief_simpan", e))?;
        let Some(id) = id else {
            return Err(KernelError::Conflict("Brief untuk periode ini sudah diajukan atau disetujui".into()));
        };
        sqlx::query(
            "INSERT INTO policy_brief_versi (brief_id, versi, konten, oleh)
             SELECT $1, COALESCE(MAX(versi), 0) + 1, $2, $3 FROM policy_brief_versi WHERE brief_id = $1",
        )
        .bind(id)
        .bind(&isi)
        .bind(aktor)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("brief_versi", e))?;
        let event = AuditWriteEvent {
            sesudah: Some(json!({ "status": "DRAF", "periode": label })),
            metadata: Some(json!({ "penyusun": konten.penyusun, "model_llm": draf.llm.map(|l| l.0), "catatan": konten.catatan })),
            ..AuditWriteEvent::baru(Some(aktor), "GENERATE_BRIEF", "policy_brief", id.to_string())
        }
        .with_principal(Some(principal));
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("brief_commit", e))?;
        self.brief_detail(&id.to_string()).await?.ok_or_else(|| KernelError::Internal("brief tersimpan tidak terbaca".into()))
    }

    /// Sends drafts to review, or approves reviewed briefs. Nobody approves a brief they wrote themselves.
    /// Returns how many moved.
    pub async fn brief_pindah(
        &self,
        rujukan: &[String],
        setujui: bool,
        aktor: Uuid,
        principal: &Principal,
    ) -> Result<usize, KernelError> {
        let (dari, ke, aksi) =
            if setujui { ("TELAAH", "DISETUJUI", "BRIEF_SETUJUI") } else { ("DRAF", "TELAAH", "BRIEF_TELAAH") };
        let mut tx = self.pool.begin().await.map_err(|e| map_db("brief_pindah_begin", e))?;
        let pindah: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE policy_brief SET status = $2::status_brief, diperbarui = NOW()
              WHERE (id::text = ANY($1) OR kode = ANY($1)) AND status = $3::status_brief AND NOT ($4 AND disusun_oleh_id = $5)
              RETURNING id",
        )
        .bind(rujukan)
        .bind(ke)
        .bind(dari)
        .bind(setujui)
        .bind(aktor)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("brief_pindah", e))?;
        for id in &pindah {
            let event = AuditWriteEvent {
                sebelum: Some(json!({ "status": dari })),
                sesudah: Some(json!({ "status": ke })),
                ..AuditWriteEvent::baru(Some(aktor), aksi, "policy_brief", id.to_string())
            }
            .with_principal(Some(principal));
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("brief_pindah_commit", e))?;
        Ok(pindah.len())
    }
}
