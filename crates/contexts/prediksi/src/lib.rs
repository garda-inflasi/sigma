//! Pure prediction, XAI, model registry, and what-if scenario simulation context.
//! Formula in `simulate_scenario` mirrors Go `apps/api/internal/prediksi/usecase/simulasi.go` verbatim.

pub mod inflasi;
pub mod kesegaran;
pub mod komoditas;
pub mod pelatihan;
pub mod proyeksi;

use kernel::KernelError;
use serde::{Deserialize, Serialize};

pub const SUMBER_KOEFISIEN_ASUMSI: &str = "ASUMSI";
/// Shown with every simulation: none of the coefficients were estimated from data.
pub const CATATAN_KOEFISIEN: &str = "Terbatas: koefisien sensitivitas belum diestimasi dari data (riwayat pasokan, cuaca, dan subsidi belum tersedia) dan memakai asumsi generik yang sama untuk semua komoditas. Efek dijumlahkan linear di atas proyeksi model. Gunakan sebagai bahan diskusi, bukan keputusan final.";
pub const CURAH_HUJAN_NORMAL: f64 = 100.0;
pub const KOEF_HUJAN: f64 = 0.06;
pub const KOEF_PASOKAN: f64 = -0.35;
pub const KOEF_SUBSIDI: f64 = -0.18;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProyeksiDasar {
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub kabupaten_kode: String,
    pub horizon_hari: i32,
    pub harga_dasar: i64,
    pub nilai: i64,
    pub bawah: i64,
    pub atas: i64,
    pub model_versi: String,
    pub sumber_model: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SimulasiInput {
    pub hujan_pct: f64,
    pub pasokan_pct: f64,
    pub subsidi_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EfekSimulasi {
    pub faktor: String,
    pub parameter: f64,
    pub koefisien: f64,
    pub efek_pct: f64,
    pub sumber: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulasiHasil {
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub kabupaten_kode: String,
    pub horizon_hari: i32,
    pub harga_kini: i64,
    pub proyeksi: i64,
    pub dasar_pct: f64,
    pub hasil_pct: f64,
    pub bawah_pct: f64,
    pub atas_pct: f64,
    pub efek: Vec<EfekSimulasi>,
    pub model_versi: String,
    pub sumber_model: String,
    pub terbatas: bool,
}

fn round_dec(v: f64, decimals: i32) -> f64 {
    let f = 10f64.powi(decimals);
    (v * f).round() / f
}

fn pct_vs_base(target: i64, base: i64) -> f64 {
    if base <= 0 {
        return 0.0;
    }
    round_dec(((target - base) as f64 / base as f64) * 100.0, 1)
}

fn make_effect(faktor: &str, koef: f64, deviasi: f64, parameter: f64) -> EfekSimulasi {
    EfekSimulasi {
        faktor: faktor.to_string(),
        parameter,
        koefisien: koef,
        // `+ 0.0` turns a negative zero (a negative coefficient times no change) into zero.
        efek_pct: round_dec(koef * deviasi, 1) + 0.0,
        sumber: SUMBER_KOEFISIEN_ASUMSI.to_string(),
    }
}

/// Exact port of Go `hitungSkenario` (`simulasi.go`).
pub fn simulate_scenario(dasar: &ProyeksiDasar, p: SimulasiInput) -> Result<SimulasiHasil, KernelError> {
    if dasar.harga_dasar <= 0 {
        return Err(KernelError::Validation("harga dasar harus > 0".into()));
    }
    let efek = vec![
        make_effect(
            "Curah hujan sentra (vs normal)",
            KOEF_HUJAN,
            p.hujan_pct - CURAH_HUJAN_NORMAL,
            p.hujan_pct,
        ),
        make_effect(
            "Tambahan pasokan antardaerah",
            KOEF_PASOKAN,
            p.pasokan_pct,
            p.pasokan_pct,
        ),
        make_effect(
            "Subsidi ongkos angkut",
            KOEF_SUBSIDI,
            p.subsidi_pct,
            p.subsidi_pct,
        ),
    ];
    let total: f64 = efek.iter().map(|e| e.efek_pct).sum();
    let pct = pct_vs_base(dasar.nilai, dasar.harga_dasar);
    let bawah = pct_vs_base(dasar.bawah, dasar.harga_dasar);
    let atas = pct_vs_base(dasar.atas, dasar.harga_dasar);
    let hasil_pct = round_dec(pct + total, 1);

    Ok(SimulasiHasil {
        komoditas_kode: dasar.komoditas_kode.clone(),
        komoditas_nama: dasar.komoditas_nama.clone(),
        kabupaten_kode: dasar.kabupaten_kode.clone(),
        horizon_hari: dasar.horizon_hari,
        harga_kini: dasar.harga_dasar,
        proyeksi: ((dasar.harga_dasar as f64) * (1.0 + hasil_pct / 100.0)).round() as i64,
        dasar_pct: pct,
        hasil_pct,
        bawah_pct: round_dec(bawah + total, 1),
        atas_pct: round_dec(atas + total, 1),
        efek,
        model_versi: dasar.model_versi.clone(),
        sumber_model: dasar.sumber_model.clone(),
        terbatas: true,
    })
}

pub trait MlServiceClient: Send + Sync {
    fn trigger_train(&self, deadline_ms: u64) -> Result<(), KernelError>;
    fn trigger_refresh(&self, deadline_ms: u64) -> Result<(), KernelError>;
    fn trigger_eval(&self, deadline_ms: u64) -> Result<(), KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulation_matches_go_hitung_skenario_formula_verbatim() {
        let dasar = ProyeksiDasar {
            komoditas_kode: "CBR-01".into(),
            komoditas_nama: "Cabai Merah".into(),
            kabupaten_kode: "1171".into(),
            horizon_hari: 14,
            harga_dasar: 40_000,
            nilai: 44_000, // +10.0%
            bawah: 42_000, // +5.0%
            atas: 46_000,  // +15.0%
            model_versi: "v0.2.0".into(),
            sumber_model: "mlv2".into(),
        };
        let res = simulate_scenario(
            &dasar,
            SimulasiInput {
                hujan_pct: 120.0, // +20 * 0.06 = +1.2%
                pasokan_pct: 10.0, // 10 * -0.35 = -3.5%
                subsidi_pct: 5.0,  // 5 * -0.18 = -0.9%
            },
        )
        .unwrap();

        // total = +1.2 - 3.5 - 0.9 = -3.2% -> hasil = 10.0 - 3.2 = +6.8%
        assert!((res.dasar_pct - 10.0).abs() < 1e-6);
        assert!((res.hasil_pct - 6.8).abs() < 1e-6);
        assert!((res.bawah_pct - 1.8).abs() < 1e-6);
        assert!((res.atas_pct - 11.8).abs() < 1e-6);
        assert_eq!(res.proyeksi, 42_720);
        assert!(res.terbatas);
    }
}
