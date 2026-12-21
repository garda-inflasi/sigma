/**
 * Pemetaan prediksi dari representasi API (snake_case) ke model UI. Harga, perubahan, dan MAPE yang belum diketahui
 * bernilai null dan tampil sebagai "–", bukan 0.
 * Endpoint: GET /v1/prediksi, /v1/prediksi/{kode}, /v1/prediksi/registri; POST /v1/prediksi/segarkan dan /evaluasi.
 */

import type { FaktorXai, ProyeksiXai } from "@/lib/data/types";
import { formatPersen, formatRupiah } from "@/lib/format";

export interface RingkasanResponse {
  komoditas_kode: string;
  komoditas_nama: string;
  kabupaten_kode: string;
  horizon_hari: number;
  /** Harga nyata terakhir; null bila siklus ML belum mencatatnya. */
  harga_kini: number | null;
  /** Hari harga itu diamati (YYYY-MM-DD); null bila tidak tercatat. */
  tanggal_harga?: string | null;
  proyeksi: number;
  perubahan_pct: number | null;
  bawah_pct: number | null;
  atas_pct: number | null;
  model_nama?: string;
  model_versi: string;
  /** null bila model belum bisa diuji mundur. */
  mape: number | null;
  /** MODEL (registri), DEMO, atau SIKLUS_ML (terbit otomatis dari siklus training). */
  sumber: string;
}

export interface TitikResponse {
  tanggal: string;
  aktual?: number;
  proyeksi?: number;
  bawah?: number;
  atas?: number;
}

export interface ProyeksiResponse {
  komoditas_kode: string;
  komoditas_nama: string;
  kabupaten_kode: string;
  kabupaten_nama: string;
  horizon_hari: number;
  harga_kini: number | null;
  perubahan_pct: number | null;
  bawah_pct: number | null;
  atas_pct: number | null;
  seri: TitikResponse[] | null;
  faktor: FaktorXai[] | null;
  narasi: string;
  model: { nama: string; versi: string; mape: number | null; dilatih: string };
  rekomendasi: string[] | null;
  sumber: string;
}

export interface ModelResponse {
  /** ID BIGINT model sebagai string desimal ("123"); "<cycle_id>:komoditas:kabupaten" untuk model terbitan siklus ML. */
  id: string;
  /** Kode tampilan MDL-<komoditas>-<versi>; juga diterima sebagai rujukan model. Null bila tidak ada. */
  kode: string | null;
  komoditas_kode: string;
  komoditas_nama: string;
  nama: string;
  versi: string;
  mape: number | null;
  drift: number | null;
  status: string;
  dilatih_pada: string;
  sumber: string;
  catatan: string | null;
  /** MAPE baseline naif pada backtest yang sama; null bila tidak diukur (model demo). */
  baseline_mape: number | null;
  /** Rata-rata |galat| proyeksi yang sudah jatuh tempo; null bila belum ada. */
  mape_realisasi: number | null;
  n_evaluasi: number;
}

/** Status layanan ML dari GET /v1/prediksi/ml. */
export interface StatusMl {
  dikonfigurasi: boolean;
  tersedia: boolean;
  versi: string;
}

/** Jawaban POST /v1/prediksi/segarkan: jumlah proyeksi yang ditulis ulang. */
export interface SegarkanResponse {
  proyeksi: number;
  /** Komoditas dari siklus ML: server memulai siklus baru, proyeksinya terbit setelah siklus selesai. */
  siklus_dimulai?: boolean;
  pesan?: string;
}

/** Jawaban POST /v1/prediksi/evaluasi: jumlah proyeksi jatuh tempo yang baru dievaluasi. */
export interface EvaluasiResponse {
  dievaluasi: number;
  pesan?: string;
}

/** Persen atau "–" bila nilainya belum diketahui. */
export const teksPersen = (n: number | null, opts?: { signed?: boolean }): string =>
  n === null ? "–" : formatPersen(n, opts);

/** Rupiah atau "–" bila nilainya belum diketahui. */
export const teksRupiah = (n: number | null): string => (n === null ? "–" : formatRupiah(n));

const angkaId = (n: number): string => n.toLocaleString("id-ID");

/** Kalimat hasil penyegaran proyeksi untuk ditampilkan di halaman. */
export function ringkasSegarkan(res: SegarkanResponse, komoditas: string): string {
  if (res.pesan) return res.pesan;
  return `${angkaId(res.proyeksi)} proyeksi ditulis ulang untuk ${komoditas} dari harga terbaru dengan parameter model produksi.`;
}

/**
 * Kalimat hasil evaluasi. Nol bukan galat: belum ada proyeksi jatuh tempo yang punya harga
 * pembanding, atau semuanya sudah dievaluasi pada putaran sebelumnya (evaluasi idempoten).
 */
export function ringkasEvaluasi(res: EvaluasiResponse): string {
  if (res.pesan) return res.pesan;
  if (res.dievaluasi === 0) {
    return "Tidak ada proyeksi baru yang bisa dievaluasi: belum ada proyeksi jatuh tempo dengan harga pembanding, atau semuanya sudah dievaluasi.";
  }
  return `${angkaId(res.dievaluasi)} proyeksi jatuh tempo dievaluasi terhadap harga realisasi. MAPE realisasi di registri diperbarui.`;
}

/** Alasan "Segarkan proyeksi" tidak bisa dijalankan untuk komoditas ini; null bila bisa. */
export function alasanTakBisaSegarkan(model: BarisModel[] | undefined, komoditasKode: string, mlTersedia: boolean): string | null {
  const produksi = model?.find((m) => m.komoditasKode === komoditasKode && m.status === "PRODUKSI");
  // Proyeksi terbitan siklus disegarkan server dengan memulai siklus baru, tanpa layanan pelatihan.
  if (produksi?.terbitan) return null;
  if (!mlTersedia) return "Layanan ML tidak tersedia.";
  if (!produksi) return "Komoditas ini belum punya model produksi.";
  if (produksi.demo) return "Model produksi masih data demo; latih dan promosikan model dulu.";
  return null;
}

/** Hasil aksi massal registri (POST /v1/prediksi/registri/bulk). */
export interface AksiModelResult {
  berhasil: number;
  gagal: number;
  /** Alasan tiap model yang dilewati. */
  detail: { id: string; alasan: string }[];
}

export type AksiModel = "promosi" | "arsip";

/** Masukan simulasi; hujan 100 = normal, pasokan dan subsidi 0 = tanpa intervensi. */
export interface SimulasiInput {
  komoditasKode: string;
  hujanPct: number;
  pasokanPct: number;
  subsidiPct: number;
}

export interface SimulasiResponse {
  id: string;
  komoditas_kode: string;
  komoditas_nama: string;
  kabupaten_kode: string;
  horizon_hari: number;
  harga_kini: number;
  proyeksi: number;
  dasar_pct: number;
  hasil_pct: number;
  bawah_pct: number;
  atas_pct: number;
  efek: { faktor: string; parameter: number; koefisien: number; efek_pct: number; sumber: string }[];
  model_versi: string;
  sumber_model: string;
  terbatas: boolean;
  catatan: string;
}

/** Hasil simulasi yang dihitung server. */
export interface HasilSimulasi {
  id: string;
  komoditas: string;
  horizonHari: number;
  hargaKini: number;
  proyeksi: number;
  dasarPct: number;
  hasilPct: number;
  rentang: [number, number];
  efek: { faktor: string; efekPct: number; koefisien: number; sumber: string }[];
  /** Ada koefisien yang berupa asumsi, bukan estimasi dari data. */
  terbatas: boolean;
  catatan: string;
  /** Proyeksi dasar berasal dari model demo. */
  demo: boolean;
}

/** Satu baris tabel "Proyeksi seluruh komoditas". */
export interface BarisProyeksi {
  id: string;
  nama: string;
  kini: number | null;
  /** Hari harga kini diamati (YYYY-MM-DD). */
  tanggalHarga?: string | null;
  proyeksi: number | null;
  pct: number | null;
  lo: number | null;
  hi: number | null;
  mape: number | null;
  /** Data contoh dari seed, bukan keluaran model sungguhan. */
  demo: boolean;
}

/** Satu baris tabel "Registri model". */
export interface BarisModel {
  /** ID BIGINT model (string). Dipakai untuk tautan dan aksi; teks untuk manusia memakai `kode ?? id`. */
  id: string;
  kode: string | null;
  komoditasKode: string;
  komoditas: string;
  versi: string;
  /** MAPE backtest (lipatan uji) untuk model hasil pelatihan; bukan jaminan akurasi ke depan. */
  mape: number | null;
  baselineMape: number | null;
  mapeRealisasi: number | null;
  nEvaluasi: number;
  drift: number | null;
  status: "PRODUKSI" | "KANDIDAT" | "ARSIP";
  dilatihPada: string;
  catatan: string;
  demo: boolean;
  /** Terbit otomatis dari siklus ML; tidak bisa dipromosikan atau diarsipkan. */
  terbitan?: boolean;
}

/** Model hasil pelatihan yang lebih tua dari ini dianggap usang. */
export const MODEL_USANG_HARI = 30;

/** True bila model sungguhan (bukan demo) sudah lebih dari MODEL_USANG_HARI sejak dilatih. */
export function modelUsang(b: Pick<BarisModel, "demo" | "dilatihPada">, sekarang: Date = new Date()): boolean {
  if (b.demo) return false;
  const umurHari = (sekarang.getTime() - new Date(b.dilatihPada).getTime()) / 86_400_000;
  return umurHari > MODEL_USANG_HARI;
}

const STATUS_MODEL: readonly BarisModel["status"][] = [
  "PRODUKSI",
  "KANDIDAT",
  "ARSIP",
];

export const isDemo = (sumber: string): boolean => sumber === "DEMO";

/** Rentang perubahan; null bila salah satu batas tidak diketahui. */
const rentangPct = (lo: number | null, hi: number | null): [number, number] | null =>
  lo === null || hi === null ? null : [lo, hi];

export function toProyeksiXai(r: ProyeksiResponse): ProyeksiXai {
  return {
    komoditasKode: r.komoditas_kode,
    nama: r.komoditas_nama,
    horizonHari: r.horizon_hari,
    perubahanPct: r.perubahan_pct,
    interval: rentangPct(r.bawah_pct, r.atas_pct),
    hargaKini: r.harga_kini,
    seri: (r.seri ?? []).map((t) => ({
      tanggal: t.tanggal,
      ...(t.aktual !== undefined ? { aktual: t.aktual } : {}),
      ...(t.proyeksi !== undefined ? { proyeksi: t.proyeksi } : {}),
      ...(t.bawah !== undefined && t.atas !== undefined
        ? { rentang: [t.bawah, t.atas] as [number, number] }
        : {}),
    })),
    faktor: r.faktor ?? [],
    narasi: r.narasi,
    model: r.model,
    rekomendasi: r.rekomendasi ?? [],
    demo: isDemo(r.sumber),
  };
}

export function toBarisProyeksi(r: RingkasanResponse): BarisProyeksi {
  return {
    id: r.komoditas_kode,
    nama: r.komoditas_nama,
    kini: r.harga_kini,
    ...(r.tanggal_harga ? { tanggalHarga: r.tanggal_harga } : {}),
    proyeksi: r.proyeksi,
    pct: r.perubahan_pct,
    lo: r.bawah_pct,
    hi: r.atas_pct,
    mape: r.mape,
    demo: isDemo(r.sumber),
  };
}

export function toBarisModel(r: ModelResponse): BarisModel {
  return {
    id: r.id,
    kode: r.kode ?? null,
    komoditasKode: r.komoditas_kode,
    komoditas: r.komoditas_nama,
    versi: r.versi,
    mape: r.mape,
    baselineMape: r.baseline_mape,
    mapeRealisasi: r.mape_realisasi,
    nEvaluasi: r.n_evaluasi,
    drift: r.drift,
    status: (STATUS_MODEL as readonly string[]).includes(r.status)
      ? (r.status as BarisModel["status"])
      : "ARSIP",
    dilatihPada: r.dilatih_pada,
    catatan: r.catatan ?? "",
    demo: isDemo(r.sumber),
    terbitan: r.sumber === "SIKLUS_ML",
  };
}

export function toHasilSimulasi(r: SimulasiResponse): HasilSimulasi {
  return {
    id: r.id,
    komoditas: r.komoditas_nama,
    horizonHari: r.horizon_hari,
    hargaKini: r.harga_kini,
    proyeksi: r.proyeksi,
    dasarPct: r.dasar_pct,
    hasilPct: r.hasil_pct,
    rentang: [r.bawah_pct, r.atas_pct],
    efek: (r.efek ?? []).map((e) => ({ faktor: e.faktor, efekPct: e.efek_pct, koefisien: e.koefisien, sumber: e.sumber })),
    terbatas: r.terbatas,
    catatan: r.catatan,
    demo: isDemo(r.sumber_model),
  };
}
