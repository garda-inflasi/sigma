//! Master data: reference lists with their counts, and the proposal queue that changes commodities and markets.
//!
//! Approving a proposal writes its values to the master table in the same transaction.

use kernel::{KernelError, Principal};
use master::langsung::EntitasLangsung;
use master::usulan::{Entitas, GalatMaster, Jenis, Keputusan, Penolakan, validasi};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_secondary::PgSecondaryOps;

type Hasil<T> = Result<T, GalatMaster>;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

fn kode_sql(e: &sqlx::Error) -> Option<String> {
    e.as_database_error().and_then(|d| d.code()).map(|c| c.into_owned())
}

/// `LIKE` pattern of a search text, with its wildcards taken literally.
pub(crate) fn pola_cari(q: Option<&str>) -> Option<String> {
    let q = q.map(str::trim).filter(|s| !s.is_empty())?;
    let aman = q.to_lowercase().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    Some(format!("%{aman}%"))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PedagangFilter {
    pub pasar_id: Option<String>,
    pub aktif: Option<bool>,
    pub q: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PerubahanFilter {
    pub status: Option<String>,
    pub entitas: Option<String>,
    pub entitas_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LokasiFilter {
    pub jenis: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub q: Option<String>,
}

/// A proposal as submitted; values are checked by [`master::usulan::validasi`].
#[derive(Debug, Clone)]
pub struct UsulanBaru<'a> {
    pub entitas: &'a str,
    pub entitas_id: &'a str,
    pub jenis: &'a str,
    pub perubahan: &'a Map<String, Value>,
    pub alasan: Option<&'a str>,
}

const KECAMATAN_SQL: &str = "SELECT k.id::text AS id, k.kode, k.nama, k.kabupaten_kode,
       COALESCE(kb.nama, k.kabupaten_kode) AS kabupaten_nama, k.kode_dagri
  FROM kecamatan k LEFT JOIN kabupaten kb ON kb.kode = k.kabupaten_kode";

const PERUBAHAN_SQL: &str = "SELECT p.id::text AS id, p.kode, p.entitas, p.entitas_id,
       COALESCE(CASE p.entitas
                  WHEN 'komoditas' THEN (SELECT k.nama FROM komoditas k WHERE k.kode = p.entitas_id)
                  WHEN 'pasar' THEN (SELECT s.nama FROM pasar s WHERE s.kode = p.entitas_id)
                END, p.perubahan->>'nama') AS entitas_nama,
       p.jenis, p.versi, p.status::text AS status, p.alasan, p.alasan_penolakan, p.perubahan,
       COALESCE(p.sebelum, '{}'::jsonb) AS sebelum,
       (SELECT COALESCE(jsonb_agg(jsonb_build_object('bidang', d.key, 'sebelum', p.sebelum->d.key, 'sesudah', d.value)
                                  ORDER BY d.key), '[]'::jsonb)
          FROM jsonb_each(p.perubahan) d) AS diff,
       jsonb_build_object('id', p.diajukan_oleh_id::text, 'nama', COALESCE(ua.nama, '')) AS diajukan_oleh, p.dibuat_pada,
       CASE WHEN p.disetujui_oleh_id IS NOT NULL
            THEN jsonb_build_object('id', p.disetujui_oleh_id::text, 'nama', COALESCE(us.nama, '')) END AS disetujui_oleh,
       p.disetujui_pada,
       CASE WHEN p.ditolak_oleh_id IS NOT NULL
            THEN jsonb_build_object('id', p.ditolak_oleh_id::text, 'nama', COALESCE(ut.nama, '')) END AS ditolak_oleh,
       p.ditolak_pada
  FROM perubahan_master p
  LEFT JOIN pengguna ua ON ua.id = p.diajukan_oleh_id
  LEFT JOIN pengguna us ON us.id = p.disetujui_oleh_id
  LEFT JOIN pengguna ut ON ut.id = p.ditolak_oleh_id";

/// Versions of a commodity, newest first; a version is valid until the next one starts.
const VERSI_SQL: &str = "SELECT id::text AS id, versi, nama, kategori, satuan, harga_acuan, shelf_life_hari, pilot, berlaku_dari,
       LAG(berlaku_dari) OVER w AS berlaku_sampai, perubahan_id::text AS perubahan_id
  FROM komoditas_versi WHERE komoditas_kode = $1
WINDOW w AS (ORDER BY berlaku_dari DESC, id DESC)
 ORDER BY berlaku_dari DESC, id DESC";

impl PgSecondaryOps {
    pub async fn get_komoditas_versi(&self, kode: &str) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(&format!("SELECT to_jsonb(t) FROM ({VERSI_SQL}) t"))
            .bind(kode)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("komoditas_versi", e))
    }

    /// The commodity with its versions and the proposal waiting for a decision, if any.
    pub async fn get_komoditas_detail(&self, kode: &str) -> Result<Option<Value>, KernelError> {
        let baris: Option<Value> = sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT id::text AS id, kode, nama, satuan, kategori, harga_acuan, status::text AS status, versi, pilot,
                       shelf_life_hari
                  FROM komoditas WHERE kode = $1) t",
        )
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("komoditas_detail", e))?;
        let Some(mut detail) = baris else { return Ok(None) };
        let menunggu: Option<Value> = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) FROM ({PERUBAHAN_SQL}
              WHERE p.entitas = 'komoditas' AND p.entitas_id = $1 AND p.status = 'MENUNGGU' LIMIT 1) t"
        ))
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("komoditas_menunggu", e))?;
        detail["riwayat_versi"] = self.get_komoditas_versi(kode).await?.into();
        detail["perubahan_menunggu"] = menunggu.into();
        Ok(Some(detail))
    }

    pub async fn list_kecamatan(
        &self,
        kabupaten_kode: Option<&str>,
        q: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        const KONDISI: &str = "($1::text IS NULL OR k.kabupaten_kode = $1)
            AND ($2::text IS NULL OR LOWER(k.kode) LIKE $2 OR LOWER(k.nama) LIKE $2)";
        let cari = pola_cari(q);
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM kecamatan k WHERE {KONDISI}"))
            .bind(kabupaten_kode)
            .bind(cari.as_deref())
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("count_kecamatan", e))?;
        let rows = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) FROM ({KECAMATAN_SQL} WHERE {KONDISI} ORDER BY k.kode LIMIT $3 OFFSET $4) t"
        ))
        .bind(kabupaten_kode)
        .bind(cari.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_kecamatan", e))?;
        Ok((rows, total))
    }

    pub async fn get_kecamatan_detail(&self, kode: &str) -> Result<Option<Value>, KernelError> {
        sqlx::query_scalar(&format!("SELECT to_jsonb(t) FROM ({KECAMATAN_SQL} WHERE k.kode = $1) t"))
            .bind(kode)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("get_kecamatan_detail", e))
    }

    /// Units with the number of commodities that use them.
    pub async fn list_satuan(&self, q: Option<&str>) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT s.id::text AS id, s.kode, s.nama, COUNT(k.kode) AS jumlah_komoditas
                  FROM satuan s LEFT JOIN komoditas k ON k.satuan = s.kode
                 WHERE $1::text IS NULL OR LOWER(s.kode) LIKE $1 OR LOWER(s.nama) LIKE $1
                 GROUP BY s.id, s.kode, s.nama ORDER BY s.kode) t",
        )
        .bind(pola_cari(q))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_satuan", e))
    }

    /// Traders with their market and the number of price entries that name them.
    pub async fn list_pedagang(
        &self,
        filter: &PedagangFilter,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        const KONDISI: &str = "($1::text IS NULL OR p.pasar_id = $1) AND ($2::bool IS NULL OR p.aktif = $2)
            AND ($3::text IS NULL OR LOWER(p.kode) LIKE $3 OR LOWER(p.nama) LIKE $3)";
        let cari = pola_cari(filter.q.as_deref());
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM pedagang p WHERE {KONDISI}"))
            .bind(filter.pasar_id.as_deref())
            .bind(filter.aktif)
            .bind(cari.as_deref())
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("count_pedagang", e))?;
        // The entries are counted after LIMIT, so only for the traders on this page.
        let rows = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) || jsonb_build_object('jumlah_entri',
                      (SELECT COUNT(*) FROM entri_harga e WHERE e.pasar_id = t.pasar_id AND e.kode_pedagang = t.kode))
               FROM (SELECT p.id::text AS id, p.pasar_id, COALESCE(ps.nama, p.pasar_id) AS pasar_nama, p.kode, p.nama,
                            p.aktif
                       FROM pedagang p LEFT JOIN pasar ps ON ps.kode = p.pasar_id
                      WHERE {KONDISI} ORDER BY p.pasar_id, p.kode LIMIT $4 OFFSET $5) t
              ORDER BY t.pasar_id, t.kode"
        ))
        .bind(filter.pasar_id.as_deref())
        .bind(filter.aktif)
        .bind(cari.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_pedagang", e))?;
        Ok((rows, total))
    }

    pub async fn get_wilayah_detail(&self, kode: &str) -> Result<Option<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT kb.id::text AS id, kb.kode, kb.nama, kb.provinsi_kode, kb.jenis, kb.ibukota, kb.lat, kb.lng,
                       (SELECT COUNT(*) FROM kecamatan WHERE kabupaten_kode = kb.kode) AS jumlah_kecamatan,
                       (SELECT COUNT(*) FROM pasar WHERE kabupaten_kode = kb.kode) AS jumlah_pasar
                  FROM kabupaten kb WHERE kb.kode = $1) t",
        )
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_wilayah_detail", e))
    }

    pub async fn get_pasar_detail(&self, kode: &str) -> Result<Option<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT p.id::text AS id, p.kode, p.nama, p.kabupaten_kode, COALESCE(kb.nama, p.kabupaten_kode) AS kabupaten_nama,
                       p.kecamatan_kode, kc.nama AS kecamatan_nama, p.lat, p.lng, p.radius_meter, p.aktif, p.versi,
                       (SELECT COUNT(*) FROM pedagang WHERE pasar_id = p.kode) AS jumlah_pedagang
                  FROM pasar p
                  LEFT JOIN kabupaten kb ON kb.kode = p.kabupaten_kode
                  LEFT JOIN kecamatan kc ON kc.kode = p.kecamatan_kode
                 WHERE p.kode = $1) t",
        )
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_pasar_detail", e))
    }

    /// Delete a commodity or market that nothing refers to and that has no pending proposal.
    pub async fn hapus_master_tx(
        &self,
        entitas: Entitas,
        kode: &str,
        aktor: Option<Uuid>,
        principal: Option<&Principal>,
    ) -> Hasil<()> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("hapus_master_begin", e))?;
        let Some(sebelum) = baris_terkunci(&mut tx, entitas, kode).await? else {
            return Err(Penolakan::EntitasTidakAda.into());
        };
        let ada_usulan: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM perubahan_master WHERE entitas = $1 AND entitas_id = $2 AND status = 'MENUNGGU')",
        )
        .bind(entitas.tabel())
        .bind(kode)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("hapus_master_usulan", e))?;
        if ada_usulan {
            return Err(Penolakan::AdaUsulan.into());
        }
        sqlx::query(&format!("DELETE FROM {} WHERE kode = $1", entitas.tabel()))
            .bind(kode)
            .execute(&mut *tx)
            .await
            .map_err(|e| match kode_sql(&e).as_deref() {
                Some("23503") => GalatMaster::Ditolak(Penolakan::Dirujuk),
                _ => map_db("hapus_master_exec", e).into(),
            })?;
        let event = AuditWriteEvent {
            sebelum: Some(sebelum),
            ..AuditWriteEvent::baru(aktor, format!("HAPUS_{}", entitas.tabel().to_uppercase()), entitas.tabel(), kode)
        };
        record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("hapus_master_commit", e))?;
        Ok(())
    }

    /// Pending proposals are served oldest first, decided ones newest first.
    pub async fn list_perubahan_master(
        &self,
        filter: &PerubahanFilter,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        const KONDISI: &str = "($1::text IS NULL OR p.status::text = $1) AND ($2::text IS NULL OR p.entitas = $2)
            AND ($3::text IS NULL OR p.entitas_id = $3)";
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM perubahan_master p WHERE {KONDISI}"))
            .bind(filter.status.as_deref())
            .bind(filter.entitas.as_deref())
            .bind(filter.entitas_id.as_deref())
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("count_perubahan", e))?;
        let urut = if filter.status.as_deref() == Some("MENUNGGU") { "ASC" } else { "DESC" };
        let rows = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) FROM ({PERUBAHAN_SQL} WHERE {KONDISI}
               ORDER BY p.dibuat_pada {urut}, p.id {urut} LIMIT $4 OFFSET $5) t"
        ))
        .bind(filter.status.as_deref())
        .bind(filter.entitas.as_deref())
        .bind(filter.entitas_id.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_perubahan", e))?;
        Ok((rows, total))
    }

    pub async fn get_perubahan_detail(&self, id: i64) -> Hasil<Value> {
        sqlx::query_scalar(&format!("SELECT to_jsonb(t) FROM ({PERUBAHAN_SQL} WHERE p.id = $1) t"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("get_perubahan_detail", e))?
            .ok_or_else(|| Penolakan::UsulanTidakAda.into())
    }

    /// Store a proposal with the current values next to the proposed ones; unchanged fields are dropped.
    pub async fn create_perubahan_master_tx(
        &self,
        usulan: &UsulanBaru<'_>,
        aktor: Uuid,
        principal: Option<&Principal>,
    ) -> Hasil<i64> {
        let entitas = Entitas::parse(usulan.entitas)?;
        let jenis = Jenis::parse(usulan.jenis)?;
        let mut isi = validasi(entitas, jenis, usulan.entitas_id, usulan.perubahan)?;

        let mut tx = self.pool.begin().await.map_err(|e| map_db("usulan_begin", e))?;
        let kini = baris_terkunci(&mut tx, entitas, usulan.entitas_id).await?;
        let mut sebelum = Map::new();
        let (versi, kabupaten) = match (jenis, &kini) {
            (Jenis::Tambah, Some(_)) => return Err(Penolakan::KodeSudahAda.into()),
            (Jenis::Tambah, None) => (1, isi.get("kabupaten_kode").and_then(Value::as_str).map(str::to_string)),
            (Jenis::Ubah, None) => return Err(Penolakan::EntitasTidakAda.into()),
            (Jenis::Ubah, Some(baris)) => {
                if baris["status"] == "DIARSIPKAN" {
                    return Err(Penolakan::StatusTidakSesuai.into());
                }
                isi.retain(|bidang, nilai| !sama(&baris[bidang.as_str()], nilai));
                if isi.is_empty() {
                    return Err(Penolakan::TanpaPerubahan.into());
                }
                sebelum.extend(isi.keys().map(|b| (b.clone(), baris[b.as_str()].clone())));
                (versi_baris(baris) + 1, baris["kabupaten_kode"].as_str().map(str::to_string))
            }
        };
        periksa_rujukan(&mut tx, &isi, kabupaten.as_deref()).await?;
        let id = simpan_usulan(&mut tx, entitas, usulan.entitas_id, jenis.nama(), versi, &isi, &sebelum, usulan.alasan, aktor)
            .await?;
        if entitas == Entitas::Komoditas && jenis == Jenis::Ubah {
            ubah_status(&mut tx, usulan.entitas_id, "MENUNGGU_PERSETUJUAN").await?;
        }
        let event = AuditWriteEvent {
            sebelum: Some(sebelum.into()),
            sesudah: Some(isi.into()),
            metadata: Some(json!({ "perubahan_id": id.to_string(), "jenis": jenis.nama(), "versi": versi, "alasan": usulan.alasan })),
            ..AuditWriteEvent::baru(Some(aktor), "AJUKAN_PERUBAHAN_MASTER", entitas.tabel(), usulan.entitas_id)
        };
        record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("usulan_commit", e))?;
        Ok(id)
    }

    /// Approve (and apply), reject or withdraw one pending proposal.
    pub async fn decide_perubahan_master_tx(
        &self,
        id: i64,
        keputusan: Keputusan,
        aktor: Uuid,
        alasan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Hasil<()> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("putusan_begin", e))?;
        putuskan(&mut tx, id, keputusan, aktor, alasan, principal).await?;
        tx.commit().await.map_err(|e| map_db("putusan_commit", e))?;
        Ok(())
    }

    /// `POST /v1/master/komoditas/bulk`: each code is decided on its own and reported in `rincian`.
    pub async fn bulk_komoditas_action_tx(
        &self,
        kodes: &[String],
        action: &str,
        aktor: Uuid,
        principal: Option<&Principal>,
    ) -> Result<Value, KernelError> {
        let (boleh, syarat): (&[&str], &str) = match action {
            "ajukan_perubahan" => (&["AKTIF"], "hanya komoditas berstatus Aktif yang dapat diajukan"),
            "setujui" => (&["MENUNGGU_PERSETUJUAN"], "hanya komoditas yang menunggu persetujuan yang dapat disetujui"),
            "arsipkan" => (
                &["AKTIF", "MENUNGGU_PERSETUJUAN"],
                "hanya komoditas Aktif atau menunggu persetujuan yang dapat diarsipkan",
            ),
            _ => return Err(KernelError::Validation("aksi harus ajukan_perubahan, setujui, atau arsipkan".into())),
        };
        let mut unik: Vec<&str> = Vec::new();
        for kode in kodes.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
            if !unik.contains(&kode) {
                unik.push(kode);
            }
        }
        if unik.is_empty() {
            return Err(KernelError::Validation("daftar kode komoditas wajib diisi".into()));
        }

        let (mut berhasil, mut gagal, mut rincian) = (Vec::new(), Vec::new(), Vec::new());
        for kode in unik {
            let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_komoditas_begin", e))?;
            let hasil = aksi_komoditas(&mut tx, kode, action, boleh, syarat, aktor, principal).await;
            let pesan = match hasil {
                Ok(()) => {
                    tx.commit().await.map_err(|e| map_db("bulk_komoditas_commit", e))?;
                    berhasil.push(kode);
                    String::new()
                }
                // Dropping the transaction undoes this code only.
                Err(GalatMaster::Ditolak(p)) => pesan_bulk(p),
                Err(GalatMaster::Lain(KernelError::Validation(m) | KernelError::Conflict(m))) => m,
                Err(GalatMaster::Lain(e)) => return Err(e),
            };
            if !pesan.is_empty() {
                gagal.push(kode);
            }
            rincian.push(json!({ "kode": kode, "berhasil": pesan.is_empty(), "pesan": pesan }));
        }
        if !berhasil.is_empty() {
            let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_komoditas_audit", e))?;
            let event = AuditWriteEvent {
                metadata: Some(json!({ "kode": berhasil, "gagal": gagal })),
                ..AuditWriteEvent::baru(
                    Some(aktor),
                    format!("BULK_{action}"),
                    "komoditas",
                    format!("{} komoditas", berhasil.len()),
                )
            };
            record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
            tx.commit().await.map_err(|e| map_db("bulk_komoditas_audit_commit", e))?;
        }
        Ok(json!({ "berhasil": berhasil.len(), "gagal": gagal.len(), "rincian": rincian }))
    }

    /// Agricultural centres and settlements shown on the map.
    pub async fn list_lokasi_spasial(
        &self,
        filter: &LokasiFilter,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        const KONDISI: &str = "($1::text IS NULL OR l.jenis = $1) AND ($2::text IS NULL OR l.kabupaten_kode = $2)
            AND ($3::text IS NULL OR LOWER(l.kode) LIKE $3 OR LOWER(l.nama) LIKE $3 OR LOWER(l.komoditas_utama) LIKE $3)";
        let cari = pola_cari(filter.q.as_deref());
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM lokasi_spasial l WHERE {KONDISI}"))
            .bind(filter.jenis.as_deref())
            .bind(filter.kabupaten_kode.as_deref())
            .bind(cari.as_deref())
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("count_lokasi_spasial", e))?;
        let rows = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(t) FROM (
                SELECT l.id::text AS id, l.kode, l.jenis, l.nama, l.kabupaten_kode,
                       COALESCE(kb.nama, l.kabupaten_kode) AS kabupaten_nama, l.kecamatan_kode, l.komoditas_utama,
                       l.luas_ha::float8 AS luas_ha, l.estimasi_panen_ton::float8 AS estimasi_panen_ton, l.populasi,
                       l.lat, l.lng, l.aktif, l.versi
                  FROM lokasi_spasial l LEFT JOIN kabupaten kb ON kb.kode = l.kabupaten_kode
                 WHERE {KONDISI} ORDER BY l.jenis, l.kode LIMIT $4 OFFSET $5) t"
        ))
        .bind(filter.jenis.as_deref())
        .bind(filter.kabupaten_kode.as_deref())
        .bind(cari.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_lokasi_spasial", e))?;
        Ok((rows, total))
    }

    /// Create a master row without a proposal; returns its code and version.
    pub async fn direct_master_create_tx(
        &self,
        e: &EntitasLangsung,
        isi: &Value,
        principal: Option<&Principal>,
    ) -> Hasil<(String, i32)> {
        let kode = e.periksa_kode(isi["kode"].as_str().unwrap_or_default())?;
        let nilai = e.validasi(isi, true)?;
        let mut kolom = vec!["kode"];
        let mut ekspresi = vec!["$1".to_string()];
        for b in e.bidang.iter().filter(|b| nilai.contains_key(b.nama)) {
            kolom.push(b.nama);
            ekspresi.push(format!("($2::jsonb->>'{}')::{}", b.nama, b.tipe_sql));
        }
        if e.jenis.is_some() {
            kolom.push("jenis");
            ekspresi.push("$3".into());
        }
        let sql = format!(
            "INSERT INTO {} ({}) SELECT {} WHERE $3::text IS NULL OR $3 <> ''",
            e.tabel,
            kolom.join(", "),
            ekspresi.join(", ")
        );
        let mut tx = self.pool.begin().await.map_err(|e| map_db("langsung_tambah_begin", e))?;
        sqlx::query(&sql)
            .bind(&kode)
            .bind(Value::Object(nilai.clone()))
            .bind(e.jenis)
            .execute(&mut *tx)
            .await
            .map_err(|err| galat_tulis("langsung_tambah", err))?;
        let event = AuditWriteEvent {
            sesudah: Some(nilai.into()),
            metadata: Some(json!({ "darurat_superadmin": true })),
            ..AuditWriteEvent::baru(None, "MASTER_LANGSUNG_TAMBAH", e.nama, &kode)
        };
        record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("langsung_tambah_commit", e))?;
        Ok((kode, 1))
    }

    /// Change the given columns of a master row; `versi` guards against overwriting a newer edit.
    pub async fn direct_master_update_tx(
        &self,
        e: &EntitasLangsung,
        kode: &str,
        isi: &Value,
        versi: Option<i32>,
        principal: Option<&Principal>,
    ) -> Hasil<i32> {
        let nilai = e.validasi(isi, false)?;
        let mut tx = self.pool.begin().await.map_err(|e| map_db("langsung_ubah_begin", e))?;
        // Trader codes are unique per market only.
        let pasar = if e.nama == "pedagang" { nilai.get("pasar_id").and_then(Value::as_str) } else { None };
        let kini = baris_langsung(&mut tx, e, kode, pasar).await?;
        let versi_kini = versi_baris(&kini);
        if e.berversi && versi.is_some_and(|v| v != versi_kini) {
            return Err(KernelError::Conflict(format!(
                "data sudah berubah (versi {versi_kini}); muat ulang sebelum menyimpan"
            ))
            .into());
        }
        let mut set: Vec<String> = e
            .bidang
            .iter()
            .filter(|b| nilai.contains_key(b.nama))
            .map(|b| format!("{0} = ($2::jsonb->>'{0}')::{1}", b.nama, b.tipe_sql))
            .collect();
        if e.berversi {
            set.push("versi = versi + 1".into());
        }
        if e.tabel == "lokasi_spasial" {
            set.push("diperbarui_pada = NOW()".into());
        }
        sqlx::query(&format!("UPDATE {} SET {} WHERE id::text = $1", e.tabel, set.join(", ")))
            .bind(id_baris(&kini))
            .bind(Value::Object(nilai.clone()))
            .execute(&mut *tx)
            .await
            .map_err(|err| galat_tulis("langsung_ubah", err))?;
        let versi_baru = if e.berversi { versi_kini + 1 } else { 1 };
        let event = AuditWriteEvent {
            sebelum: Some(kini),
            sesudah: Some(nilai.into()),
            metadata: Some(json!({ "darurat_superadmin": true, "versi": versi_baru })),
            ..AuditWriteEvent::baru(None, "MASTER_LANGSUNG_UBAH", e.nama, kode)
        };
        record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("langsung_ubah_commit", e))?;
        Ok(versi_baru)
    }

    pub async fn direct_master_delete_tx(
        &self,
        e: &EntitasLangsung,
        kode: &str,
        principal: Option<&Principal>,
    ) -> Hasil<()> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("langsung_hapus_begin", e))?;
        let kini = baris_langsung(&mut tx, e, kode, None).await?;
        sqlx::query(&format!("DELETE FROM {} WHERE id::text = $1", e.tabel))
            .bind(id_baris(&kini))
            .execute(&mut *tx)
            .await
            .map_err(|err| match kode_sql(&err).as_deref() {
                Some("23503") => GalatMaster::Ditolak(Penolakan::Dirujuk),
                _ => map_db("langsung_hapus", err).into(),
            })?;
        let event = AuditWriteEvent {
            sebelum: Some(kini),
            metadata: Some(json!({ "darurat_superadmin": true })),
            ..AuditWriteEvent::baru(None, "MASTER_LANGSUNG_HAPUS", e.nama, kode)
        };
        record_audit_tx(&mut tx, &event.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("langsung_hapus_commit", e))?;
        Ok(())
    }
}

fn id_baris(baris: &Value) -> String {
    baris["id"].as_str().map_or_else(|| baris["id"].to_string(), str::to_string)
}

/// Constraint failures of a direct edit are mistakes in the request, not server errors.
fn galat_tulis(ctx: &str, e: sqlx::Error) -> GalatMaster {
    match kode_sql(&e).as_deref() {
        Some("23505") => Penolakan::KodeSudahAda.into(),
        Some("23503") => KernelError::Validation("data yang dirujuk (wilayah, pasar, atau satuan) tidak ada".into()).into(),
        Some("23514") => KernelError::Validation("nilai melanggar aturan data master".into()).into(),
        _ => map_db(ctx, e).into(),
    }
}

/// The one row with this code, locked. A trader code used in several markets needs `pasar`.
async fn baris_langsung(
    tx: &mut Transaction<'_, Postgres>,
    e: &EntitasLangsung,
    kode: &str,
    pasar: Option<&str>,
) -> Hasil<Value> {
    let saring = match (e.jenis, pasar) {
        (Some(_), _) => "AND t.jenis = $2",
        (None, Some(_)) => "AND t.pasar_id = $2",
        (None, None) => "AND $2::text IS NULL",
    };
    let sql = format!("SELECT to_jsonb(t) FROM {} t WHERE t.kode = $1 {saring} LIMIT 2 FOR UPDATE", e.tabel);
    let mut rows: Vec<Value> = sqlx::query_scalar(&sql)
        .bind(kode)
        .bind(e.jenis.or(pasar))
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| map_db("langsung_baris", e))?;
    match (rows.len(), rows.pop()) {
        (1, Some(baris)) => Ok(baris),
        (0, _) => Err(Penolakan::EntitasTidakAda.into()),
        _ => Err(KernelError::Conflict("kode ini dipakai di beberapa pasar; sertakan pasar_id".into()).into()),
    }
}

fn pesan_bulk(p: Penolakan) -> String {
    match p {
        Penolakan::PemisahanTugas => "Anda yang mengajukan usulan ini; perlu penyetuju lain".into(),
        Penolakan::Kedaluwarsa => "Data berubah sejak usulan diajukan; tolak usulan ini lalu ajukan ulang".into(),
        Penolakan::UsulanMenunggu => "Sudah ada usulan yang menunggu persetujuan".into(),
        Penolakan::EntitasTidakAda => "Komoditas tidak ditemukan".into(),
        lain => lain.rincian().2.into(),
    }
}

/// Same value in JSON terms; `1` and `1.0` are the same number.
fn sama(a: &Value, b: &Value) -> bool {
    a == b || matches!((a.as_f64(), b.as_f64()), (Some(x), Some(y)) if x == y)
}

fn versi_baris(baris: &Value) -> i32 {
    baris["versi"].as_i64().and_then(|v| i32::try_from(v).ok()).unwrap_or(0)
}

/// The master row as JSON, locked until the end of the transaction.
async fn baris_terkunci(tx: &mut Transaction<'_, Postgres>, entitas: Entitas, kode: &str) -> Hasil<Option<Value>> {
    sqlx::query_scalar(&format!("SELECT to_jsonb(t) FROM {} t WHERE t.kode = $1 FOR UPDATE", entitas.tabel()))
        .bind(kode)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| map_db("baris_master", e).into())
}

/// The unit, regency and district a proposal names must exist, and the district must lie in the regency.
async fn periksa_rujukan(
    tx: &mut Transaction<'_, Postgres>,
    isi: &Map<String, Value>,
    kabupaten: Option<&str>,
) -> Hasil<()> {
    let ambil = |b: &str| isi.get(b).and_then(Value::as_str);
    let (satuan, kabupaten_ok, kecamatan): (bool, bool, bool) = sqlx::query_as(
        "SELECT $1::text IS NULL OR EXISTS (SELECT 1 FROM satuan WHERE kode = $1),
                $2::text IS NULL OR EXISTS (SELECT 1 FROM kabupaten WHERE kode = $2),
                $3::text IS NULL OR EXISTS (SELECT 1 FROM kecamatan WHERE kode = $3 AND kabupaten_kode = $4)",
    )
    .bind(ambil("satuan"))
    .bind(ambil("kabupaten_kode"))
    .bind(ambil("kecamatan_kode"))
    .bind(kabupaten)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| map_db("rujukan_master", e))?;
    let pesan = match (satuan, kabupaten_ok, kecamatan) {
        (false, ..) => "satuan belum terdaftar",
        (_, false, _) => "kabupaten tidak dikenal",
        (.., false) => "kecamatan tidak ada di kabupaten pasar ini",
        _ => return Ok(()),
    };
    Err(KernelError::Validation(pesan.into()).into())
}

#[allow(clippy::too_many_arguments)]
async fn simpan_usulan(
    tx: &mut Transaction<'_, Postgres>,
    entitas: Entitas,
    kode: &str,
    jenis: &str,
    versi: i32,
    isi: &Map<String, Value>,
    sebelum: &Map<String, Value>,
    alasan: Option<&str>,
    aktor: Uuid,
) -> Hasil<i64> {
    sqlx::query_scalar(
        "INSERT INTO perubahan_master (entitas, entitas_id, jenis, versi, perubahan, sebelum, alasan, diajukan_oleh_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(entitas.tabel())
    .bind(kode)
    .bind(jenis)
    .bind(versi)
    .bind(Value::Object(isi.clone()))
    .bind(Value::Object(sebelum.clone()))
    .bind(alasan)
    .bind(aktor)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| match kode_sql(&e).as_deref() {
        Some("23505") => GalatMaster::Ditolak(Penolakan::UsulanMenunggu),
        _ => map_db("simpan_usulan", e).into(),
    })
}

async fn ubah_status(tx: &mut Transaction<'_, Postgres>, kode: &str, status: &str) -> Hasil<()> {
    sqlx::query("UPDATE komoditas SET status = $2::status_master WHERE kode = $1")
        .bind(kode)
        .bind(status)
        .execute(&mut **tx)
        .await
        .map_err(|e| map_db("status_komoditas", e))?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct UsulanTersimpan {
    entitas: String,
    entitas_id: String,
    jenis: String,
    versi: i32,
    perubahan: Value,
    status: String,
    diajukan_oleh_id: Uuid,
}

async fn putuskan(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    keputusan: Keputusan,
    aktor: Uuid,
    alasan: Option<&str>,
    principal: Option<&Principal>,
) -> Hasil<()> {
    let p: UsulanTersimpan = sqlx::query_as(
        "SELECT entitas, entitas_id, jenis, versi, perubahan, status::text AS status, diajukan_oleh_id
           FROM perubahan_master WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("putusan_baca", e))?
    .ok_or(Penolakan::UsulanTidakAda)?;
    if p.status != "MENUNGGU" {
        return Err(Penolakan::BukanMenunggu.into());
    }
    keputusan.periksa(p.diajukan_oleh_id == aktor)?;
    let entitas = Entitas::parse(&p.entitas)?;

    let mut event = AuditWriteEvent::baru(
        Some(aktor),
        format!("{}_PERUBAHAN_MASTER", keputusan.nama()),
        entitas.tabel(),
        &p.entitas_id,
    );
    event.metadata = Some(json!({ "perubahan_id": id.to_string(), "jenis": p.jenis, "versi": p.versi, "alasan": alasan }));

    if keputusan == Keputusan::Setujui {
        event.sebelum = terapkan(tx, id, entitas, &p, aktor).await?;
        sqlx::query(
            "UPDATE perubahan_master SET status = 'DISETUJUI', disetujui_oleh_id = $2, disetujui_pada = NOW() WHERE id = $1",
        )
        .bind(id)
        .bind(aktor)
        .execute(&mut **tx)
        .await
        .map_err(|e| map_db("putusan_setujui", e))?;
        event.sesudah = baris_terkunci(tx, entitas, &p.entitas_id).await?;
    } else {
        let alasan = match (keputusan, alasan) {
            (Keputusan::Batalkan, None) => "Dibatalkan pengaju".to_string(),
            (Keputusan::Batalkan, Some(a)) => format!("Dibatalkan pengaju: {a}"),
            (_, a) => a.ok_or_else(|| KernelError::Validation("alasan penolakan wajib diisi".into()))?.to_string(),
        };
        sqlx::query(
            "UPDATE perubahan_master
                SET status = 'DITOLAK', ditolak_oleh_id = $2, ditolak_pada = NOW(), alasan_penolakan = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(aktor)
        .bind(alasan)
        .execute(&mut **tx)
        .await
        .map_err(|e| map_db("putusan_tolak", e))?;
        if entitas == Entitas::Komoditas {
            sqlx::query("UPDATE komoditas SET status = 'AKTIF' WHERE kode = $1 AND status = 'MENUNGGU_PERSETUJUAN'")
                .bind(&p.entitas_id)
                .execute(&mut **tx)
                .await
                .map_err(|e| map_db("putusan_status", e))?;
        }
    }
    record_audit_tx(tx, &event.with_principal(principal)).await?;
    Ok(())
}

/// Write an approved proposal to its master table; returns the row as it was before.
async fn terapkan(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    entitas: Entitas,
    p: &UsulanTersimpan,
    aktor: Uuid,
) -> Hasil<Option<Value>> {
    // Trigger `trg_komoditas_versi` stores which proposal and which user produced the new version.
    sqlx::query("SELECT set_config('garda.perubahan_master_id', $1, true), set_config('garda.aktor_id', $2, true)")
        .bind(id.to_string())
        .bind(aktor.to_string())
        .execute(&mut **tx)
        .await
        .map_err(|e| map_db("terapkan_konteks", e))?;
    let kini = baris_terkunci(tx, entitas, &p.entitas_id).await?;
    let kosong = Map::new();
    let isi = p.perubahan.as_object().unwrap_or(&kosong);
    let tambah = p.jenis == "TAMBAH";
    match &kini {
        Some(_) if tambah => return Err(Penolakan::KodeSudahAda.into()),
        None if !tambah => return Err(Penolakan::EntitasTidakAda.into()),
        Some(b) if versi_baris(b) + 1 != p.versi || b["status"] == "DIARSIPKAN" => {
            return Err(Penolakan::Kedaluwarsa.into());
        }
        _ => {}
    }
    let kabupaten = kini.as_ref().map_or(isi.get("kabupaten_kode"), |b| b.get("kabupaten_kode")).and_then(Value::as_str);
    periksa_rujukan(tx, isi, kabupaten).await?;

    // Column names come from the fixed field list of the entity, only the values from the proposal.
    let bidang: Vec<_> = entitas
        .bidang()
        .iter()
        .filter(|b| isi.contains_key(b.nama) && (tambah || b.nama != "kabupaten_kode"))
        .collect();
    let nama: Vec<&str> = bidang.iter().map(|b| b.nama).collect();
    let nilai: Vec<String> = bidang.iter().map(|b| format!("($3::jsonb->>'{}')::{}", b.nama, b.tipe_sql)).collect();
    let sql = if tambah {
        format!(
            "INSERT INTO {} (kode, versi, {}) VALUES ($1, $2, {})",
            entitas.tabel(),
            nama.join(", "),
            nilai.join(", ")
        )
    } else {
        let mut set: Vec<String> = nama.iter().zip(&nilai).map(|(n, v)| format!("{n} = {v}")).collect();
        if entitas == Entitas::Komoditas {
            set.push("status = 'AKTIF'".into());
        }
        set.push("versi = $2".into());
        // The proposal is mentioned even when it changes no field (`TINJAU`).
        format!("UPDATE {} SET {} WHERE kode = $1 AND $3::jsonb IS NOT NULL", entitas.tabel(), set.join(", "))
    };
    sqlx::query(&sql)
        .bind(&p.entitas_id)
        .bind(if tambah { 1 } else { p.versi })
        .bind(&p.perubahan)
        .execute(&mut **tx)
        .await
        .map_err(|e| match kode_sql(&e).as_deref() {
            Some("23505") => GalatMaster::Ditolak(Penolakan::KodeSudahAda),
            _ => map_db("terapkan_usulan", e).into(),
        })?;
    Ok(kini)
}

async fn aksi_komoditas(
    tx: &mut Transaction<'_, Postgres>,
    kode: &str,
    action: &str,
    boleh: &[&str],
    syarat: &str,
    aktor: Uuid,
    principal: Option<&Principal>,
) -> Hasil<()> {
    let baris = baris_terkunci(tx, Entitas::Komoditas, kode).await?.ok_or(Penolakan::EntitasTidakAda)?;
    let status = baris["status"].as_str().unwrap_or_default();
    if !boleh.contains(&status) {
        return Err(KernelError::Validation(format!("Status {status} tidak sesuai: {syarat}")).into());
    }
    let menunggu: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM perubahan_master WHERE entitas = 'komoditas' AND entitas_id = $1 AND status = 'MENUNGGU' FOR UPDATE",
    )
    .bind(kode)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("bulk_usulan", e))?;
    match action {
        "ajukan_perubahan" => {
            let kosong = Map::new();
            let alasan = Some("Diajukan lewat aksi massal");
            simpan_usulan(tx, Entitas::Komoditas, kode, "TINJAU", versi_baris(&baris) + 1, &kosong, &kosong, alasan, aktor)
                .await?;
            ubah_status(tx, kode, "MENUNGGU_PERSETUJUAN").await
        }
        "setujui" => match menunggu {
            Some(id) => putuskan(tx, id, Keputusan::Setujui, aktor, None, principal).await,
            None => {
                sqlx::query("UPDATE komoditas SET status = 'AKTIF', versi = versi + 1 WHERE kode = $1")
                    .bind(kode)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| map_db("bulk_setujui", e))?;
                Ok(())
            }
        },
        _ => {
            ubah_status(tx, kode, "DIARSIPKAN").await?;
            // An archived commodity cannot change any more, so its pending proposal is closed too.
            sqlx::query(
                "UPDATE perubahan_master
                    SET status = 'DITOLAK', ditolak_oleh_id = $2, ditolak_pada = NOW(), alasan_penolakan = 'Komoditas diarsipkan'
                  WHERE id = $1",
            )
            .bind(menunggu)
            .bind(aktor)
            .execute(&mut **tx)
            .await
            .map_err(|e| map_db("bulk_arsipkan", e))?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_in_a_search_text_are_literal() {
        assert_eq!(pola_cari(Some(" 50%_A ")), Some("%50\\%\\_a%".into()));
        assert_eq!(pola_cari(Some("  ")), None);
        assert_eq!(pola_cari(None), None);
    }

    #[test]
    fn numbers_compare_by_value() {
        assert!(sama(&json!(5), &json!(5.0)));
        assert!(!sama(&json!("5"), &json!(5)));
        assert!(sama(&Value::Null, &Value::Null));
    }
}
