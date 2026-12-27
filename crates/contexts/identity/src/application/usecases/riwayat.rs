//! Sessions of the caller and what happened on the account.

use std::str::FromStr;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{ValidationError, decode_cursor, encode_cursor};
use uuid::Uuid;

use super::IdentitasDeps;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{
    CabutSesi, CabutSesiLain, DaftarSesi, HalamanRiwayat, RiwayatAktivitas, RiwayatMasuk, RiwayatQuery,
    SesiPemanggil, SesiSaya,
};
use crate::domain::aktivitas::{Aktivitas, JenisKejadian, Kejadian, SesiAktif};
use crate::domain::sesi::Asal;

const LIMIT_BAWAAN: i64 = 20;
const LIMIT_MAKS: i64 = 100;

type Posisi<T> = Option<(DateTime<Utc>, T)>;

fn halaman_diminta<T: FromStr>(q: &RiwayatQuery) -> Result<(Posisi<T>, i64), ValidationError> {
    let limit = q.limit.unwrap_or(LIMIT_BAWAAN);
    if !(1..=LIMIT_MAKS).contains(&limit) {
        return Err(ValidationError::new(
            "limit",
            format!("limit harus 1 hingga {LIMIT_MAKS}"),
        ));
    }
    let setelah = decode_cursor(q.cursor.as_deref());
    Ok((
        setelah.map_err(|_| ValidationError::new("cursor", "cursor tidak valid"))?,
        limit,
    ))
}

/// `isi` was read with one row more than `limit`, which tells whether there is a next page.
fn halaman<T>(mut isi: Vec<T>, limit: i64, cursor: impl Fn(&T) -> String) -> HalamanRiwayat<T> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let lanjut = isi.len() > limit;
    isi.truncate(limit);
    let next_cursor = isi.last().filter(|_| lanjut).map(cursor);
    HalamanRiwayat { isi, next_cursor }
}

pub(super) struct DaftarSesiService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl DaftarSesi for DaftarSesiService {
    async fn jalankan(&self, pemanggil: SesiPemanggil) -> Result<Vec<SesiSaya>, IdentitasError> {
        let semua = self.0.queries.sesi_aktif(pemanggil.pengguna_id).await?;
        let tandai = |sesi: SesiAktif| SesiSaya {
            is_saat_ini: pemanggil.sesi_id == Some(sesi.id),
            sesi,
        };
        Ok(semua.into_iter().map(tandai).collect())
    }
}

pub(super) struct CabutSesiService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl CabutSesi for CabutSesiService {
    #[tracing::instrument(name = "cabut_sesi", skip_all)]
    async fn jalankan(
        &self,
        pemanggil: SesiPemanggil,
        sesi_id: Uuid,
        asal: Asal,
    ) -> Result<(), IdentitasError> {
        if pemanggil.sesi_id == Some(sesi_id) {
            return Err(IdentitasError::SesiSedangDipakai);
        }
        let dicabut = self
            .0
            .akhiri_sesi(pemanggil.pengguna_id, sesi_id, "REVOKE_SESSION", &asal);
        if dicabut.await? {
            Ok(())
        } else {
            Err(IdentitasError::SesiTidakAda)
        }
    }
}

pub(super) struct CabutSesiLainService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl CabutSesiLain for CabutSesiLainService {
    #[tracing::instrument(name = "cabut_sesi_lain", skip_all)]
    async fn jalankan(&self, pemanggil: SesiPemanggil, asal: Asal) -> Result<usize, IdentitasError> {
        let ini = pemanggil.sesi_id.ok_or(IdentitasError::SesiTanpaId)?;
        self.0
            .akhiri_semua(pemanggil.pengguna_id, Some(ini), "REVOKE_OTHER_SESSIONS", &asal)
            .await
    }
}

pub(super) struct RiwayatMasukService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl RiwayatMasuk for RiwayatMasukService {
    async fn jalankan(&self, q: RiwayatQuery) -> Result<HalamanRiwayat<Kejadian>, IdentitasError> {
        let (setelah, limit) = halaman_diminta(&q)?;
        let mut isi = self
            .0
            .queries
            .kejadian_masuk(q.pengguna_id, setelah, limit + 1)
            .await?;
        for k in isi.iter_mut().filter(|k| k.jenis == JenisKejadian::Gagal) {
            k.perangkat.kota = k.ip.as_deref().and_then(|ip| self.0.lokasi.kota(ip));
        }
        Ok(halaman(isi, limit, |k| encode_cursor(k.waktu, &k.urut)))
    }
}

pub(super) struct RiwayatAktivitasService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl RiwayatAktivitas for RiwayatAktivitasService {
    async fn jalankan(&self, q: RiwayatQuery) -> Result<HalamanRiwayat<Aktivitas>, IdentitasError> {
        let (setelah, limit) = halaman_diminta(&q)?;
        let isi = self
            .0
            .queries
            .aktivitas(q.pengguna_id, setelah, limit + 1)
            .await?;
        Ok(halaman(isi, limit, |a| encode_cursor(a.waktu, &a.id.to_string())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_follow_each_other_and_reject_foreign_input() {
        let q = |cursor: Option<&str>, limit| RiwayatQuery {
            pengguna_id: Uuid::nil(),
            cursor: cursor.map(Into::into),
            limit,
        };
        for (cursor, limit) in [(None, Some(0)), (None, Some(101)), (Some("entah"), None)] {
            assert!(halaman_diminta::<i64>(&q(cursor, limit)).is_err());
        }
        assert_eq!(halaman_diminta::<i64>(&q(None, None)), Ok((None, 20)));
        let potong = |isi| halaman(isi, 2, |n: &i32| n.to_string());
        assert_eq!(potong(vec![3, 2, 1]).next_cursor.as_deref(), Some("2"));
        assert_eq!(potong(vec![2, 1]).next_cursor, None);
    }
}
