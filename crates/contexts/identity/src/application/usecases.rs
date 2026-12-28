mod aktivasi;
mod ganti_sandi;
mod keluar;
mod masuk;
mod masuk_google;
mod mfa;
mod passkey;
mod penerbit;
mod perbarui_sesi;
mod profil;
mod reset_sandi;
mod riwayat;
mod validasi_mfa;

use std::fmt;
use std::sync::Arc;

use kernel::Clock;

use super::ports::inbound::{
    AktifkanMfa, Aktivasi, CabutSesi, CabutSesiLain, DaftarPasskey, DaftarSesi, GantiSandi, KelolaPasskey,
    Keluar, KeluarSemua, KodeCadanganBaru, Masuk, MasukGoogle, MasukPasskey, MintaReset, NonaktifkanMfa,
    PerbaruiSesi, ProfilSaya, ResetSandi, RiwayatAktivitas, RiwayatMasuk, SiapkanMfa, UbahProfil,
    ValidasiMfa,
};
use super::ports::outbound::{
    Google, IdentitasQueries, IdentitasUow, Impersonasi, Kriptografi, Lokasi, PenandaCabut,
    PencatatPercobaan, Sandi, StateGoogle, Surat, TantanganPasskey, VerifikatorPasskey,
};

#[derive(Clone)]
pub struct IdentitasDeps {
    pub queries: Arc<dyn IdentitasQueries>,
    pub uow: Arc<dyn IdentitasUow>,
    pub percobaan: Arc<dyn PencatatPercobaan>,
    pub state_google: Arc<dyn StateGoogle>,
    pub tantangan_passkey: Arc<dyn TantanganPasskey>,
    pub passkey: Arc<dyn VerifikatorPasskey>,
    pub sandi: Arc<dyn Sandi>,
    pub kripto: Arc<dyn Kriptografi>,
    pub surat: Arc<dyn Surat>,
    pub penanda: Arc<dyn PenandaCabut>,
    pub google: Arc<dyn Google>,
    pub lokasi: Arc<dyn Lokasi>,
    pub impersonasi: Arc<dyn Impersonasi>,
    pub clock: Arc<dyn Clock>,
}

impl fmt::Debug for IdentitasDeps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IdentitasDeps")
    }
}

#[derive(Clone)]
pub struct IdentitasUseCases {
    pub masuk: Arc<dyn Masuk>,
    pub validasi_mfa: Arc<dyn ValidasiMfa>,
    pub masuk_google: Arc<dyn MasukGoogle>,
    pub masuk_passkey: Arc<dyn MasukPasskey>,
    pub daftar_passkey: Arc<dyn DaftarPasskey>,
    pub kelola_passkey: Arc<dyn KelolaPasskey>,
    pub aktivasi: Arc<dyn Aktivasi>,
    pub minta_reset: Arc<dyn MintaReset>,
    pub reset_sandi: Arc<dyn ResetSandi>,
    pub perbarui_sesi: Arc<dyn PerbaruiSesi>,
    pub keluar: Arc<dyn Keluar>,
    pub keluar_semua: Arc<dyn KeluarSemua>,
    pub daftar_sesi: Arc<dyn DaftarSesi>,
    pub cabut_sesi: Arc<dyn CabutSesi>,
    pub cabut_sesi_lain: Arc<dyn CabutSesiLain>,
    pub riwayat_masuk: Arc<dyn RiwayatMasuk>,
    pub riwayat_aktivitas: Arc<dyn RiwayatAktivitas>,
    pub profil_saya: Arc<dyn ProfilSaya>,
    pub ubah_profil: Arc<dyn UbahProfil>,
    pub ganti_sandi: Arc<dyn GantiSandi>,
    pub siapkan_mfa: Arc<dyn SiapkanMfa>,
    pub aktifkan_mfa: Arc<dyn AktifkanMfa>,
    pub kode_cadangan_baru: Arc<dyn KodeCadanganBaru>,
    pub nonaktifkan_mfa: Arc<dyn NonaktifkanMfa>,
}

impl fmt::Debug for IdentitasUseCases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IdentitasUseCases")
    }
}

pub fn build(deps: IdentitasDeps) -> IdentitasUseCases {
    let d = Arc::new(deps);
    IdentitasUseCases {
        masuk: Arc::new(masuk::MasukService(d.clone())),
        validasi_mfa: Arc::new(validasi_mfa::ValidasiMfaService(d.clone())),
        masuk_google: Arc::new(masuk_google::MasukGoogleService(d.clone())),
        masuk_passkey: Arc::new(passkey::MasukPasskeyService(d.clone())),
        daftar_passkey: Arc::new(passkey::DaftarPasskeyService(d.clone())),
        kelola_passkey: Arc::new(passkey::KelolaPasskeyService(d.clone())),
        aktivasi: Arc::new(aktivasi::AktivasiService(d.clone())),
        minta_reset: Arc::new(reset_sandi::MintaResetService(d.clone())),
        reset_sandi: Arc::new(reset_sandi::ResetSandiService(d.clone())),
        perbarui_sesi: Arc::new(perbarui_sesi::PerbaruiSesiService(d.clone())),
        keluar: Arc::new(keluar::KeluarService(d.clone())),
        keluar_semua: Arc::new(keluar::KeluarSemuaService(d.clone())),
        daftar_sesi: Arc::new(riwayat::DaftarSesiService(d.clone())),
        cabut_sesi: Arc::new(riwayat::CabutSesiService(d.clone())),
        cabut_sesi_lain: Arc::new(riwayat::CabutSesiLainService(d.clone())),
        riwayat_masuk: Arc::new(riwayat::RiwayatMasukService(d.clone())),
        riwayat_aktivitas: Arc::new(riwayat::RiwayatAktivitasService(d.clone())),
        profil_saya: Arc::new(profil::ProfilSayaService(d.clone())),
        ubah_profil: Arc::new(profil::UbahProfilService(d.clone())),
        ganti_sandi: Arc::new(ganti_sandi::GantiSandiService(d.clone())),
        siapkan_mfa: Arc::new(mfa::SiapkanMfaService(d.clone())),
        aktifkan_mfa: Arc::new(mfa::AktifkanMfaService(d.clone())),
        kode_cadangan_baru: Arc::new(mfa::KodeCadanganBaruService(d.clone())),
        nonaktifkan_mfa: Arc::new(mfa::NonaktifkanMfaService(d)),
    }
}
