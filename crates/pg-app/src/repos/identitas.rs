//! Ports of the `identity` context.

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use identity::application::Tautan;
use identity::application::ports::outbound::{
    IdentitasQueries, IdentitasTx, IdentitasUow, Jejak, Kontak, KredensialPasskey, PasskeyTersimpan,
    PencatatPercobaan, Percobaan, SesiIni, StateGoogle, TantanganGoogle, TantanganPasskey, TokenBaru,
};
use identity::domain::aktivitas::{Aktivitas, JenisKejadian, Kejadian, PerangkatSesi, SesiAktif};
use identity::domain::akun::{Akun, Totp};
use identity::domain::passkey::Passkey;
use identity::domain::profil::Profil;
use identity::domain::sesi::{KeadaanSesi, Klien, Perangkat, SesiImpersonasi, TokenTersimpan};
use identity::policy::{KUNCI_DETIK, MAKS_GAGAL};
use kernel::{RepoError, SecretString};
use pg_shared::audit_tx::AuditWriteEvent;
use pg_shared::sesi::{BarisToken, cabut_semua, izin_efektif, simpan_token};
use serde_json::Value;
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use crate::PgAppTx;
use crate::galat::di;

const LOKASI_BARU_HARI: i32 = 90;
const UMUR_STATE_MENIT: i64 = 10;
const UMUR_TANTANGAN_PASSKEY_MENIT: i64 = 5;

#[derive(Debug, Clone)]
pub struct PgIdentitas {
    pool: PgPool,
}

impl PgIdentitas {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

struct BarisAkun {
    id: Uuid,
    nama: String,
    email: String,
    peran: String,
    lembaga: String,
    kabupaten_kode: Option<String>,
    is_aktif: bool,
    wajib_ganti_password: bool,
    mfa_aktif: bool,
    mfa_wajib: bool,
    password_hash: Option<String>,
    mfa_secret: Option<String>,
    mfa_langkah_terakhir: i64,
}

impl From<BarisAkun> for Akun {
    fn from(b: BarisAkun) -> Self {
        Self {
            id: b.id,
            nama: b.nama,
            email: b.email,
            peran: b.peran,
            lembaga: Some(b.lembaga),
            kabupaten_kode: b.kabupaten_kode,
            is_aktif: b.is_aktif,
            wajib_ganti_password: b.wajib_ganti_password,
            mfa_aktif: b.mfa_aktif,
            mfa_wajib: b.mfa_wajib,
            sandi: b.password_hash.map(SecretString::new),
            totp: b.mfa_secret.map(|rahasia| Totp {
                rahasia: SecretString::new(rahasia),
                langkah_terakhir: b.mfa_langkah_terakhir,
            }),
        }
    }
}

async fn akun(db: impl PgExecutor<'_>, id: Uuid) -> Result<Option<Akun>, RepoError> {
    let baris = sqlx::query_as!(
        BarisAkun,
        r#"SELECT id, nama, email, peran::text AS "peran!", lembaga, kabupaten_kode, status = 'AKTIF' AS "is_aktif!",
                  wajib_ganti_password, mfa_aktif, mfa_wajib, password_hash, mfa_secret, mfa_langkah_terakhir
             FROM pengguna WHERE id = $1"#,
        id
    )
    .fetch_optional(db)
    .await
    .map_err(di("akun"))?;
    Ok(baris.map(Akun::from))
}

#[async_trait]
impl IdentitasQueries for PgIdentitas {
    async fn akun_by_email(&self, email: &str) -> Result<Option<Akun>, RepoError> {
        let baris = sqlx::query_as!(
            BarisAkun,
            r#"SELECT id, nama, email, peran::text AS "peran!", lembaga, kabupaten_kode,
                      status = 'AKTIF' AS "is_aktif!", wajib_ganti_password, mfa_aktif, mfa_wajib, password_hash,
                      mfa_secret, mfa_langkah_terakhir
                 FROM pengguna WHERE LOWER(email) = $1"#,
            email
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("akun_by_email"))?;
        Ok(baris.map(Akun::from))
    }

    async fn akun(&self, id: Uuid) -> Result<Option<Akun>, RepoError> {
        akun(&self.pool, id).await
    }

    async fn sesi_aktif(&self, pengguna_id: Uuid) -> Result<Vec<SesiAktif>, RepoError> {
        // Ended sessions are deleted after a week, so earlier cities come from the audit trail.
        let baris = sqlx::query!(
            r#"SELECT s.family_id, s.klien, s.perangkat_nama, s.platform, s.versi_app, s.user_agent, s.kota, s.ip,
                      s.session_started_at, s.last_used_at, s.expires_at,
                      s.kota IS NOT NULL AND NOT EXISTS (
                        SELECT 1 FROM audit_log a
                         WHERE a.aktor_id = $1 AND a.aksi = 'LOGIN' AND a.hasil = 'BERHASIL'
                           AND a.waktu >= s.session_started_at - make_interval(days => $2)
                           AND a.metadata->'sesi'->>'kota' = s.kota
                           AND a.waktu < s.session_started_at) AS "is_lokasi_baru!"
                 FROM (SELECT DISTINCT ON (family_id) family_id, klien, perangkat_nama, platform, versi_app, user_agent,
                              kota, ip, session_started_at, last_used_at, expires_at
                         FROM refresh_tokens
                        WHERE user_id = $1 AND impersonasi_id IS NULL AND revoked_at IS NULL AND rotated_at IS NULL
                          AND expires_at > NOW()
                        ORDER BY family_id, id DESC) s
                ORDER BY s.last_used_at DESC, s.family_id"#,
            pengguna_id,
            LOKASI_BARU_HARI
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("sesi_aktif"))?;
        Ok(baris
            .into_iter()
            .map(|b| SesiAktif {
                id: b.family_id,
                klien: if b.klien == Klien::Mobile.kode() {
                    Klien::Mobile
                } else {
                    Klien::Web
                },
                perangkat: PerangkatSesi {
                    nama: b.perangkat_nama,
                    platform: b.platform,
                    versi_app: b.versi_app,
                    user_agent: b.user_agent,
                    kota: b.kota,
                },
                ip: b.ip,
                mulai: b.session_started_at,
                terakhir_dipakai: b.last_used_at,
                kedaluwarsa: b.expires_at,
                is_lokasi_baru: b.is_lokasi_baru,
            })
            .collect())
    }

    async fn kejadian_masuk(
        &self,
        pengguna_id: Uuid,
        setelah: Option<(DateTime<Utc>, String)>,
        limit: i64,
    ) -> Result<Vec<Kejadian>, RepoError> {
        let (waktu, urut) = setelah.unzip();
        // Each source reads one page through its own index. Rows of before the device was audited have none.
        let baris = sqlx::query!(
            r#"WITH audit AS (
                 SELECT waktu, 'a' || id AS urut,
                        CASE WHEN aksi NOT IN ('LOGIN', 'SSO_LOGIN') THEN 'KELUAR'
                             WHEN hasil = 'BERHASIL' THEN 'MASUK' ELSE 'GAGAL' END AS jenis,
                        CASE WHEN aksi = 'SSO_LOGIN' OR metadata->>'metode' = 'sso_google' THEN 'GOOGLE'
                             WHEN metadata->>'metode' = 'passkey' THEN 'PASSKEY'
                             WHEN aksi = 'LOGIN' THEN 'SANDI' END AS metode,
                        metadata->'sesi' AS sesi, user_agent, ip
                   FROM audit_log
                  WHERE aktor_id = $1
                    AND aksi IN ('LOGIN', 'SSO_LOGIN', 'LOGOUT', 'LOGOUT_ALL', 'REVOKE_SESSION', 'TOKEN_REUSE')
                    AND ($2::timestamptz IS NULL OR waktu <= $2)
                    AND ($2::timestamptz IS NULL OR (waktu, ('a' || id) COLLATE "C") < ($2, $3::text COLLATE "C"))
                  ORDER BY waktu DESC, ('a' || id) COLLATE "C" DESC LIMIT $4),
               gagal AS (
                 SELECT attempted_at AS waktu, 'g' || id AS urut, ip
                   FROM login_attempts
                  WHERE user_id = $1 AND NOT success
                    AND ($2::timestamptz IS NULL OR attempted_at <= $2)
                    AND ($2::timestamptz IS NULL
                         OR (attempted_at, ('g' || id) COLLATE "C") < ($2, $3::text COLLATE "C"))
                  ORDER BY attempted_at DESC, ('g' || id) COLLATE "C" DESC LIMIT $4),
               segar AS (
                 SELECT MAX(last_used_at) AS waktu, 'r' || family_id AS urut,
                        (ARRAY_AGG(jsonb_build_object('nama', perangkat_nama, 'platform', platform,
                                                      'user_agent', user_agent, 'kota', kota) ORDER BY id DESC))[1] AS sesi
                   FROM refresh_tokens
                  WHERE user_id = $1 AND impersonasi_id IS NULL
                  GROUP BY family_id HAVING BOOL_OR(rotated_at IS NOT NULL))
               SELECT waktu AS "waktu!", urut AS "urut!", jenis AS "jenis!", metode, sesi->>'nama' AS nama,
                      sesi->>'platform' AS platform, COALESCE(sesi->>'user_agent', user_agent) AS user_agent,
                      sesi->>'kota' AS kota, ip
                 FROM (SELECT waktu, urut, jenis, metode, sesi, user_agent, ip FROM audit
                       UNION ALL SELECT waktu, urut, 'GAGAL', NULL, NULL, NULL, ip FROM gagal
                       UNION ALL SELECT waktu, urut, 'REFRESH', NULL, sesi, NULL, NULL FROM segar
                        WHERE $2::timestamptz IS NULL OR (waktu, urut COLLATE "C") < ($2, $3::text COLLATE "C")) k
                ORDER BY waktu DESC, urut COLLATE "C" DESC LIMIT $4"#,
            pengguna_id,
            waktu,
            urut,
            limit
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("kejadian_masuk"))?;
        baris
            .into_iter()
            .map(|b| {
                let jenis = JenisKejadian::parse(&b.jenis);
                Ok(Kejadian {
                    waktu: b.waktu,
                    urut: b.urut,
                    jenis: jenis.ok_or_else(|| RepoError::Internal(format!("jenis {}", b.jenis)))?,
                    metode: b.metode,
                    perangkat: PerangkatSesi {
                        nama: b.nama,
                        platform: b.platform,
                        versi_app: None,
                        user_agent: b.user_agent,
                        kota: b.kota,
                    },
                    ip: b.ip,
                })
            })
            .collect()
    }

    async fn aktivitas(
        &self,
        pengguna_id: Uuid,
        setelah: Option<(DateTime<Utc>, i64)>,
        limit: i64,
    ) -> Result<Vec<Aktivitas>, RepoError> {
        let (waktu, id) = setelah.unzip();
        sqlx::query_as!(
            Aktivitas,
            r#"SELECT id, waktu, aksi, hasil, aktor_id IS NOT DISTINCT FROM $1 AS "is_pelaku!"
                 FROM audit_log
                WHERE (aktor_id = $1 OR (entitas = 'pengguna' AND entitas_id = $5))
                  AND ($2::timestamptz IS NULL OR (waktu, id) < ($2, $3::bigint))
                ORDER BY waktu DESC, id DESC LIMIT $4"#,
            pengguna_id,
            waktu,
            id,
            limit,
            pengguna_id.to_string()
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("aktivitas"))
    }

    async fn profil(&self, id: Uuid) -> Result<Option<Profil>, RepoError> {
        let Some(akun) = akun(&self.pool, id).await? else {
            return Ok(None);
        };
        let b = sqlx::query!(
            r#"SELECT p.telepon, p.lapis::text AS "lapis!", p.status::text AS "status!", p.terakhir_masuk, p.dibuat_pada,
                      r.label AS "peran_label?", k.nama AS "kabupaten_nama?",
                      (SELECT COUNT(*) FROM mfa_kode_cadangan c
                        WHERE c.user_id = p.id AND c.dipakai_pada IS NULL) AS "kode_cadangan!",
                      (SELECT e.versi FROM persetujuan_kode_etik e WHERE e.user_id = p.id
                        ORDER BY e.disetujui_pada DESC, e.id DESC LIMIT 1) AS kode_etik_versi
                 FROM pengguna p
                 LEFT JOIN roles r ON r.kunci::text = p.peran::text
                 LEFT JOIN kabupaten k ON k.kode = p.kabupaten_kode
                WHERE p.id = $1"#,
            id
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("profil"))?;
        Ok(b.map(|b| Profil {
            kode_cadangan_tersisa: akun.mfa_aktif.then_some(b.kode_cadangan),
            akun,
            peran_label: b.peran_label,
            lapis: b.lapis,
            status: b.status,
            telepon: b.telepon,
            kabupaten_nama: b.kabupaten_nama,
            terakhir_masuk: b.terakhir_masuk,
            dibuat: b.dibuat_pada,
            kode_etik_versi: b.kode_etik_versi,
        }))
    }

    async fn izin(&self, akun: &Akun) -> Result<Vec<String>, RepoError> {
        izin_efektif(&self.pool, akun.id, &akun.peran)
            .await
            .map_err(di("izin_efektif"))
    }

    async fn passkey(&self, pengguna_id: Uuid) -> Result<Vec<Passkey>, RepoError> {
        sqlx::query_as!(
            Passkey,
            "SELECT id, nama, dibuat_pada AS dibuat, terakhir_dipakai FROM passkey
              WHERE pengguna_id = $1 ORDER BY dibuat_pada, id",
            pengguna_id
        )
        .fetch_all(&self.pool)
        .await
        .map_err(di("passkey_daftar"))
    }

    async fn kunci_passkey(&self, pengguna_id: Uuid) -> Result<Vec<Value>, RepoError> {
        sqlx::query_scalar!("SELECT kunci FROM passkey WHERE pengguna_id = $1", pengguna_id)
            .fetch_all(&self.pool)
            .await
            .map_err(di("passkey_kunci"))
    }

    async fn id_lama(&self, id: Uuid) -> Result<Option<String>, RepoError> {
        sqlx::query_scalar!("SELECT id_lama FROM pengguna_id_lama WHERE id = $1", id)
            .fetch_optional(&self.pool)
            .await
            .map_err(di("id_lama"))
    }
}

#[async_trait]
impl PencatatPercobaan for PgIdentitas {
    async fn mulai(&self, kunci: &str) -> Result<Percobaan, RepoError> {
        let sekarang = Utc::now();
        // Only the attempt that reaches the limit sets the lock; later ones count on, which is how they are recognised.
        let b = sqlx::query!(
            r#"INSERT INTO kunci_login AS k (email_hash, gagal, jendela_mulai, terkunci_sampai, diperbarui_pada)
               VALUES ($1, 1, $2, NULL, $2)
               ON CONFLICT (email_hash) DO UPDATE SET
                 gagal = CASE WHEN k.terkunci_sampai <= $2 THEN 1 ELSE k.gagal + 1 END,
                 terkunci_sampai = CASE
                   WHEN k.terkunci_sampai <= $2 THEN NULL
                   WHEN k.terkunci_sampai IS NULL AND k.gagal + 1 >= $3 THEN $4
                   ELSE k.terkunci_sampai END,
                 diperbarui_pada = $2
               RETURNING gagal, terkunci_sampai"#,
            kunci,
            sekarang,
            MAKS_GAGAL,
            sekarang + Duration::seconds(KUNCI_DETIK)
        )
        .fetch_one(&self.pool)
        .await
        .map_err(di("percobaan_mulai"))?;
        Ok(match b.terkunci_sampai {
            Some(sampai) if b.gagal > MAKS_GAGAL => Percobaan::TerkunciSampai(sampai),
            _ => Percobaan::Boleh,
        })
    }

    async fn catat_gagal(
        &self,
        pengguna_id: Option<Uuid>,
        ip: Option<&str>,
        alasan: &'static str,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "INSERT INTO login_attempts (user_id, ip, success, failure_reason)
             SELECT $1, $2, FALSE, $3 WHERE $1::uuid IS NOT NULL",
            pengguna_id,
            ip,
            alasan
        )
        .execute(&self.pool)
        .await
        .map_err(di("percobaan_catat"))?;
        Ok(())
    }

    async fn berhasil(&self, kunci: &str) -> Result<(), RepoError> {
        sqlx::query!("DELETE FROM kunci_login WHERE email_hash = $1", kunci)
            .execute(&self.pool)
            .await
            .map_err(di("percobaan_berhasil"))?;
        Ok(())
    }
}

#[async_trait]
impl StateGoogle for PgIdentitas {
    async fn simpan(&self, hash: &str, tantangan: &TantanganGoogle) -> Result<(), RepoError> {
        sqlx::query!(
            "INSERT INTO sso_login_state (state_hash, binding_hash, provider, nonce, code_verifier, expires_at)
             VALUES ($1, encode(sha256(convert_to($2, 'UTF8')), 'hex'), 'google', $2, $3, $4)",
            hash,
            tantangan.nonce,
            tantangan.verifier.expose(),
            Utc::now() + Duration::minutes(UMUR_STATE_MENIT)
        )
        .execute(&self.pool)
        .await
        .map_err(di("state_google_simpan"))?;
        Ok(())
    }

    async fn pakai(&self, hash: &str) -> Result<Option<TantanganGoogle>, RepoError> {
        let baris = sqlx::query!(
            "DELETE FROM sso_login_state WHERE state_hash = $1 AND expires_at > NOW()
             RETURNING nonce, code_verifier",
            hash
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("state_google_pakai"))?;
        Ok(baris.map(|b| TantanganGoogle {
            nonce: b.nonce,
            verifier: SecretString::new(b.code_verifier),
        }))
    }
}

#[async_trait]
impl TantanganPasskey for PgIdentitas {
    async fn simpan(&self, hash: &str, pengguna_id: Option<Uuid>, keadaan: &str) -> Result<(), RepoError> {
        // Starting to sign in is public, so abandoned ones must not pile up.
        sqlx::query!("DELETE FROM passkey_tantangan WHERE kedaluwarsa <= NOW()")
            .execute(&self.pool)
            .await
            .map_err(di("tantangan_passkey_bersihkan"))?;
        sqlx::query!(
            "INSERT INTO passkey_tantangan (hash, pengguna_id, keadaan, kedaluwarsa) VALUES ($1, $2, $3, $4)",
            hash,
            pengguna_id,
            keadaan,
            Utc::now() + Duration::minutes(UMUR_TANTANGAN_PASSKEY_MENIT)
        )
        .execute(&self.pool)
        .await
        .map_err(di("tantangan_passkey_simpan"))?;
        Ok(())
    }

    async fn pakai(&self, hash: &str, pengguna_id: Option<Uuid>) -> Result<Option<String>, RepoError> {
        sqlx::query_scalar!(
            "DELETE FROM passkey_tantangan
              WHERE hash = $1 AND pengguna_id IS NOT DISTINCT FROM $2 AND kedaluwarsa > NOW()
             RETURNING keadaan",
            hash,
            pengguna_id
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(di("tantangan_passkey_pakai"))
    }
}

#[async_trait]
impl IdentitasUow for PgIdentitas {
    async fn mulai(&self) -> Result<Box<dyn IdentitasTx>, RepoError> {
        Ok(Box::new(Tx(PgAppTx::mulai(&self.pool).await?)))
    }
}

struct Tx(PgAppTx);

#[async_trait]
impl IdentitasTx for Tx {
    async fn akun(&mut self, id: Uuid) -> Result<Option<Akun>, RepoError> {
        akun(self.0.conn(), id).await
    }

    async fn izin(&mut self, akun: &Akun) -> Result<Vec<String>, RepoError> {
        izin_efektif(self.0.conn(), akun.id, &akun.peran)
            .await
            .map_err(di("izin_efektif"))
    }

    async fn simpan_token(&mut self, t: &TokenBaru<'_>) -> Result<(), RepoError> {
        let baris = BarisToken {
            user_id: t.pengguna_id,
            family_id: t.sesi_id,
            hash: t.hash,
            sesi_mulai: t.sesi_mulai,
            dibuat: t.dibuat,
            kedaluwarsa: t.kedaluwarsa,
            impersonasi_id: t.impersonasi.map(|i| i.id),
            klien: t.asal.klien.kode(),
            ip: t.asal.ip.as_deref(),
            user_agent: t.asal.user_agent.as_deref(),
            perangkat_id: t.perangkat.id,
            perangkat_nama: t.perangkat.nama.as_deref(),
            platform: t.perangkat.platform.as_deref(),
            versi_app: t.perangkat.versi_app.as_deref(),
            kota: t.kota,
        };
        simpan_token(self.0.conn(), &baris)
            .await
            .map_err(di("token_simpan"))
    }

    async fn kunci_token(&mut self, hash: &str, klien: Klien) -> Result<Option<TokenTersimpan>, RepoError> {
        let baris = sqlx::query!(
            r#"SELECT t.id, t.user_id, t.family_id, t.expires_at, t.revoked_at, t.rotated_at, t.session_started_at,
                      t.impersonasi_id, i.kedaluwarsa_pada AS "impersonasi_sampai?", t.perangkat_id, t.perangkat_nama,
                      t.platform, t.versi_app, t.kota
                 FROM refresh_tokens t LEFT JOIN impersonasi_sesi i ON i.id = t.impersonasi_id
                WHERE t.token_hash = $1 AND t.klien = $2 FOR UPDATE OF t"#,
            hash,
            klien.kode()
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("token_kunci"))?;
        Ok(baris.map(|b| TokenTersimpan {
            id: b.id,
            pengguna_id: b.user_id,
            sesi_id: b.family_id,
            kedaluwarsa: b.expires_at,
            dicabut: b.revoked_at,
            diputar: b.rotated_at,
            sesi_mulai: b.session_started_at,
            impersonasi: b.impersonasi_id.map(|id| SesiImpersonasi {
                id,
                sampai: b.impersonasi_sampai,
            }),
            perangkat: Perangkat {
                id: b.perangkat_id,
                nama: b.perangkat_nama,
                platform: b.platform,
                versi_app: b.versi_app,
            },
            kota: b.kota,
        }))
    }

    async fn keadaan_sesi(&mut self, sesi_id: Uuid, hash_pengganti: &str) -> Result<KeadaanSesi, RepoError> {
        // Rows rotated before `revoked_at` was also set on rotation carry only `rotated_at`.
        let b = sqlx::query!(
            r#"SELECT COUNT(*) > 0 AS "is_hidup!", COALESCE(BOOL_OR(token_hash = $2), FALSE) AS "is_utuh!"
                 FROM refresh_tokens
                WHERE family_id = $1 AND revoked_at IS NULL AND rotated_at IS NULL AND expires_at > NOW()"#,
            sesi_id,
            hash_pengganti
        )
        .fetch_one(self.0.conn())
        .await
        .map_err(di("sesi_keadaan"))?;
        Ok(KeadaanSesi {
            is_hidup: b.is_hidup,
            is_pengganti_utuh: b.is_utuh,
        })
    }

    async fn tandai_diputar(&mut self, token_id: i64, pada: DateTime<Utc>) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE refresh_tokens SET rotated_at = $2, revoked_at = $2, last_used_at = $2 WHERE id = $1",
            token_id,
            pada
        )
        .execute(self.0.conn())
        .await
        .map_err(di("token_putar"))?;
        Ok(())
    }

    async fn cabut_sesi(
        &mut self,
        pengguna_id: Uuid,
        sesi_id: Uuid,
    ) -> Result<Option<PerangkatSesi>, RepoError> {
        let baris = sqlx::query_as!(
            PerangkatSesi,
            "UPDATE refresh_tokens SET revoked_at = NOW()
              WHERE user_id = $1 AND family_id = $2 AND revoked_at IS NULL
              RETURNING perangkat_nama AS nama, platform, versi_app, user_agent, kota",
            pengguna_id,
            sesi_id
        )
        .fetch_all(self.0.conn())
        .await
        .map_err(di("sesi_cabut"))?;
        Ok(baris.into_iter().next_back())
    }

    async fn cabut_semua(
        &mut self,
        pengguna_id: Uuid,
        kecuali: Option<Uuid>,
    ) -> Result<Vec<Uuid>, RepoError> {
        cabut_semua(self.0.conn(), pengguna_id, kecuali)
            .await
            .map_err(di("sesi_cabut_semua"))
    }

    async fn sesi_ini(&mut self, pengguna_id: Uuid, sesi_id: Uuid) -> Result<Option<SesiIni>, RepoError> {
        let baris = sqlx::query!(
            "SELECT session_started_at, perangkat_id, perangkat_nama, platform, versi_app, kota
               FROM refresh_tokens
              WHERE user_id = $1 AND family_id = $2 AND impersonasi_id IS NULL AND revoked_at IS NULL
                AND rotated_at IS NULL AND expires_at > NOW()
              ORDER BY id DESC LIMIT 1 FOR UPDATE",
            pengguna_id,
            sesi_id
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("sesi_ini"))?;
        Ok(baris.map(|b| SesiIni {
            mulai: Some(b.session_started_at),
            perangkat: Perangkat {
                id: b.perangkat_id,
                nama: b.perangkat_nama,
                platform: b.platform,
                versi_app: b.versi_app,
            },
            kota: b.kota,
        }))
    }

    async fn pensiunkan_token(&mut self, sesi_id: Uuid, pada: DateTime<Utc>) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE refresh_tokens SET revoked_at = $2, rotated_at = $2
              WHERE family_id = $1 AND revoked_at IS NULL",
            sesi_id,
            pada
        )
        .execute(self.0.conn())
        .await
        .map_err(di("token_pensiun"))?;
        Ok(())
    }

    async fn catat_masuk(&mut self, pengguna_id: Uuid, pada: DateTime<Utc>) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE pengguna SET terakhir_masuk = $2 WHERE id = $1",
            pengguna_id,
            pada
        )
        .execute(self.0.conn())
        .await
        .map_err(di("terakhir_masuk"))?;
        Ok(())
    }

    async fn simpan_token_reset(
        &mut self,
        pengguna_id: Uuid,
        hash: &str,
        kedaluwarsa: DateTime<Utc>,
    ) -> Result<(), RepoError> {
        sqlx::query!(
            "INSERT INTO password_reset_tokens (user_id, token_hash, expires_at) VALUES ($1, $2, $3)",
            pengguna_id,
            hash,
            kedaluwarsa
        )
        .execute(self.0.conn())
        .await
        .map_err(di("reset_simpan"))?;
        Ok(())
    }

    async fn pakai_tautan(
        &mut self,
        tautan: Tautan,
        hash: &str,
        pada: DateTime<Utc>,
    ) -> Result<Option<Uuid>, RepoError> {
        let hasil = match tautan {
            Tautan::ResetSandi => {
                sqlx::query_scalar!(
                    "UPDATE password_reset_tokens SET used_at = $2
                      WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2 RETURNING user_id",
                    hash,
                    pada
                )
                .fetch_optional(self.0.conn())
                .await
            }
            Tautan::Undangan => {
                sqlx::query_scalar!(
                    "UPDATE undangan_pengguna SET used_at = $2
                      WHERE token_hash = $1 AND used_at IS NULL AND dicabut_pada IS NULL AND expires_at > $2
                      RETURNING user_id",
                    hash,
                    pada
                )
                .fetch_optional(self.0.conn())
                .await
            }
        };
        hasil.map_err(di("tautan_pakai"))
    }

    async fn ganti_sandi(&mut self, pengguna_id: Uuid, hash: &SecretString) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE pengguna SET password_hash = $2, wajib_ganti_password = FALSE, password_diubah_pada = NOW(),
                                 diupdate_pada = NOW()
              WHERE id = $1",
            pengguna_id,
            hash.expose()
        )
        .execute(self.0.conn())
        .await
        .map_err(di("sandi_ganti"))?;
        Ok(())
    }

    async fn aktifkan(&mut self, pengguna_id: Uuid) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE pengguna SET status = 'AKTIF', diupdate_pada = NOW() WHERE id = $1",
            pengguna_id
        )
        .execute(self.0.conn())
        .await
        .map_err(di("akun_aktifkan"))?;
        Ok(())
    }

    async fn majukan_totp(&mut self, pengguna_id: Uuid, langkah: i64) -> Result<bool, RepoError> {
        let hasil = sqlx::query!(
            "UPDATE pengguna SET mfa_langkah_terakhir = $2, diupdate_pada = NOW()
              WHERE id = $1 AND mfa_langkah_terakhir < $2",
            pengguna_id,
            langkah
        )
        .execute(self.0.conn())
        .await
        .map_err(di("totp_majukan"))?;
        Ok(hasil.rows_affected() > 0)
    }

    async fn pakai_kode_cadangan(&mut self, pengguna_id: Uuid, hash: &[String]) -> Result<bool, RepoError> {
        let hasil = sqlx::query!(
            "UPDATE mfa_kode_cadangan SET dipakai_pada = NOW()
              WHERE id = (SELECT id FROM mfa_kode_cadangan
                           WHERE user_id = $1 AND kode_hash = ANY($2) AND dipakai_pada IS NULL
                           LIMIT 1 FOR UPDATE SKIP LOCKED)",
            pengguna_id,
            hash
        )
        .execute(self.0.conn())
        .await
        .map_err(di("kode_cadangan_pakai"))?;
        Ok(hasil.rows_affected() > 0)
    }

    async fn ganti_kode_cadangan(&mut self, pengguna_id: Uuid, hash: &[String]) -> Result<(), RepoError> {
        sqlx::query!("DELETE FROM mfa_kode_cadangan WHERE user_id = $1", pengguna_id)
            .execute(self.0.conn())
            .await
            .map_err(di("kode_cadangan_hapus"))?;
        sqlx::query!(
            "INSERT INTO mfa_kode_cadangan (user_id, kode_hash) SELECT $1, h FROM UNNEST($2::text[]) AS h",
            pengguna_id,
            hash
        )
        .execute(self.0.conn())
        .await
        .map_err(di("kode_cadangan_simpan"))?;
        Ok(())
    }

    async fn simpan_rahasia_totp(
        &mut self,
        pengguna_id: Uuid,
        segel: &SecretString,
    ) -> Result<bool, RepoError> {
        let hasil = sqlx::query!(
            "UPDATE pengguna SET mfa_secret = $2, diupdate_pada = NOW() WHERE id = $1 AND NOT mfa_aktif",
            pengguna_id,
            segel.expose()
        )
        .execute(self.0.conn())
        .await
        .map_err(di("totp_simpan"))?;
        Ok(hasil.rows_affected() > 0)
    }

    async fn ubah_mfa(&mut self, pengguna_id: Uuid, is_aktif: bool) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE pengguna SET mfa_aktif = $2, mfa_secret = CASE WHEN $2 THEN mfa_secret END,
                                 diupdate_pada = NOW()
              WHERE id = $1",
            pengguna_id,
            is_aktif
        )
        .execute(self.0.conn())
        .await
        .map_err(di("mfa_ubah"))?;
        Ok(())
    }

    async fn simpan_passkey(
        &mut self,
        pengguna_id: Uuid,
        kredensial: &KredensialPasskey,
        nama: &str,
    ) -> Result<Option<Passkey>, RepoError> {
        sqlx::query_as!(
            Passkey,
            "INSERT INTO passkey (pengguna_id, kredensial_id, kunci, nama) VALUES ($1, $2, $3, $4)
             ON CONFLICT (kredensial_id) DO NOTHING
             RETURNING id, nama, dibuat_pada AS dibuat, terakhir_dipakai",
            pengguna_id,
            kredensial.id,
            kredensial.kunci,
            nama
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("passkey_simpan"))
    }

    async fn jumlah_passkey(&mut self, pengguna_id: Uuid) -> Result<usize, RepoError> {
        let jumlah = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "jumlah!" FROM passkey WHERE pengguna_id = $1"#,
            pengguna_id
        )
        .fetch_one(self.0.conn())
        .await
        .map_err(di("passkey_jumlah"))?;
        Ok(usize::try_from(jumlah).unwrap_or(usize::MAX))
    }

    async fn kunci_kredensial(&mut self, kredensial_id: &str) -> Result<Option<PasskeyTersimpan>, RepoError> {
        sqlx::query_as!(
            PasskeyTersimpan,
            "SELECT id, pengguna_id, kunci FROM passkey WHERE kredensial_id = $1 FOR UPDATE",
            kredensial_id
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("passkey_cari"))
    }

    async fn catat_pakai_passkey(&mut self, id: Uuid, kunci: &Value, pada: DateTime<Utc>) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE passkey SET kunci = $2, terakhir_dipakai = $3 WHERE id = $1",
            id,
            kunci,
            pada
        )
        .execute(self.0.conn())
        .await
        .map_err(di("passkey_pakai"))?;
        Ok(())
    }

    async fn hapus_passkey(&mut self, pengguna_id: Uuid, id: Uuid) -> Result<Option<String>, RepoError> {
        sqlx::query_scalar!(
            "DELETE FROM passkey WHERE id = $1 AND pengguna_id = $2 RETURNING nama",
            id,
            pengguna_id
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("passkey_hapus"))
    }

    async fn hapus_semua_passkey(&mut self, pengguna_id: Uuid) -> Result<u64, RepoError> {
        let hasil = sqlx::query!("DELETE FROM passkey WHERE pengguna_id = $1", pengguna_id)
            .execute(self.0.conn())
            .await
            .map_err(di("passkey_hapus_semua"))?;
        Ok(hasil.rows_affected())
    }

    async fn kunci_kontak(&mut self, pengguna_id: Uuid) -> Result<Option<Kontak>, RepoError> {
        sqlx::query_as!(
            Kontak,
            "SELECT nama, telepon FROM pengguna WHERE id = $1 FOR UPDATE",
            pengguna_id
        )
        .fetch_optional(self.0.conn())
        .await
        .map_err(di("kontak_kunci"))
    }

    async fn ubah_kontak(&mut self, pengguna_id: Uuid, kontak: &Kontak) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE pengguna SET nama = $2, telepon = $3, diupdate_pada = NOW() WHERE id = $1",
            pengguna_id,
            kontak.nama,
            kontak.telepon
        )
        .execute(self.0.conn())
        .await
        .map_err(di("kontak_ubah"))?;
        Ok(())
    }

    async fn tautkan_google(&mut self, pengguna_id: Uuid, subject: &str) -> Result<(), RepoError> {
        sqlx::query!(
            "UPDATE pengguna SET sso_provider = 'google', sso_subject = $2,
                                 sso_terhubung_pada = COALESCE(sso_terhubung_pada, NOW()), diupdate_pada = NOW()
              WHERE id = $1",
            pengguna_id,
            subject
        )
        .execute(self.0.conn())
        .await
        .map_err(di("google_tautkan"))?;
        Ok(())
    }

    async fn audit(&mut self, j: Jejak<'_>) -> Result<(), RepoError> {
        let event = AuditWriteEvent {
            hasil: j.hasil.into(),
            ip: j.asal.ip.clone(),
            user_agent: j.asal.user_agent.clone(),
            sebelum: j.sebelum,
            sesudah: j.sesudah,
            metadata: j.metadata,
            ..AuditWriteEvent::baru(Some(j.pengguna_id), j.aksi, j.entitas.0, j.entitas.1)
        };
        self.0.audit(&event).await.map(|_| ())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        self.0.commit().await
    }
}
