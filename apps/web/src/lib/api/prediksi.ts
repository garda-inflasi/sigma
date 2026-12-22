/**
 * Pemetaan prediksi dari representasi API (snake_case) ke model UI. Harga, perubahan, dan MAPE yang belum diketahui
 * bernilai null dan tampil sebagai "–", bukan 0.
 * Endpoint: GET /v1/prediksi, /v1/prediksi/{kode}, /v1/prediksi/registri; POST /v1/prediksi/segarkan dan /evaluasi.
 */

import type { FaktorXai, ProyeksiXai } from "@/lib/data/types";
import { formatPersen, formatRupiah } from "@/lib/format";

export interface RingkasanResponse extends KonteksResponse {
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

/** Bagian konteks kesegaran & penjelasan proyeksi (API baru; semuanya opsional untuk API lama). */
export interface PeringatanResponse {
  kode: string;
  pesan: string;
}

export interface KandidatModelResponse {
  family?: string | null;
  nama?: string | null;
  mape_pct?: number | null;
  mae_idr?: number | null;
  rmse_idr?: number | null;
  r2?: number | null;
  n_fold?: number | null;
  menang?: boolean | null;
}

export interface ModelTerpilihResponse {
  nama?: string | null;
  family?: string | null;
  versi?: string | null;
  mape_pct?: number | null;
  mae_idr?: number | null;
  rmse_idr?: number | null;
  r2?: number | null;
  horizon_hari?: number | null;
  dilatih_pada?: string | null;
  cutoff_data?: string | null;
  jumlah_sampel_crawler?: number | null;
  jumlah_sampel_lapangan?: number | null;
  bobot_ensemble?: Record<string, number> | null;
  proporsi_sumber?: {
    crawler?: number | null;
    lapangan?: number | null;
  } | null;
  kandidat?: KandidatModelResponse[] | null;
  metode_seleksi?: string | null;
  sumber?: string | null;
}

export interface KartuKendalaResponse {
  kelompok?: string | null;
  judul?: string | null;
  arah?: string | null;
  kontribusi_pct?: number | null;
  kontribusi_rp?: number | null;
  skor?: number | null;
  sumber_bukti?: string[] | null;
  ringkasan?: string | null;
  bukti?: Record<string, unknown> | null;
}

export interface KonteksResponse {
  cutoff_data?: string | null;
  tanggal_data_terakhir?: string | null;
  umur_data_hari?: number | null;
  data_basi?: boolean | null;
  model_terpilih?: ModelTerpilihResponse | null;
  seri_crawler?:
    { tanggal: string; nilai: number | null; sumber?: string | null }[] | null;
  seri_lapangan?:
    { tanggal: string; nilai: number | null; n?: number | null }[] | null;
  jalur_proyeksi?:
    | {
        horizon_hari: number;
        tanggal: string;
        nilai: number | null;
        bawah?: number | null;
        atas?: number | null;
      }[]
    | null;
  kartu_kendala?: KartuKendalaResponse[] | null;
  peringatan?: PeringatanResponse[] | null;
  kabupaten_tersedia?: string[] | null;
}

export interface ProyeksiResponse extends KonteksResponse {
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
  /** Asal model: SIKLUS_ML (kandidat/terbitan siklus ML), PELATIHAN (latih manual), atau DEMO. */
  asal_model?: string | null;
  /** Label asal untuk manusia, mis. "Siklus ML · C20261222T01Z". */
  label_sumber?: string | null;
  cycle_id?: string | null;
  cutoff_data?: string | null;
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
export const teksPersen = (
  n: number | null,
  opts?: { signed?: boolean },
): string => (n === null ? "–" : formatPersen(n, opts));

/** Rupiah atau "–" bila nilainya belum diketahui. */
export const teksRupiah = (n: number | null): string =>
  n === null ? "–" : formatRupiah(n);

const angkaId = (n: number): string => n.toLocaleString("id-ID");

/** Kalimat hasil penyegaran proyeksi untuk ditampilkan di halaman. */
export function ringkasSegarkan(
  res: SegarkanResponse,
  komoditas: string,
): string {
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
export function alasanTakBisaSegarkan(
  model: BarisModel[] | undefined,
  komoditasKode: string,
  mlTersedia: boolean,
): string | null {
  const produksi = model?.find(
    (m) => m.komoditasKode === komoditasKode && m.status === "PRODUKSI",
  );
  // Proyeksi terbitan siklus disegarkan server dengan memulai siklus baru, tanpa layanan pelatihan.
  if (produksi?.terbitan) return null;
  if (!mlTersedia) return "Layanan ML tidak tersedia.";
  if (!produksi) return "Komoditas ini belum punya model produksi.";
  if (produksi.demo)
    return "Model produksi masih data demo; latih dan promosikan model dulu.";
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
  /** Kabupaten/kota proyeksi dasar; tanpa ini server memakai Kota Banda Aceh. */
  kabupatenKode?: string;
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
  efek: {
    faktor: string;
    parameter: number;
    koefisien: number;
    efek_pct: number;
    sumber: string;
  }[];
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
  efek: {
    faktor: string;
    efekPct: number;
    koefisien: number;
    sumber: string;
  }[];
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
  /** Hari observasi riil terakhir yang dipakai proyeksi (YYYY-MM-DD). */
  cutoffData?: string | null;
  umurDataHari?: number | null;
  /** Cutoff lebih dari 7 hari sebelum hari ini (WIB). */
  dataBasi?: boolean;
  /** Kabupaten/kota yang punya proyeksi komoditas ini. */
  kabupatenTersedia?: string[];
  peringatan?: PeringatanProyeksi[];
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
  /** SIKLUS_ML, PELATIHAN, atau DEMO; null bila API lama. */
  asalModel?: string | null;
  labelSumber?: string | null;
  cycleId?: string | null;
  cutoffData?: string | null;
}

// ── Konteks kesegaran, model terpilih, dan kartu kendala ─────────────────

/** Cutoff yang lebih tua dari ini (hari, WIB) dianggap basi; sama dengan ambang server. */
export const AMBANG_BASI_HARI = 7;

export interface PeringatanProyeksi {
  kode: string;
  pesan: string;
}

export interface KandidatModel {
  family: string;
  nama: string;
  mapePct: number | null;
  maeIdr: number | null;
  rmseIdr: number | null;
  r2: number | null;
  nFold: number | null;
  menang: boolean;
}

export interface ModelTerpilih {
  nama: string;
  family: string | null;
  versi: string | null;
  mapePct: number | null;
  maeIdr: number | null;
  rmseIdr: number | null;
  r2: number | null;
  horizonHari: number | null;
  dilatihPada: string | null;
  cutoffData: string | null;
  jumlahSampelCrawler: number | null;
  jumlahSampelLapangan: number | null;
  bobotEnsemble: Record<string, number>;
  /** Proporsi sampel crawler vs lapangan (0..1); null bila tidak dicatat. */
  proporsiSumber: { crawler: number; lapangan: number } | null;
  kandidat: KandidatModel[];
  metodeSeleksi: string | null;
  sumber: string | null;
}

export type ArahKendala = "NAIK" | "TURUN" | "NETRAL";

export interface KartuKendala {
  kelompok: string;
  judul: string;
  arah: ArahKendala;
  /** Poin persen harga pada horizon; null bila tidak dihitung. */
  kontribusiPct: number | null;
  kontribusiRp: number | null;
  /** Kekuatan bukti 0..1. */
  skor: number;
  sumberBukti: string[];
  ringkasan: string;
  bukti: Record<string, unknown>;
}

export interface TitikCrawler {
  tanggal: string;
  nilai: number;
  sumber: string | null;
}

export interface TitikLapangan {
  tanggal: string;
  nilai: number;
  /** Jumlah entri yang dirata-rata hari itu. */
  n: number | null;
}

export interface TitikJalur {
  horizonHari: number;
  tanggal: string;
  nilai: number;
  bawah: number | null;
  atas: number | null;
}

/** Kesegaran dan penjelasan satu proyeksi; semua kosong/null bila API belum mengirimnya. */
export interface KonteksProyeksi {
  cutoffData: string | null;
  tanggalDataTerakhir: string | null;
  umurDataHari: number | null;
  dataBasi: boolean;
  modelTerpilih: ModelTerpilih | null;
  seriCrawler: TitikCrawler[];
  seriLapangan: TitikLapangan[];
  jalurProyeksi: TitikJalur[];
  kartuKendala: KartuKendala[];
  peringatan: PeringatanProyeksi[];
  kabupatenTersedia: string[];
}

/** Proyeksi halaman /prediksi: `ProyeksiXai` ditambah wilayah, sumber, dan konteks (opsional agar mode Prod tetap cocok). */
export interface ProyeksiXaiLengkap extends ProyeksiXai {
  kabupatenKode?: string;
  kabupatenNama?: string;
  /** MODEL, SIKLUS_ML, atau DEMO. */
  sumber?: string;
  konteks?: KonteksProyeksi;
}

const angka = (v: unknown): number | null =>
  typeof v === "number" && Number.isFinite(v) ? v : null;
const teks = (v: unknown): string | null =>
  typeof v === "string" && v.trim() !== "" ? v : null;
const POLA_TANGGAL = /^\d{4}-\d{2}-\d{2}/;
const tanggal = (v: unknown): string | null =>
  typeof v === "string" && POLA_TANGGAL.test(v) ? v.slice(0, 10) : null;
const positif = (v: unknown): number | null => {
  const n = angka(v);
  return n !== null && n > 0 ? n : null;
};
const sebelum = (a: { tanggal: string }, b: { tanggal: string }) =>
  a.tanggal.localeCompare(b.tanggal);

const ARAH: readonly ArahKendala[] = ["NAIK", "TURUN", "NETRAL"];

function toArah(arah: unknown, kontribusi: number | null): ArahKendala {
  const a = typeof arah === "string" ? arah.toUpperCase() : "";
  if ((ARAH as readonly string[]).includes(a)) return a as ArahKendala;
  if (kontribusi === null || kontribusi === 0) return "NETRAL";
  return kontribusi > 0 ? "NAIK" : "TURUN";
}

export function toPeringatan(raw: unknown): PeringatanProyeksi[] {
  if (!Array.isArray(raw)) return [];
  const hasil: PeringatanProyeksi[] = [];
  for (const p of raw) {
    const kode = teks((p as PeringatanResponse | null)?.kode);
    const pesan = teks((p as PeringatanResponse | null)?.pesan);
    if (kode && !hasil.some((h) => h.kode === kode))
      hasil.push({ kode, pesan: pesan ?? kode });
  }
  return hasil;
}

export function toModelTerpilih(
  raw: ModelTerpilihResponse | null | undefined,
): ModelTerpilih | null {
  if (!raw || typeof raw !== "object") return null;
  const nama = teks(raw.nama) ?? teks(raw.family);
  if (!nama) return null;
  const crawler = angka(raw.proporsi_sumber?.crawler);
  const lapangan = angka(raw.proporsi_sumber?.lapangan);
  const bobot: Record<string, number> = {};
  for (const [k, v] of Object.entries(raw.bobot_ensemble ?? {})) {
    const n = angka(v);
    if (n !== null) bobot[k] = n;
  }
  return {
    nama,
    family: teks(raw.family),
    versi: teks(raw.versi),
    mapePct: angka(raw.mape_pct),
    maeIdr: angka(raw.mae_idr),
    rmseIdr: angka(raw.rmse_idr),
    r2: angka(raw.r2),
    horizonHari: angka(raw.horizon_hari),
    dilatihPada: teks(raw.dilatih_pada),
    cutoffData: tanggal(raw.cutoff_data),
    jumlahSampelCrawler: angka(raw.jumlah_sampel_crawler),
    jumlahSampelLapangan: angka(raw.jumlah_sampel_lapangan),
    bobotEnsemble: bobot,
    proporsiSumber:
      crawler === null && lapangan === null
        ? null
        : {
            crawler: Math.max(0, crawler ?? 0),
            lapangan: Math.max(0, lapangan ?? 0),
          },
    kandidat: (Array.isArray(raw.kandidat) ? raw.kandidat : [])
      .filter((k): k is KandidatModelResponse => !!k && typeof k === "object")
      .map((k) => ({
        family: teks(k.family) ?? teks(k.nama) ?? "–",
        nama: teks(k.nama) ?? teks(k.family) ?? "–",
        mapePct: angka(k.mape_pct),
        maeIdr: angka(k.mae_idr),
        rmseIdr: angka(k.rmse_idr),
        r2: angka(k.r2),
        nFold: angka(k.n_fold),
        menang: k.menang === true,
      })),
    metodeSeleksi: teks(raw.metode_seleksi),
    sumber: teks(raw.sumber),
  };
}

/** Kartu kendala yang aman ditampilkan, urut dari |kontribusi| terbesar (yang tanpa angka di belakang). */
export function toKartuKendala(raw: unknown): KartuKendala[] {
  if (!Array.isArray(raw)) return [];
  const besar = (k: KartuKendala) => {
    const v = k.kontribusiPct ?? k.kontribusiRp;
    return v === null ? -1 : Math.abs(v);
  };
  return raw
    .filter((k): k is KartuKendalaResponse => !!k && typeof k === "object")
    .map((k) => {
      const pct = angka(k.kontribusi_pct);
      const rp = angka(k.kontribusi_rp);
      const skor = angka(k.skor) ?? 0;
      return {
        kelompok: (teks(k.kelompok) ?? "LAINNYA").toUpperCase(),
        judul: teks(k.judul) ?? teks(k.kelompok) ?? "Faktor",
        arah: toArah(k.arah, pct ?? rp),
        kontribusiPct: pct,
        kontribusiRp: rp,
        skor: Math.min(1, Math.max(0, skor)),
        sumberBukti: (Array.isArray(k.sumber_bukti)
          ? k.sumber_bukti
          : []
        ).filter((b): b is string => typeof b === "string" && b.trim() !== ""),
        ringkasan: teks(k.ringkasan) ?? "",
        bukti:
          k.bukti && typeof k.bukti === "object" && !Array.isArray(k.bukti)
            ? k.bukti
            : {},
      };
    })
    .sort((a, b) => besar(b) - besar(a));
}

/**
 * Konteks proyeksi dari respons API. Titik tanpa tanggal sah atau dengan harga ≤ 0 dibuang; rentang terbalik
 * dilepas (bukan ditukar) agar pita tidak pernah menggambar interval yang salah.
 */
export function toKonteksProyeksi(
  r: KonteksResponse | null | undefined,
): KonteksProyeksi {
  const cutoffData = tanggal(r?.cutoff_data);
  const umur = angka(r?.umur_data_hari);
  const seriCrawler = (r?.seri_crawler ?? [])
    .flatMap((t) => {
      const tgl = tanggal(t?.tanggal);
      const nilai = positif(t?.nilai);
      return tgl && nilai !== null
        ? [{ tanggal: tgl, nilai, sumber: teks(t.sumber) }]
        : [];
    })
    .sort(sebelum);
  const seriLapangan = (r?.seri_lapangan ?? [])
    .flatMap((t) => {
      const tgl = tanggal(t?.tanggal);
      const nilai = positif(t?.nilai);
      return tgl && nilai !== null
        ? [{ tanggal: tgl, nilai, n: angka(t.n) }]
        : [];
    })
    .sort(sebelum);
  const jalurProyeksi = (r?.jalur_proyeksi ?? [])
    .flatMap((t) => {
      const tgl = tanggal(t?.tanggal);
      const nilai = positif(t?.nilai);
      if (!tgl || nilai === null || (cutoffData && tgl <= cutoffData))
        return [];
      const bawah = positif(t.bawah);
      const atas = positif(t.atas);
      const sah =
        bawah !== null && atas !== null && bawah <= nilai && nilai <= atas;
      return [
        {
          horizonHari: angka(t.horizon_hari) ?? 0,
          tanggal: tgl,
          nilai,
          bawah: sah ? bawah : null,
          atas: sah ? atas : null,
        },
      ];
    })
    .sort(sebelum);
  const terakhir =
    [
      tanggal(r?.tanggal_data_terakhir),
      cutoffData,
      seriCrawler.at(-1)?.tanggal,
      seriLapangan.at(-1)?.tanggal,
    ]
      .filter((t): t is string => !!t)
      .sort()
      .at(-1) ?? null;
  const peringatan = toPeringatan(r?.peringatan);
  return {
    cutoffData,
    tanggalDataTerakhir: terakhir,
    umurDataHari: umur === null ? null : Math.max(0, Math.round(umur)),
    dataBasi:
      r?.data_basi === true ||
      (umur !== null && umur > AMBANG_BASI_HARI) ||
      peringatan.some((p) => p.kode === "DATA_BASI"),
    modelTerpilih: toModelTerpilih(r?.model_terpilih),
    seriCrawler,
    seriLapangan,
    jalurProyeksi,
    kartuKendala: toKartuKendala(r?.kartu_kendala),
    peringatan,
    kabupatenTersedia: (Array.isArray(r?.kabupaten_tersedia)
      ? r.kabupaten_tersedia
      : []
    )
      .filter((k): k is string => typeof k === "string" && /^\d{4}$/.test(k))
      .sort(),
  };
}

/** True bila API mengirim setidaknya satu field konteks (API baru). */
export const adaKonteks = (r: KonteksResponse | null | undefined): boolean =>
  !!r &&
  (
    [
      "cutoff_data",
      "model_terpilih",
      "seri_crawler",
      "seri_lapangan",
      "jalur_proyeksi",
      "kartu_kendala",
      "peringatan",
      "kabupaten_tersedia",
    ] as const
  ).some((k) => r[k] !== undefined);

/** Model hasil pelatihan yang lebih tua dari ini dianggap usang. */
export const MODEL_USANG_HARI = 30;

/** True bila model sungguhan (bukan demo) sudah lebih dari MODEL_USANG_HARI sejak dilatih. */
export function modelUsang(
  b: Pick<BarisModel, "demo" | "dilatihPada">,
  sekarang: Date = new Date(),
): boolean {
  if (b.demo) return false;
  const umurHari =
    (sekarang.getTime() - new Date(b.dilatihPada).getTime()) / 86_400_000;
  return umurHari > MODEL_USANG_HARI;
}

const STATUS_MODEL: readonly BarisModel["status"][] = [
  "PRODUKSI",
  "KANDIDAT",
  "ARSIP",
];

export const isDemo = (sumber: string): boolean => sumber === "DEMO";

/** Rentang perubahan; null bila salah satu batas tidak diketahui. */
const rentangPct = (
  lo: number | null,
  hi: number | null,
): [number, number] | null => (lo === null || hi === null ? null : [lo, hi]);

export function toProyeksiXai(r: ProyeksiResponse): ProyeksiXaiLengkap {
  return {
    kabupatenKode: r.kabupaten_kode,
    kabupatenNama: r.kabupaten_nama,
    sumber: r.sumber,
    ...(adaKonteks(r) ? { konteks: toKonteksProyeksi(r) } : {}),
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
    ...(adaKonteks(r)
      ? (() => {
          const k = toKonteksProyeksi(r);
          return {
            cutoffData: k.cutoffData,
            umurDataHari: k.umurDataHari,
            dataBasi: k.dataBasi,
            kabupatenTersedia: k.kabupatenTersedia,
            peringatan: k.peringatan,
          };
        })()
      : {}),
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
    // Field asal hanya ada pada API baru; bentuk baris API lama tidak berubah.
    ...(r.asal_model !== undefined || r.label_sumber !== undefined
      ? {
          asalModel: teks(r.asal_model),
          labelSumber: teks(r.label_sumber),
          cycleId: teks(r.cycle_id),
          cutoffData: tanggal(r.cutoff_data),
        }
      : {}),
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
    efek: (r.efek ?? []).map((e) => ({
      faktor: e.faktor,
      efekPct: e.efek_pct,
      koefisien: e.koefisien,
      sumber: e.sumber,
    })),
    terbatas: r.terbatas,
    catatan: r.catatan,
    demo: isDemo(r.sumber_model),
  };
}
