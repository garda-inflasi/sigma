use std::sync::Arc;

use async_trait::async_trait;
use kernel::{Clock, RepoError};

use super::periksa::{periksa, rincian_konflik};
use crate::application::HargaError;
use crate::application::ports::inbound::{
    EntriTersimpan, HasilKirim, Kebijakan, KirimHarga, KirimHargaCommand,
};
use crate::application::ports::outbound::{EntriBaru, EntriBerkunci, HargaUow};
use crate::domain::bentrok::cari_bentrok;
use crate::domain::kiriman::Kiriman;
use crate::domain::status::{StatusEntri, TugasId};

pub(super) struct KirimHargaService {
    pub(super) uow: Arc<dyn HargaUow>,
    pub(super) clock: Arc<dyn Clock>,
}

fn ulangan(lama: EntriBerkunci, kiriman: &Kiriman, kebijakan: Kebijakan) -> Result<HasilKirim, HargaError> {
    match kebijakan {
        Kebijakan::Web { .. } => Ok(HasilKirim::Diulang(lama.entri)),
        Kebijakan::Lapangan if lama.isi.as_ref() != Some(&kiriman.isi) => Err(HargaError::KunciDipakaiUlang),
        Kebijakan::Lapangan if lama.entri.status == StatusEntri::Konflik => lama
            .konflik
            .map(|rincian| HasilKirim::Konflik(lama.entri, rincian, true))
            .ok_or_else(|| RepoError::Internal("entri konflik tanpa rincian".into()).into()),
        Kebijakan::Lapangan => Ok(HasilKirim::Diulang(lama.entri)),
    }
}

#[async_trait]
impl KirimHarga for KirimHargaService {
    #[tracing::instrument(name = "kirim_harga", skip_all, fields(kebijakan = ?cmd.kebijakan))]
    async fn jalankan(&self, cmd: KirimHargaCommand) -> Result<HasilKirim, HargaError> {
        let sekarang = self.clock.now();
        let petugas = cmd.petugas_id;
        let kiriman = Kiriman::parse(cmd.kiriman, sekarang)?;
        let isi = &kiriman.isi;

        let mut tx = self.uow.mulai().await?;
        // First the lock: two sends with one key then see each other's entry.
        tx.kunci_bentrok(isi).await?;
        if let Some(kunci) = &cmd.kunci
            && let Some(lama) = tx.entri_berkunci(petugas, kunci).await?
        {
            return ulangan(lama, &kiriman, cmd.kebijakan);
        }
        if cmd.kebijakan == Kebijakan::Lapangan && !tx.is_kode_etik_disetujui(petugas).await? {
            return Err(HargaError::KodeEtikBelum);
        }
        let acuan = tx
            .acuan(&isi.pasar_id, &isi.komoditas_kode)
            .await?
            .ok_or(HargaError::AcuanTidakAktif)?;
        let data = tx.data_periksa(&kiriman, &acuan.kabupaten_kode, None).await?;
        let mut cek = periksa(isi, kiriman.foto_menyusul, &acuan, data);

        let mut status = StatusEntri::Diajukan;
        let mut konflik = None;
        let kandidat = tx.pembanding(isi, petugas).await?;
        if let Some(pembanding) = cari_bentrok(isi.harga.nilai(), isi.dicatat_pada, kandidat) {
            cek.flag.bentrok = true;
            match cmd.kebijakan {
                Kebijakan::Web { pertahankan: true } => {}
                Kebijakan::Web { pertahankan: false } => return Ok(HasilKirim::Bentrok(pembanding)),
                Kebijakan::Lapangan => {
                    let kabupaten = &acuan.kabupaten_kode;
                    let rincian = rincian_konflik(tx.as_mut(), isi, kabupaten, &pembanding, sekarang).await?;
                    cek.flag.konflik = Some(rincian.clone());
                    konflik = Some(rincian);
                    status = StatusEntri::Konflik;
                }
            }
        }

        let diminta = cmd
            .tugas_id
            .as_deref()
            .map(|t| TugasId::parse(t).ok_or(HargaError::TugasTidakCocok))
            .transpose()?;
        let tugas = tx.tugas(petugas, isi, diminta).await?;
        if diminta.is_some() && tugas.is_none() {
            return Err(HargaError::TugasTidakCocok);
        }

        let baru = EntriBaru {
            petugas_id: petugas,
            kunci: cmd.kunci.as_deref(),
            kiriman: &kiriman,
            satuan: &acuan.satuan,
            status,
            cek: &cek,
            perangkat_id: cmd.perangkat_id,
            versi_app: cmd.versi_app.as_deref(),
        };
        let Some((id, diterima_pada)) = tx.simpan(&baru).await? else {
            // The same key arrived for another market at the same time: answer with the entry that won.
            let kunci = cmd.kunci.as_deref().unwrap_or_default();
            let lama = tx.entri_berkunci(petugas, kunci).await?;
            let lama =
                lama.ok_or_else(|| RepoError::Internal("entri harga berkunci tidak ditemukan".into()))?;
            return ulangan(lama, &kiriman, cmd.kebijakan);
        };
        if let Some(tugas) = tugas {
            tx.tautkan_tugas(tugas, id, &isi.komoditas_kode).await?;
        }
        if status == StatusEntri::Konflik {
            tx.umumkan_konflik(petugas, id).await?;
        }
        tx.audit(&cmd.pelaku, petugas, id, isi, status).await?;
        tx.commit().await?;

        let entri = EntriTersimpan {
            id,
            kunci: cmd.kunci,
            status,
            versi: 1,
            dalam_geofence: cek.dalam_geofence,
            jarak_m: cek.flag.jarak_meter,
            diterima_pada,
        };
        Ok(match konflik {
            Some(rincian) => HasilKirim::Konflik(entri, rincian, false),
            None => HasilKirim::Tersimpan(entri),
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use kernel::{FixedClock, Principal};
    use uuid::Uuid;

    use super::*;
    use crate::application::ports::inbound::{
        CatatanKonflik, CatatanKonflikCommand, UbahHarga, UbahHargaCommand,
    };
    use crate::application::ports::outbound::AcuanKiriman;
    use crate::application::usecases::catatan_konflik::CatatanKonflikService;
    use crate::application::usecases::ubah_harga::UbahHargaService;
    use crate::domain::kiriman::KirimanMentah;
    use crate::domain::penyelesaian::Penolakan;
    use crate::domain::status::EntriId;
    use crate::testing::{HargaMemori, Isi, TugasMemori};

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);

    fn kini() -> DateTime<Utc> {
        DateTime::from_timestamp(1_798_000_000, 0).unwrap()
    }

    fn memori() -> HargaMemori {
        let acuan = AcuanKiriman {
            satuan: "kg".into(),
            kabupaten_kode: "1171".into(),
            lat: 5.55,
            lng: 95.32,
            radius_meter: 400,
            harga_acuan: 60_000,
        };
        let tugas = TugasMemori {
            id: TugasId::new(7).unwrap(),
            petugas_id: B,
            pasar_id: "PSR".into(),
            komoditas: vec!["KOM".into()],
        };
        HargaMemori::new(Isi {
            acuan: Some(("PSR".into(), "KOM".into(), acuan)),
            kode_etik: vec![A, B],
            tugas: vec![tugas],
            median: (Some((61_000, 3)), None),
            ..Isi::default()
        })
    }

    fn cmd(petugas_id: Uuid, kunci: &str, harga: i64, kebijakan: Kebijakan) -> KirimHargaCommand {
        let pelaku = Principal {
            user_id: petugas_id.to_string(),
            role: "OPS_MAHASISWA".into(),
            permissions: vec![],
            session_id: None,
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: kini(),
        };
        let kiriman = KirimanMentah {
            komoditas_kode: "KOM".into(),
            pasar_id: "PSR".into(),
            tipe: "KONSUMEN".into(),
            harga,
            ..KirimanMentah::default()
        };
        KirimHargaCommand {
            petugas_id,
            pelaku,
            kunci: Some(kunci.into()),
            tugas_id: None,
            kiriman,
            perangkat_id: None,
            versi_app: None,
            kebijakan,
        }
    }

    async fn kirim(m: &HargaMemori, cmd: KirimHargaCommand) -> Result<HasilKirim, HargaError> {
        KirimHargaService {
            uow: Arc::new(m.clone()),
            clock: Arc::new(FixedClock(kini())),
        }
        .jalankan(cmd)
        .await
    }

    #[tokio::test]
    async fn the_field_app_stores_a_conflict_and_the_web_asks_first() {
        let m = memori();
        assert!(matches!(
            kirim(&m, cmd(A, "a", 60_000, Kebijakan::Lapangan)).await,
            Ok(HasilKirim::Tersimpan(_))
        ));

        let web = |pertahankan| cmd(B, "w", 66_000, Kebijakan::Web { pertahankan });
        assert!(matches!(kirim(&m, web(false)).await, Ok(HasilKirim::Bentrok(p)) if p.harga == 60_000));
        assert_eq!(m.isi().entri.len(), 1);
        let tersimpan = kirim(&m, web(true)).await.unwrap();
        assert!(matches!(tersimpan, HasilKirim::Tersimpan(e) if e.status == StatusEntri::Diajukan));

        let hasil = kirim(&m, cmd(B, "b", 70_000, Kebijakan::Lapangan)).await.unwrap();
        let HasilKirim::Konflik(entri, rincian, false) = &hasil else {
            panic!("{hasil:?}")
        };
        assert_eq!(
            (entri.status, rincian.median_7_hari, rincian.selisih_persen),
            (StatusEntri::Konflik, Some(61_000), 16.7)
        );
        assert_eq!(m.isi().entri[2].tugas, TugasId::new(7));
        let lagi = kirim(&m, cmd(B, "b", 70_000, Kebijakan::Lapangan)).await;
        assert_eq!(
            lagi,
            Ok(HasilKirim::Konflik(entri.clone(), rincian.clone(), true))
        );
        let isi = m.isi();
        assert_eq!((isi.entri.len(), isi.audit.len()), (3, 3));
        assert_eq!(
            isi.diumumkan,
            [(B, entri.id)],
            "once, also when the price is sent again"
        );
    }

    #[tokio::test]
    async fn a_used_key_answers_only_to_the_same_content() {
        let m = memori();
        kirim(&m, cmd(A, "a", 60_000, Kebijakan::Lapangan)).await.unwrap();
        assert!(matches!(
            kirim(&m, cmd(A, "a", 60_000, Kebijakan::Lapangan)).await,
            Ok(HasilKirim::Diulang(_))
        ));
        assert_eq!(
            kirim(&m, cmd(A, "a", 1, Kebijakan::Lapangan)).await,
            Err(HargaError::KunciDipakaiUlang)
        );
        let web = cmd(A, "a", 1, Kebijakan::Web { pertahankan: false });
        assert!(matches!(kirim(&m, web).await, Ok(HasilKirim::Diulang(_))));
    }

    #[tokio::test]
    async fn a_refused_send_stores_nothing() {
        let m = memori();
        let lapangan = || cmd(A, "a", 60_000, Kebijakan::Lapangan);
        for tugas in ["7", "8", "x"] {
            let c = KirimHargaCommand {
                tugas_id: Some(tugas.into()),
                ..lapangan()
            };
            assert_eq!(kirim(&m, c).await, Err(HargaError::TugasTidakCocok), "{tugas}");
        }
        m.isi().audit_gagal = true;
        assert!(matches!(kirim(&m, lapangan()).await, Err(HargaError::Repo(_))));
        m.isi().kode_etik.clear();
        assert_eq!(kirim(&m, lapangan()).await, Err(HargaError::KodeEtikBelum));
        m.isi().acuan = None;
        let web = cmd(A, "a", 60_000, Kebijakan::Web { pertahankan: false });
        assert_eq!(kirim(&m, web).await, Err(HargaError::AcuanTidakAktif));
        assert!(m.isi().entri.is_empty());
    }

    async fn ubah(m: &HargaMemori, petugas: Uuid, versi: i32, harga: i64) -> Result<(i32, i32), HargaError> {
        let uc = UbahHargaService {
            uow: Arc::new(m.clone()),
            clock: Arc::new(FixedClock(kini())),
        };
        let c = UbahHargaCommand {
            petugas_id: petugas,
            pelaku: cmd(petugas, "", 1, Kebijakan::Lapangan).pelaku,
            id: EntriId::new(2).unwrap(),
            versi,
            harga,
            alasan: "salah ketik".into(),
        };
        uc.jalankan(c).await.map(|e| (e.entri.versi, e.harga))
    }

    #[tokio::test]
    async fn changing_the_price_settles_the_conflict_and_keeps_the_mark() {
        let m = memori();
        kirim(&m, cmd(A, "a", 60_000, Kebijakan::Lapangan)).await.unwrap();
        kirim(&m, cmd(B, "b", 70_000, Kebijakan::Lapangan)).await.unwrap();
        assert_eq!(ubah(&m, A, 1, 65_000).await, Err(HargaError::EntriTidakDitemukan));
        assert!(matches!(ubah(&m, B, 1, 0).await, Err(HargaError::Kiriman(_))));
        let audit = m.isi().audit.len();

        assert_eq!(ubah(&m, B, 1, 65_000).await, Ok((2, 65_000)));
        let konflik = |m: &HargaMemori| {
            let b = m.isi().entri[1].berkunci.clone();
            (b.entri.status, b.konflik.map(|k| k.selisih_persen))
        };
        assert_eq!(konflik(&m), (StatusEntri::Diajukan, Some(8.3)));
        assert_eq!(ubah(&m, B, 1, 65_000).await, Ok((2, 65_000)), "sent twice");
        assert_eq!(m.isi().audit.len(), audit + 1);
        let lama = Penolakan::VersiBerubah {
            versi: 2,
            status: StatusEntri::Diajukan,
        };
        assert_eq!(ubah(&m, B, 1, 60_000).await, Err(HargaError::Ditolak(lama)));
        assert_eq!(ubah(&m, B, 2, 60_000).await, Ok((3, 60_000)));
        assert_eq!(konflik(&m), (StatusEntri::Diajukan, None));

        // The first send, arriving again, still means this entry.
        let lagi = kirim(&m, cmd(B, "b", 70_000, Kebijakan::Lapangan)).await;
        assert!(matches!(lagi, Ok(HasilKirim::Diulang(e)) if e.versi == 3));
        m.isi().audit_gagal = true;
        assert!(matches!(ubah(&m, B, 3, 61_000).await, Err(HargaError::Repo(_))));
        assert_eq!(m.isi().entri[1].isi.harga.nilai(), 60_000);
    }

    #[tokio::test]
    async fn a_note_submits_a_conflict_once() {
        let m = memori();
        kirim(&m, cmd(A, "a", 60_000, Kebijakan::Lapangan)).await.unwrap();
        kirim(&m, cmd(B, "b", 70_000, Kebijakan::Lapangan)).await.unwrap();
        let uc = CatatanKonflikService {
            uow: Arc::new(m.clone()),
        };
        let beri = async |petugas_id, id, catatan: &str| {
            let c = CatatanKonflikCommand {
                petugas_id,
                pelaku: cmd(petugas_id, "", 1, Kebijakan::Lapangan).pelaku,
                id: EntriId::new(id).unwrap(),
                catatan: catatan.into(),
            };
            uc.jalankan(c)
                .await
                .map(|e| (e.entri.status, e.entri.versi, e.catatan))
        };
        let selesai = Ok((StatusEntri::Diajukan, 2, Some("eceran".into())));
        assert_eq!(beri(A, 2, "eceran").await, Err(HargaError::EntriTidakDitemukan));
        assert_eq!(beri(B, 2, " eceran ").await, selesai);
        assert_eq!(beri(B, 2, "eceran").await, selesai);
        let bukan = Err(HargaError::Ditolak(Penolakan::BukanKonflik(
            StatusEntri::Diajukan,
        )));
        assert_eq!(beri(B, 2, "lain").await, bukan);
        assert_eq!(beri(A, 1, "lain").await, bukan);
    }
}
