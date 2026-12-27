//! Ports of the `notifikasi` context.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{Principal, RepoError};
use notifikasi::application::ports::inbound::PerangkatTerdaftar;
use notifikasi::application::ports::outbound::{
    AntreanPush, HasilPesan, JejakPerangkat, Klaim, PerangkatBaru, PerangkatTx, PerangkatUow, PesanAntre,
};
use notifikasi::domain::perangkat::TokenPush;
use notifikasi::domain::push::{JenisPush, MAKS_PERCOBAAN};
use pg_shared::audit_tx::AuditWriteEvent;
use sqlx::PgPool;
use uuid::Uuid;

use crate::PgAppTx;
use crate::galat::di;

#[derive(Debug, Clone)]
pub struct PgNotifikasi {
    pool: PgPool,
}

impl PgNotifikasi {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

struct Tx(PgAppTx);

#[async_trait]
impl PerangkatUow for PgNotifikasi {
    async fn mulai(&self) -> Result<Box<dyn PerangkatTx>, RepoError> {
        Ok(Box::new(Tx(PgAppTx::mulai(&self.pool).await?)))
    }
}

#[async_trait]
impl PerangkatTx for Tx {
    async fn is_sesi_hidup(&mut self, pengguna_id: Uuid, sesi_id: Uuid) -> Result<bool, RepoError> {
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM refresh_tokens
                 WHERE family_id = $1 AND user_id = $2 AND revoked_at IS NULL AND rotated_at IS NULL
                   AND impersonasi_id IS NULL AND expires_at > NOW()) AS "ada!""#,
            sesi_id,
            pengguna_id
        )
        .fetch_one(self.0.conn())
        .await
        .map_err(di("push_sesi"))
    }

    async fn simpan(&mut self, p: &PerangkatBaru) -> Result<PerangkatTerdaftar, RepoError> {
        // Two accounts that register one token at the same moment take turns; the last one keeps it.
        sqlx::query!(
            "SELECT pg_advisory_xact_lock(hashtextextended('push-token:' || $1::text, 0))",
            p.token.buka()
        )
        .fetch_one(self.0.conn())
        .await
        .map_err(di("push_kunci"))?;
        sqlx::query!(
            "DELETE FROM perangkat_push
              WHERE (token = $1 OR perangkat_id = $2) AND NOT (pengguna_id = $3 AND perangkat_id = $2)",
            p.token.buka(),
            p.perangkat_id,
            p.pengguna_id
        )
        .execute(self.0.conn())
        .await
        .map_err(di("push_pindah"))?;
        let topik: Vec<String> = p.topik.iter().map(|j| j.nama().to_owned()).collect();
        let baris = sqlx::query!(
            r#"INSERT INTO perangkat_push (pengguna_id, sesi_id, perangkat_id, platform, token, topik)
               VALUES ($1, $2, $3, $4, $5, $6)
               ON CONFLICT (pengguna_id, perangkat_id) DO UPDATE
                  SET sesi_id = EXCLUDED.sesi_id, platform = EXCLUDED.platform, token = EXCLUDED.token,
                      topik = EXCLUDED.topik, diperbarui_pada = NOW()
               RETURNING id, (xmax = 0) AS "is_baru!""#,
            p.pengguna_id,
            p.sesi_id,
            p.perangkat_id,
            p.platform.nama(),
            p.token.buka(),
            &topik
        )
        .fetch_one(self.0.conn())
        .await
        .map_err(di("push_simpan"))?;
        Ok(PerangkatTerdaftar {
            id: baris.id,
            is_baru: baris.is_baru,
        })
    }

    async fn hapus(&mut self, pengguna_id: Uuid, id: Uuid) -> Result<bool, RepoError> {
        let hasil = sqlx::query!(
            "DELETE FROM perangkat_push WHERE id = $1 AND pengguna_id = $2",
            id,
            pengguna_id
        )
        .execute(self.0.conn())
        .await
        .map_err(di("push_hapus"))?;
        Ok(hasil.rows_affected() > 0)
    }

    async fn audit(
        &mut self,
        pelaku: &Principal,
        pengguna_id: Uuid,
        id: Uuid,
        jejak: JejakPerangkat,
    ) -> Result<(), RepoError> {
        let aksi = match jejak {
            JejakPerangkat::Didaftarkan => "PUSH_DAFTAR",
            JejakPerangkat::Dihapus => "PUSH_HAPUS",
        };
        let event = AuditWriteEvent {
            aktor_peran: Some(pelaku.role.clone()),
            ..AuditWriteEvent::baru(Some(pengguna_id), aksi, "perangkat_push", id.to_string())
        };
        self.0.audit(&event.with_principal(Some(pelaku))).await?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        self.0.commit().await
    }
}

fn rusak(apa: &str) -> RepoError {
    RepoError::Internal(format!("isi basis data tidak dikenal: {apa}"))
}

#[async_trait]
impl AntreanPush for PgNotifikasi {
    async fn ingatkan(&self, kini: DateTime<Utc>, tenggat_sebelum: DateTime<Utc>) -> Result<(), RepoError> {
        // The id of the event follows from what it announces, so it is announced once whoever runs this. A task with
        // another deadline or officer is announced again.
        sqlx::query!(
            "INSERT INTO outbox (event_id, event_type, aggregate_type, aggregate_id, payload)
             SELECT x.event_id, 'TUGAS_TENGGAT', 'tugas_lapangan', x.id,
                    jsonb_build_object('pengguna_id', x.petugas_id, 'rujukan', jsonb_build_array(x.id))
               FROM (SELECT md5('push:TUGAS_TENGGAT:' || t.id || ':' || t.petugas_id || ':' || extract(epoch FROM t.tenggat))::uuid AS event_id, t.id::text AS id, t.petugas_id
                       FROM tugas_lapangan t
                      WHERE t.status <> 'SELESAI' AND t.tenggat > $1 AND t.tenggat <= $2) x
              WHERE NOT EXISTS (SELECT 1 FROM outbox o WHERE o.event_id = x.event_id)
             ON CONFLICT (event_id) DO NOTHING",
            kini,
            tenggat_sebelum
        )
        .execute(&self.pool)
        .await
        .map_err(di("push_ingatkan_tugas"))?;
        sqlx::query!(
            "INSERT INTO outbox (event_id, event_type, aggregate_type, aggregate_id, payload)
             SELECT x.event_id, 'KODE_ETIK_BARU', 'kode_etik', x.versi,
                    jsonb_build_object('rujukan', jsonb_build_array(x.versi))
               FROM (SELECT md5('push:KODE_ETIK_BARU:' || k.versi)::uuid AS event_id, k.versi
                       FROM kode_etik k WHERE k.aktif ORDER BY k.dibuat_pada DESC LIMIT 1) x
              WHERE NOT EXISTS (SELECT 1 FROM outbox o WHERE o.event_id = x.event_id)
             ON CONFLICT (event_id) DO NOTHING"
        )
        .execute(&self.pool)
        .await
        .map_err(di("push_ingatkan_kode_etik"))?;
        Ok(())
    }

    async fn klaim(&self, k: &Klaim) -> Result<Vec<PesanAntre>, RepoError> {
        let mendesak: Vec<String> = JenisPush::SEMUA
            .into_iter()
            .filter(|j| j.is_mendesak())
            .map(|j| j.nama().to_owned())
            .collect();
        let baris = sqlx::query!(
            r#"WITH tempo AS (
                 SELECT n.id, n.percobaan < $5 AS sisa,
                        u.status = 'AKTIF'
                        AND EXISTS (SELECT 1 FROM refresh_tokens r
                             WHERE r.family_id = p.sesi_id AND r.user_id = p.pengguna_id AND r.revoked_at IS NULL
                               AND r.rotated_at IS NULL AND r.expires_at > NOW())
                        AND CASE n.jenis
                              WHEN 'TUGAS_BARU' THEN EXISTS (SELECT 1 FROM tugas_lapangan t
                                   WHERE t.id = ANY(n.rujukan::bigint[]) AND t.petugas_id = p.pengguna_id AND t.status <> 'SELESAI')
                              WHEN 'TUGAS_TENGGAT' THEN EXISTS (SELECT 1 FROM tugas_lapangan t
                                   WHERE t.id = ANY(n.rujukan::bigint[]) AND t.petugas_id = p.pengguna_id AND t.status <> 'SELESAI' AND t.tenggat > $1)
                              WHEN 'HARGA_DITOLAK' THEN EXISTS (SELECT 1 FROM entri_harga e
                                   WHERE e.id = ANY(n.rujukan::bigint[]) AND e.status = 'DITOLAK')
                              WHEN 'HARGA_KONFLIK' THEN EXISTS (SELECT 1 FROM entri_harga e
                                   WHERE e.id = ANY(n.rujukan::bigint[]) AND e.status = 'KONFLIK')
                              ELSE EXISTS (SELECT 1 FROM kode_etik e WHERE e.aktif AND e.versi = ANY(n.rujukan))
                                   AND NOT EXISTS (SELECT 1 FROM persetujuan_kode_etik s
                                        WHERE s.user_id = p.pengguna_id AND s.versi = ANY(n.rujukan))
                            END AS berguna
                   FROM notifikasi_perangkat n
                   JOIN perangkat_push p ON p.id = n.perangkat_push_id
                   JOIN pengguna u ON u.id = p.pengguna_id
                  WHERE n.status = 'MENUNGGU' AND n.jadwal_berikut <= $1 AND (NOT $2 OR n.jenis = ANY($3))
                  ORDER BY (n.jenis = ANY($3)) DESC, n.jadwal_berikut, n.id
                  LIMIT $4 FOR UPDATE OF n SKIP LOCKED
               ), diambil AS (
                 UPDATE notifikasi_perangkat n
                    SET status = CASE WHEN NOT t.berguna THEN 'DIBATALKAN' WHEN NOT t.sisa THEN 'GAGAL'
                                      ELSE 'MENUNGGU' END,
                        galat = CASE WHEN t.berguna AND NOT t.sisa THEN 'worker berhenti saat mengirim'
                                     ELSE n.galat END,
                        percobaan = n.percobaan + (t.berguna AND t.sisa)::int,
                        jadwal_berikut = $6
                   FROM tempo t WHERE n.id = t.id
                 RETURNING n.id, n.event_id, n.perangkat_push_id, n.jenis, n.rujukan, n.percobaan, n.status
               )
               SELECT d.id, d.event_id, d.perangkat_push_id, d.jenis, d.rujukan, d.percobaan, p.token
                 FROM diambil d JOIN perangkat_push p ON p.id = d.perangkat_push_id
                WHERE d.status = 'MENUNGGU'
                ORDER BY (d.jenis = ANY($3)) DESC, d.id"#,
            k.kini,
            k.hanya_mendesak,
            &mendesak,
            k.batas,
            MAKS_PERCOBAAN,
            k.sewa_sampai
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("push_klaim"))?;
        baris
            .into_iter()
            .map(|b| {
                Ok(PesanAntre {
                    id: b.id,
                    percobaan: b.percobaan,
                    kunci: b.event_id,
                    jenis: JenisPush::parse(&b.jenis).ok_or_else(|| rusak("jenis push"))?,
                    rujukan: b.rujukan,
                    perangkat_id: b.perangkat_push_id,
                    token: TokenPush::parse(&b.token).map_err(|_| rusak("token push"))?,
                })
            })
            .collect()
    }

    async fn tandai(&self, p: &PesanAntre, hasil: &HasilPesan) -> Result<(), RepoError> {
        let (status, galat, pada) = match hasil {
            HasilPesan::Terkirim => ("TERKIRIM", None, None),
            HasilPesan::Dicatat(sebab) => ("DICATAT", Some(sebab.as_str()), None),
            HasilPesan::Gagal(sebab) => ("GAGAL", Some(sebab.as_str()), None),
            HasilPesan::Ulang { pada, sebab } => ("MENUNGGU", Some(sebab.as_str()), Some(*pada)),
            HasilPesan::TokenMati => {
                let hapus = sqlx::query!(
                    "DELETE FROM perangkat_push WHERE id = $1 AND token = $2",
                    p.perangkat_id,
                    p.token.buka()
                )
                .execute(&self.pool)
                .await
                .map_err(di("push_token_mati"))?;
                if hapus.rows_affected() > 0 {
                    return Ok(());
                }
                // The phone registered another token while this one was tried.
                ("MENUNGGU", Some("token sudah berganti"), Some(Utc::now()))
            }
        };
        // Only the holder of this attempt: after a lost claim somebody else may be sending.
        sqlx::query!(
            "UPDATE notifikasi_perangkat
                SET status = $3::text, galat = left($4, 500), jadwal_berikut = COALESCE($5, jadwal_berikut),
                    dikirim_pada = CASE WHEN $3::text = 'TERKIRIM' THEN NOW() END
              WHERE id = $1 AND percobaan = $2 AND status = 'MENUNGGU'",
            p.id,
            p.percobaan,
            status,
            galat,
            pada
        )
        .execute(&self.pool)
        .await
        .map_err(di("push_tandai"))?;
        Ok(())
    }
}
