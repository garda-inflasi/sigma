//! Tasks as their coordinator makes them.

use async_trait::async_trait;
use kernel::{Principal, RepoError};
use lapangan::application::ports::outbound::{
    KelolaTugasTx, KelolaTugasUow, Penerima, PenerimaQueries, TugasTersimpan,
};
use lapangan::domain::tugas::{Cakupan, RencanaTugas, TugasId};
use notifikasi::domain::push::JenisPush;
use pg_shared::audit_tx::AuditWriteEvent;
use pg_shared::outbox::{self, Peristiwa};
use serde_json::{Value, json};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::PgAppTx;
use crate::galat::di;
use crate::repos::lapangan::{PgLapangan, rusak};

/// Active accounts that may record prices, by role or by a permission of their own.
async fn penerima(
    db: impl PgExecutor<'_>,
    ids: Option<&[Uuid]>,
    kabupaten_kode: Option<&str>,
) -> Result<Vec<Penerima>, RepoError> {
    sqlx::query_as!(
        Penerima,
        "SELECT u.id, u.nama, u.kabupaten_kode FROM pengguna u
          WHERE u.status = 'AKTIF' AND ($1::uuid[] IS NULL OR u.id = ANY($1))
            AND ($2::text IS NULL OR u.kabupaten_kode = $2)
            AND (EXISTS (SELECT 1 FROM role_permissions rp
                          WHERE rp.role_kunci::text = u.peran::text AND rp.permission_nama = 'harga.input')
                 OR EXISTS (SELECT 1 FROM user_permissions up
                             WHERE up.pengguna_id = u.id AND up.permission_nama = 'harga.input'
                               AND (up.berlaku_sampai IS NULL OR up.berlaku_sampai > NOW())))
          ORDER BY u.nama, u.id",
        ids,
        kabupaten_kode
    )
    .fetch_all(db)
    .await
    .map_err(di("tugas_penerima"))
}

#[async_trait]
impl PenerimaQueries for PgLapangan {
    async fn penerima(&self, kabupaten_kode: Option<&str>) -> Result<Vec<Penerima>, RepoError> {
        penerima(self.pool(), None, kabupaten_kode).await
    }
}

struct Tx(PgAppTx);

#[async_trait]
impl KelolaTugasUow for PgLapangan {
    async fn mulai(&self) -> Result<Box<dyn KelolaTugasTx>, RepoError> {
        Ok(Box::new(Tx(PgAppTx::mulai(self.pool()).await?)))
    }
}

fn jejak(r: &RencanaTugas) -> Value {
    json!({
        "judul": r.judul, "pasar_id": r.pasar_id, "komoditas": r.komoditas, "tipe": r.tipe,
        "tenggat": r.tenggat.to_rfc3339(),
    })
}

fn jejak_milik(r: &RencanaTugas, petugas_id: Uuid) -> Value {
    let mut isi = jejak(r);
    isi["petugas_id"] = json!(petugas_id);
    isi
}

fn id_tugas(id: i64) -> Result<TugasId, RepoError> {
    TugasId::new(id).ok_or_else(|| rusak("id tugas"))
}

#[async_trait]
impl KelolaTugasTx for Tx {
    async fn kabupaten_pasar(&mut self, pasar_id: &str) -> Result<Option<String>, RepoError> {
        sqlx::query_scalar!(
            "SELECT kabupaten_kode FROM pasar WHERE kode = $1 AND aktif",
            pasar_id
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("tugas_pasar"))
    }

    async fn komoditas_aktif(&mut self, kode: &[String]) -> Result<Vec<String>, RepoError> {
        sqlx::query_scalar!(
            "SELECT kode FROM komoditas WHERE kode = ANY($1) AND status = 'AKTIF'",
            kode
        )
        .fetch_all(self.0.conn())
        .await
        .map_err(di("tugas_komoditas"))
    }

    async fn penerima(&mut self, ids: &[Uuid], kabupaten_kode: Option<&str>) -> Result<Vec<Uuid>, RepoError> {
        let ada = penerima(self.0.conn(), Some(ids), kabupaten_kode).await?;
        Ok(ada.into_iter().map(|p| p.id).collect())
    }

    async fn kunci(&mut self, id: TugasId, c: &Cakupan) -> Result<Option<TugasTersimpan>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT t.petugas_id, t.judul, t.pasar_id, t.komoditas, t.tipe::text AS "tipe!", t.tenggat,
                      t.status = 'SELESAI' AS "is_selesai!",
                      t.jumlah_selesai > 0 OR EXISTS (SELECT 1 FROM tugas_entri e WHERE e.tugas_id = t.id)
                        AS "is_terisi!"
                 FROM tugas_lapangan t JOIN pasar p ON p.kode = t.pasar_id
                WHERE t.id = $1 AND ($2 OR p.kabupaten_kode = $3::text)
                  FOR UPDATE OF t"#,
            id.nilai(),
            c.semua,
            c.kabupaten_kode.as_deref()
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("tugas_kunci_satu"))?;
        Ok(baris.map(|b| TugasTersimpan {
            id,
            petugas_id: b.petugas_id,
            rencana: RencanaTugas {
                judul: b.judul,
                pasar_id: b.pasar_id,
                komoditas: b.komoditas,
                tipe: b.tipe,
                tenggat: b.tenggat,
            },
            is_selesai: b.is_selesai,
            is_terisi: b.is_terisi,
        }))
    }

    async fn buat(
        &mut self,
        r: &RencanaTugas,
        petugas_ids: &[Uuid],
        oleh: Uuid,
    ) -> Result<Vec<(TugasId, Uuid)>, RepoError> {
        // Two equal requests at the same moment take turns, so that the second one finds the tasks of the first.
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtextextended('tugas-buat:' || $1::text, 0))",
            r.pasar_id
        )
        .fetch_one(self.0.conn())
        .await
        .map_err(di("tugas_buat_kunci"))?;
        let baris = sqlx::query!(
            "INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target, dibuat_oleh_id)
             SELECT $1::text, $2::text, u.id, $3::text[], $4::text::tipe_harga, $5::timestamptz, $6, $7 FROM unnest($8::uuid[]) u(id)
              WHERE NOT EXISTS (SELECT 1 FROM tugas_lapangan t
                     WHERE t.petugas_id = u.id AND t.pasar_id = $2::text AND t.judul = $1::text AND t.komoditas = $3::text[]
                       AND t.tipe = $4::text::tipe_harga AND t.tenggat = $5::timestamptz AND t.status <> 'SELESAI')
             RETURNING id, petugas_id",
            r.judul,
            r.pasar_id,
            &r.komoditas,
            r.tipe,
            r.tenggat,
            r.target(),
            oleh,
            petugas_ids
        )
        .fetch_all(self.0.conn())
        .await
        .map_err(di("tugas_buat"))?;
        baris
            .into_iter()
            .map(|b| Ok((id_tugas(b.id)?, b.petugas_id)))
            .collect()
    }

    async fn ubah(&mut self, id: TugasId, r: &RencanaTugas, petugas_id: Uuid) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE tugas_lapangan SET judul = $2, pasar_id = $3, komoditas = $4, tipe = $5::text::tipe_harga,
                    tenggat = $6, target = $7, petugas_id = $8 WHERE id = $1",
            id.nilai(),
            r.judul,
            r.pasar_id,
            &r.komoditas,
            r.tipe,
            r.tenggat,
            r.target(),
            petugas_id
        )
        .execute(self.0.conn())
        .await
        .map_err(di("tugas_ubah"))?;
        Ok(())
    }

    async fn umumkan(&mut self, petugas_id: Uuid, id: TugasId) -> Result<(), RepoError> {
        let id = id.to_string();
        let peristiwa = Peristiwa {
            event_id: Uuid::new_v4(),
            event_type: JenisPush::TugasBaru.nama(),
            aggregate_type: "tugas_lapangan",
            aggregate_id: &id,
            payload: json!({ "pengguna_id": petugas_id, "rujukan": [id] }),
            max_attempts: 5,
        };
        outbox::tulis(self.0.conn(), &peristiwa)
            .await
            .map_err(di("tugas_outbox"))
    }

    async fn audit_buat(
        &mut self,
        pelaku: &Principal,
        aktor_id: Uuid,
        r: &RencanaTugas,
        dibuat: &[(TugasId, Uuid)],
    ) -> Result<(), RepoError> {
        let tugas: Vec<Value> = dibuat
            .iter()
            .map(|(id, petugas)| json!({ "id": id, "petugas_id": petugas }))
            .collect();
        let entitas_id = match dibuat {
            [(id, _)] => id.to_string(),
            banyak => format!("{} tugas", banyak.len()),
        };
        let event = AuditWriteEvent {
            aktor_peran: Some(pelaku.role.clone()),
            sesudah: Some(jejak(r)),
            metadata: Some(json!({ "tugas": tugas })),
            ..AuditWriteEvent::baru(Some(aktor_id), "TUGAS_BUAT", "tugas_lapangan", entitas_id)
        };
        self.0.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn audit_ubah(
        &mut self,
        pelaku: &Principal,
        aktor_id: Uuid,
        sebelum: &TugasTersimpan,
        r: &RencanaTugas,
        petugas_id: Uuid,
    ) -> Result<(), RepoError> {
        let event = AuditWriteEvent {
            aktor_peran: Some(pelaku.role.clone()),
            sebelum: Some(jejak_milik(&sebelum.rencana, sebelum.petugas_id)),
            sesudah: Some(jejak_milik(r, petugas_id)),
            ..AuditWriteEvent::baru(
                Some(aktor_id),
                "TUGAS_UBAH",
                "tugas_lapangan",
                sebelum.id.to_string(),
            )
        };
        self.0.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        self.0.commit().await
    }
}
