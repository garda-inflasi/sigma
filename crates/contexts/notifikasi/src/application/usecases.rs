mod kirim_push;
mod perangkat;

use std::fmt;
use std::sync::Arc;

use kernel::Clock;

use super::ports::inbound::{DaftarPerangkat, HapusPerangkat, KirimPush};
use super::ports::outbound::{AntreanPush, PengirimPush, PerangkatUow};
use crate::domain::push::JamTenang;

/// What an API needs; sending belongs to the worker, see [`pengirim`].
#[derive(Clone)]
pub struct NotifikasiUseCases {
    pub daftar_perangkat: Arc<dyn DaftarPerangkat>,
    pub hapus_perangkat: Arc<dyn HapusPerangkat>,
}

impl fmt::Debug for NotifikasiUseCases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NotifikasiUseCases")
    }
}

pub fn build(uow: Arc<dyn PerangkatUow>) -> NotifikasiUseCases {
    let perangkat = Arc::new(perangkat::PerangkatService { uow });
    NotifikasiUseCases {
        daftar_perangkat: perangkat.clone(),
        hapus_perangkat: perangkat,
    }
}

pub fn pengirim(
    antrean: Arc<dyn AntreanPush>,
    pengirim: Arc<dyn PengirimPush>,
    clock: Arc<dyn Clock>,
    jam_tenang: Option<JamTenang>,
) -> Arc<dyn KirimPush> {
    Arc::new(kirim_push::KirimPushService {
        antrean,
        pengirim,
        clock,
        jam_tenang,
    })
}
