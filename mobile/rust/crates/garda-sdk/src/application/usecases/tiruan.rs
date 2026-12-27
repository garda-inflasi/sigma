//! Tiruan semua port.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use super::klien::Klien;
use crate::application::ports::{
    Balasan, BrankasToken, Cache, Jam, PembuatId, PembukaSimpanan, Permintaan, Simpanan, Transport,
};
use crate::domain::galat::{Galat, Jenis};
use crate::domain::rahasia::Rahasia;

pub fn waktu(menit: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 27, 1, menit, 0).unwrap()
}

pub fn balasan(status: u16, isi: &Value) -> Balasan {
    Balasan {
        status,
        isi: isi.to_string().into_bytes(),
        etag: None,
        waktu_server: None,
        coba_lagi_detik: None,
    }
}

pub fn galat(status: u16, kode: &str) -> Balasan {
    let isi = json!({"code": kode, "message": "m", "details": {"field": "x"}, "request_id": "r-1"});
    balasan(status, &json!({ "error": isi }))
}

#[derive(Default)]
pub struct TransportTiruan {
    jawaban: Mutex<VecDeque<Result<Balasan, Jenis>>>,
    terkirim: Mutex<Vec<Permintaan>>,
}

impl TransportTiruan {
    pub fn jumlah(&self) -> usize {
        self.terkirim.lock().unwrap().len()
    }
    pub fn terakhir(&self) -> Permintaan {
        self.terkirim.lock().unwrap().last().unwrap().clone()
    }
}

#[async_trait]
impl Transport for TransportTiruan {
    async fn kirim(&self, p: &Permintaan) -> Result<Balasan, Jenis> {
        self.terkirim.lock().unwrap().push(p.clone());
        self.jawaban
            .lock()
            .unwrap()
            .pop_front()
            .expect("permintaan tanpa jawaban")
    }
}

#[derive(Default)]
pub struct JamTiruan(Mutex<Vec<u128>>);

impl JamTiruan {
    pub fn tidur_ms(&self) -> Vec<u128> {
        self.0.lock().unwrap().clone()
    }
}

#[async_trait]
impl Jam for JamTiruan {
    fn sekarang(&self) -> DateTime<Utc> {
        waktu(30)
    }
    async fn tidur(&self, lama: Duration) {
        self.0.lock().unwrap().push(lama.as_millis());
    }
}

pub struct IdTiruan;

impl PembuatId for IdTiruan {
    fn kunci(&self) -> Result<Rahasia, Galat> {
        Ok(Rahasia::baru("ab".repeat(32)))
    }
    fn acak(&self, batas: u64) -> u64 {
        batas.saturating_sub(1)
    }
}

pub struct Lingkungan {
    pub transport: Arc<TransportTiruan>,
    pub jam: Arc<JamTiruan>,
    pub klien: Arc<Klien>,
}

impl Lingkungan {
    pub fn baru(jawaban: impl IntoIterator<Item = Result<Balasan, Jenis>>) -> Self {
        let jawaban = Mutex::new(jawaban.into_iter().collect());
        let transport = Arc::new(TransportTiruan {
            jawaban,
            ..Default::default()
        });
        let jam = Arc::new(JamTiruan::default());
        let klien = Arc::new(Klien::baru(transport.clone(), jam.clone(), Arc::new(IdTiruan)));
        Self {
            transport,
            jam,
            klien,
        }
    }
}

#[derive(Default)]
pub struct SimpananTiruan(Mutex<HashMap<String, Cache>>);

impl Simpanan for SimpananTiruan {
    fn baca_cache(&self, sumber: &str) -> Result<Option<Cache>, Galat> {
        Ok(self.0.lock().unwrap().get(sumber).cloned())
    }
    fn tulis_cache(&self, sumber: &str, cache: &Cache) -> Result<(), Galat> {
        self.0.lock().unwrap().insert(sumber.into(), cache.clone());
        Ok(())
    }
}

#[derive(Default)]
pub struct PembukaTiruan(Mutex<HashMap<Uuid, Rahasia>>);

impl PembukaSimpanan for PembukaTiruan {
    fn ada(&self, akun: Uuid) -> bool {
        self.0.lock().unwrap().contains_key(&akun)
    }
    fn buka(&self, akun: Uuid, kunci: &Rahasia) -> Result<Arc<dyn Simpanan>, Galat> {
        let mut semua = self.0.lock().unwrap();
        if semua.entry(akun).or_insert_with(|| kunci.clone()) != kunci {
            return Err(Galat::lokal(Jenis::KunciHilang));
        }
        Ok(Arc::new(SimpananTiruan::default()))
    }
}

#[derive(Default)]
pub struct BrankasTiruan {
    isi: Mutex<HashMap<String, Rahasia>>,
    is_menolak: AtomicBool,
}

impl BrankasTiruan {
    pub fn jumlah_tulis(&self) -> usize {
        self.isi.lock().unwrap().len()
    }
    pub fn tolak_tulis(&self) {
        self.is_menolak.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl BrankasToken for BrankasTiruan {
    async fn baca(&self, kunci: &str) -> Result<Option<Rahasia>, Galat> {
        Ok(self.isi.lock().unwrap().get(kunci).cloned())
    }
    async fn tulis(&self, kunci: &str, nilai: &Rahasia) -> Result<(), Galat> {
        if self.is_menolak.load(Ordering::SeqCst) {
            return Err(Galat::lokal(Jenis::Brankas));
        }
        self.isi.lock().unwrap().insert(kunci.into(), nilai.clone());
        Ok(())
    }
}
