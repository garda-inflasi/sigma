/**
 * Akurasi prediksi harga yang terbit (`GET /v1/prediksi/evaluasi`): uji mundur tersimpan dan realisasi. Kalimat
 * kesimpulan disusun di sini dari angka, tidak pernah dari teks tetap.
 */
import { formatPersen } from "@/lib/format";

export interface AngkaUkuran {
  mape: number;
  /** Rupiah hanya bermakna di dalam satu komoditas; null untuk gabungan. */
  mae_rp: number | null;
  rmse_rp: number | null;
  bias_pct: number;
  /** null bila pembandingnya memang tidak pernah terbit dengan rentang. */
  cakupan_80_pct: number | null;
  lebar_rentang_pct: number | null;
  pinball_p10_pct: number | null;
  pinball_p90_pct: number | null;
}

export interface BarisUkuran {
  lingkup_hari: "SEMUA" | "HARI_BESAR";
  /** 0 berarti gabungan 7, 14, dan 30 hari dengan bobot sama. */
  horizon_hari: 0 | 7 | 14 | 30;
  n_titik: number;
  n_minggu: number;
  ukuran: {
    model: AngkaUkuran;
    harga_terakhir: AngkaUkuran;
    rasio: number | null;
    dasar_rasio: "MAE" | "MAPE";
    ik95: { mape: [number, number]; selisih_mape: [number, number] } | null;
    ik95_alasan: string | null;
  };
}

interface TakTersedia {
  tersedia: false;
  alasan: string | null;
}

export interface UjiMundurTersedia {
  tersedia: true;
  alasan: null;
  dibuat_pada: string;
  durasi_ms: number;
  versi_kode: string;
  konfigurasi: {
    window_days?: number;
    half_life_days?: number | null;
    event_weight?: number;
  };
  data_mulai: string;
  uji_mulai: string;
  uji_selesai: string;
  jumlah_seri: number;
  jumlah_titik: number;
  rincian: {
    dikeluarkan?: { target_terusan: number; asal_terusan: number };
    bootstrap?: { blok_minggu: number; ulangan: number; seed: number };
    audit_kebocoran?: {
      n_dinilai: number;
      mape_replay: number | null;
      mape_data_terpotong: number | null;
    } | null;
  };
  ukuran: BarisUkuran[];
}

export interface RealisasiTersedia {
  tersedia: true;
  alasan: null;
  target_dari: string;
  target_sampai: string;
  jumlah_titik: number;
  jumlah_seri: number;
  data_sedikit: boolean;
  tanpa_harga_pembanding: number;
  ukuran: BarisUkuran[];
}

export interface EvaluasiModel {
  komoditas_kode: string | null;
  komoditas_tersedia: { kode: string; nama: string }[];
  uji_mundur: UjiMundurTersedia | TakTersedia;
  realisasi:
    RealisasiTersedia | (TakTersedia & { jatuh_tempo_pertama?: string | null });
}

/** Keadaan perhitungan evaluasi di worker ML (`GET /v1/ml/evaluasi/status`). */
export interface StatusEvaluasi {
  terjangkau: boolean;
  berjalan: boolean;
  mulai: string | null;
  selesai: string | null;
  gagal: boolean;
  /** Jadwal otomatis, mis. ["11:30", "19:30"]. */
  jam_wib: string[] | null;
}

export const STATUS_EVALUASI_KOSONG: StatusEvaluasi = {
  terjangkau: false,
  berjalan: false,
  mulai: null,
  selesai: null,
  gagal: false,
  jam_wib: null,
};

/** Mode tanpa backend: tidak ada angka contoh, karena angka akurasi palsu menyesatkan. */
export const EVALUASI_KOSONG: EvaluasiModel = {
  komoditas_kode: null,
  komoditas_tersedia: [],
  uji_mundur: {
    tersedia: false,
    alasan: "Hasil evaluasi memerlukan backend.",
  },
  realisasi: { tersedia: false, alasan: "Realisasi memerlukan backend." },
};

export const cariUkuran = (
  baris: BarisUkuran[],
  horizon: BarisUkuran["horizon_hari"],
  lingkup: BarisUkuran["lingkup_hari"] = "SEMUA",
) =>
  baris.find((b) => b.horizon_hari === horizon && b.lingkup_hari === lingkup);

export type Putusan = "lebih-baik" | "lebih-buruk" | "belum-terbukti";

/** Beda hanya diakui bila seluruh interval kepercayaan selisihnya berada di satu sisi 0. */
export function putusan(b: BarisUkuran): Putusan {
  const selisih = b.ukuran.ik95?.selisih_mape;
  if (!selisih) return "belum-terbukti";
  if (selisih[1] < 0) return "lebih-baik";
  if (selisih[0] > 0) return "lebih-buruk";
  return "belum-terbukti";
}

/** Dua angka yang tampak sama setelah dibulatkan diberi satu desimal lagi. */
function sepasang(a: number, b: number): [string, string] {
  const digits = a !== b && formatPersen(a) === formatPersen(b) ? 2 : 1;
  return [formatPersen(a, { digits }), formatPersen(b, { digits })];
}

export function kesimpulan(b: BarisUkuran): string {
  const [model, acuan] = sepasang(
    b.ukuran.model.mape,
    b.ukuran.harga_terakhir.mape,
  );
  const banding = {
    "lebih-baik": `lebih baik daripada harga terakhir (${acuan})`,
    "lebih-buruk": `lebih buruk daripada harga terakhir (${acuan})`,
    "belum-terbukti": `belum terbukti berbeda dari harga terakhir (${acuan})`,
  }[putusan(b)];
  return `Prediksi rata-rata meleset ${model}; ${banding}.`;
}
