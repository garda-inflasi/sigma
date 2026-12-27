//! A field task: record the price of some commodities in one market before a deadline.

use chrono::{DateTime, TimeDelta, Utc};
use kernel::{Id, JenisId, KernelError, ValidationError, normalize_single_line};
use uuid::Uuid;

#[derive(Debug)]
pub enum JenisTugas {}

impl JenisId for JenisTugas {
    const NAMA: &'static str = "tugas";
    type Nilai = i64;
}

pub type TugasId = Id<JenisTugas>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTugas {
    Belum,
    Berjalan,
    Terlambat,
    Selesai,
}

impl StatusTugas {
    pub const SEMUA: [Self; 4] = [Self::Belum, Self::Berjalan, Self::Terlambat, Self::Selesai];

    pub fn nama(self) -> &'static str {
        match self {
            Self::Belum => "BELUM",
            Self::Berjalan => "BERJALAN",
            Self::Terlambat => "TERLAMBAT",
            Self::Selesai => "SELESAI",
        }
    }

    pub fn parse(teks: &str) -> Option<Self> {
        Self::SEMUA.into_iter().find(|s| s.nama() == teks)
    }
}

/// Task as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tugas {
    pub id: TugasId,
    /// Older code (`TGS-…`).
    pub kode: Option<String>,
    pub judul: String,
    pub pasar_id: String,
    pub pasar_nama: String,
    pub petugas_id: Uuid,
    pub komoditas: Vec<String>,
    /// Price type as the `harga` context names it.
    pub tipe: String,
    pub tenggat: DateTime<Utc>,
    pub target: i32,
    pub jumlah_selesai: i32,
    pub tersimpan: StatusTugas,
}

impl Tugas {
    /// An open task past its deadline is late, whatever its stored status says.
    pub fn status(&self, sekarang: DateTime<Utc>) -> StatusTugas {
        match self.tersimpan {
            StatusTugas::Selesai => StatusTugas::Selesai,
            _ if self.tenggat < sekarang => StatusTugas::Terlambat,
            _ if self.jumlah_selesai > 0 => StatusTugas::Berjalan,
            lain => lain,
        }
    }
}

/// Which tasks a caller may see: all, those in one regency, or their own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cakupan {
    pub semua: bool,
    pub kabupaten_kode: Option<String>,
    pub pemilik_id: Option<Uuid>,
}

impl Cakupan {
    pub fn milik(petugas_id: Uuid) -> Self {
        Self {
            pemilik_id: Some(petugas_id),
            ..Self::default()
        }
    }
}

/// Why a task was not closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlasanLewat {
    BelumLengkap,
    /// Also for a task outside the scope of the caller, so that its existence is not revealed.
    TidakDitemukan,
    SudahSelesai,
}

impl AlasanLewat {
    pub fn nama(self) -> &'static str {
        match self {
            Self::BelumLengkap => "BELUM_LENGKAP",
            Self::TidakDitemukan => "TIDAK_DITEMUKAN",
            Self::SudahSelesai => "SUDAH_SELESAI",
        }
    }
}

/// `None` when the task may be closed.
pub fn periksa_selesai(is_selesai: bool, jumlah_selesai: i32, target: i32) -> Option<AlasanLewat> {
    if is_selesai {
        Some(AlasanLewat::SudahSelesai)
    } else if jumlah_selesai < target {
        Some(AlasanLewat::BelumLengkap)
    } else {
        None
    }
}

/// Price types as the `harga` context names them.
const TIPE: [&str; 2] = ["KONSUMEN", "PRODUSEN"];
const MAKS_JUDUL: usize = 120;
const MAKS_KOMODITAS: usize = 50;
const MAKS_TENGGAT: TimeDelta = TimeDelta::days(366);

/// What an officer is asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RencanaTugas {
    pub judul: String,
    pub pasar_id: String,
    /// Without repetition, in the order in which they were given.
    pub komoditas: Vec<String>,
    pub tipe: String,
    pub tenggat: DateTime<Utc>,
}

impl RencanaTugas {
    /// Clean text and check every rule that needs no database. A deadline that stays as it was (`lama`) may have passed.
    pub fn periksa(
        mut self,
        kini: DateTime<Utc>,
        lama: Option<DateTime<Utc>>,
    ) -> Result<Self, ValidationError> {
        self.judul = normalize_single_line("judul", &self.judul, 3, MAKS_JUDUL).map_err(|e| match e {
            KernelError::Validation(pesan) => ValidationError::new("judul", pesan),
            e => ValidationError::new("judul", e.to_string()),
        })?;
        if !TIPE.contains(&self.tipe.as_str()) {
            return Err(ValidationError::new("tipe", "tipe harus KONSUMEN atau PRODUSEN"));
        }
        let mut unik: Vec<String> = Vec::with_capacity(self.komoditas.len());
        for kode in self.komoditas {
            if !unik.contains(&kode) {
                unik.push(kode);
            }
        }
        self.komoditas = unik;
        if self.komoditas.is_empty() || self.komoditas.len() > MAKS_KOMODITAS {
            let pesan = format!("pilih 1 hingga {MAKS_KOMODITAS} komoditas");
            return Err(ValidationError::new("komoditas", pesan));
        }
        if lama != Some(self.tenggat) && (self.tenggat <= kini || self.tenggat > kini + MAKS_TENGGAT) {
            return Err(ValidationError::new(
                "tenggat",
                "tenggat harus di masa depan dan paling lama satu tahun lagi",
            ));
        }
        Ok(self)
    }

    /// Number of prices that fill the task.
    pub fn target(&self) -> i32 {
        i32::try_from(self.komoditas.len()).unwrap_or(i32::MAX)
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn the_clock_decides_whether_an_open_task_is_late() {
        let kini = DateTime::from_timestamp(1_798_000_000, 0).unwrap();
        let status = |tersimpan, jumlah_selesai, sisa| {
            let t = Tugas {
                id: TugasId::new(1).unwrap(),
                kode: None,
                judul: String::new(),
                pasar_id: String::new(),
                pasar_nama: String::new(),
                petugas_id: Uuid::nil(),
                komoditas: vec![],
                tipe: "KONSUMEN".into(),
                tenggat: kini + TimeDelta::seconds(sisa),
                target: 2,
                jumlah_selesai,
                tersimpan,
            };
            t.status(kini)
        };
        assert_eq!(
            status(StatusTugas::Belum, 0, 0),
            StatusTugas::Belum,
            "the deadline itself is still in time"
        );
        assert_eq!(status(StatusTugas::Belum, 1, 1), StatusTugas::Berjalan);
        assert_eq!(status(StatusTugas::Berjalan, 1, -1), StatusTugas::Terlambat);
        assert_eq!(status(StatusTugas::Selesai, 2, -1), StatusTugas::Selesai);
    }

    #[test]
    fn a_plan_is_cleaned_and_its_deadline_lies_ahead() {
        let kini = DateTime::from_timestamp(1_798_000_000, 0).unwrap();
        let rencana = |ubah: fn(&mut RencanaTugas)| {
            let mut r = RencanaTugas {
                judul: "  Survei   pagi ".into(),
                pasar_id: "P".into(),
                komoditas: vec!["A".into(), "B".into(), "A".into()],
                tipe: "KONSUMEN".into(),
                tenggat: DateTime::from_timestamp(1_798_000_001, 0).unwrap(),
            };
            ubah(&mut r);
            r
        };
        let baik = rencana(|_| ()).periksa(kini, None).unwrap();
        assert_eq!((baik.komoditas.len(), baik.target()), (2, 2));
        assert_eq!(baik.judul.trim(), baik.judul);
        let salah = |ubah| rencana(ubah).periksa(kini, None).unwrap_err().field;
        assert_eq!(salah(|r| r.judul = " ".into()), "judul");
        assert_eq!(salah(|r| r.tipe = "GROSIR".into()), "tipe");
        assert_eq!(salah(|r| r.komoditas.clear()), "komoditas");
        assert_eq!(
            salah(|r| r.komoditas = (0..51).map(|i| i.to_string()).collect()),
            "komoditas"
        );
        assert_eq!(salah(|r| r.tenggat -= TimeDelta::seconds(1)), "tenggat");
        assert_eq!(salah(|r| r.tenggat += TimeDelta::days(367)), "tenggat");
        let lewat = rencana(|r| r.tenggat -= TimeDelta::days(1));
        let lama = lewat.tenggat;
        assert!(
            lewat.periksa(kini, Some(lama)).is_ok(),
            "an old deadline that is not changed"
        );
    }

    #[test]
    fn only_a_filled_open_task_can_be_closed() {
        assert_eq!(periksa_selesai(false, 2, 2), None);
        assert_eq!(periksa_selesai(false, 1, 2), Some(AlasanLewat::BelumLengkap));
        assert_eq!(periksa_selesai(true, 2, 2), Some(AlasanLewat::SudahSelesai));
    }
}
