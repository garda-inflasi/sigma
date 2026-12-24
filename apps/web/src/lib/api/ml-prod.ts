/**
 * Pemetaan payload `ml` (hasil training di PostgreSQL & Medallion pipeline) ke model UI ketika pengguna memilih mode `Prod (Real)`.
 * Menjamin tidak pernah melakukan fallback diam-diam ke data bertanda DEMO dari PostgreSQL.
 */

import type { RingkasanEksekutifResponse } from "./eksekutif";
import type { EwsAlertResponse } from "./ews";
import type { BarisModel, BarisProyeksi, ProyeksiResponse, ProyeksiXaiLengkap } from "./prediksi";
import { adaKonteks, isDemo, toKonteksProyeksi } from "./prediksi";
import type { SiklusAktif, SiklusAktifResponse } from "./siklus";
import { ApiError } from "./client";
import { toRingkasanEksekutif, tanggalLokal } from "./eksekutif";
import { toEwsAlert, toJenisEws } from "./ews";
import { toSiklusAktif } from "./siklus";
import { namaBaseline, toKelayakan } from "./ml";
import { perubahanPersen } from "@/lib/ml/forecast";
import { labelModelForecast, namaKomoditasMl } from "@/lib/ml/label";
import { KABUPATEN } from "@/lib/data/reference";
import type {
  EwsAlert,
  JenisEws,
  ProyeksiXai,
  RingkasanEksekutif,
  SumberAngka,
} from "@/lib/data/types";
import type { Severity, Siklus } from "@/lib/design/tokens";

export interface MetaMlResponse {
  tersedia: boolean;
  alasan?: string;
  sumber_data?: string;
  cycle_id?: string;
  cycle_timestamp?: string;
}

export interface SiklusMlResponse {
  cycle_id: string;
  cycle_timestamp: string;
  data_cutoff: string | null;
  status: string;
  target_inflasi: string | null;
  label_target: string | null;
}

export interface PenyumbangMlResponse {
  komoditas_kode: string;
  nama: string;
  andil: number | null;
}

export interface FaktorMlResponse {
  kelompok: string;
  label: string;
  kontribusi: number | null;
  arah: string;
  fitur: { nama: string; kontribusi: number | null }[];
}

export interface PenjelasanMlResponse {
  metode: string;
  faktor: FaktorMlResponse[];
  narasi: string;
}

export interface InflasiWilayahMlResponse {
  wilayah_kode: string;
  tingkat: string;
  periode: string | null;
  kelas: string;
  /** null pada dokumen lama; kelas/siklus hanya boleh dipakai sebagai prediksi bila kelayakan = LAYAK. */
  layak?: boolean | null;
  kelayakan?: string;
  probabilitas: number | null;
  skor_tekanan: number | null;
  siklus: string;
  target: string;
  label_target: string;
  bukan_inflasi_resmi: boolean;
  proyeksi: { yoy: number | null; mtm: number | null; ytd: number | null };
  aktual: {
    yoy: number | null;
    mtm: number | null;
    ytd: number | null;
    periode: string | null;
  };
  tekanan_harga?: {
    perubahan_pct: number;
    jendela_hari: number;
    sejak?: string | null;
    jumlah_komoditas: number;
    status: "defisit" | "waspada" | "normal" | "surplus";
  } | null;
  penyumbang: PenyumbangMlResponse[];
  penjelasan: PenjelasanMlResponse | null;
}

export interface TitikKurvaMlResponse {
  horizon: number;
  tanggal: string;
  p10: number | null;
  p50: number | null;
  p90: number | null;
  perubahan_p50_pct: number | null;
}

export interface ForecastMlResponse {
  komoditas_kode: string;
  kabupaten_kode: string;
  harga_terakhir: number | null;
  tanggal_terakhir: string | null;
  satuan: string;
  kurva: TitikKurvaMlResponse[];
  model: {
    nama: string;
    fallback: boolean;
    alasan: string | null;
    n_kandidat: number | null;
  };
  metrik: {
    mape: number | null;
    rmse: number | null;
    baseline: string | null;
    mape_baseline: number | null;
    mengalahkan_baseline: boolean | null;
    horizon: number[];
  };
}

export interface ForecastDetailMlResponse extends ForecastMlResponse {
  riwayat: { tanggal: string; nilai: number | null }[];
  penjelasan: PenjelasanMlResponse | null;
}

export interface SinyalEwsMlResponse {
  sinyal_kunci: string;
  severity: Severity;
  jenis: string;
  komoditas_kode: string | null;
  kabupaten_kode: string | null;
  nilai: number | null;
  ambang: number | null;
  metode: string | null;
  judul: string;
  pesan: string;
  aktif: boolean;
  menjadi_alert: boolean;
  alert: { id: string; kode: string | null; status: string } | null;
}

/** Satu baris `public.crawl_runs` seperti dikirim `/v1/ml/freshness`. */
export interface RunKesegaranMl {
  run_id: string;
  crawl_date: string;
  mulai: string;
  selesai: string | null;
  status: string;
  /** Selalu bilangan bulat; 0 untuk run yang tidak menyimpan data. */
  jumlah_baru: number;
  jumlah_diteruskan?: number;
  /** Tanggal data terbaru dalam Parquet run ini (null bila run tidak menyimpan data). */
  last_available_date: string | null;
  pesan?: string;
  pemicu?: string;
}

export interface SumberKesegaranMlResponse {
  sumber: string;
  dataset: string;
  kategori: "SEGAR" | "BASI" | "GAGAL" | "DILEWATI" | "BELUM_ADA_RUN_TERJADWAL";
  status: string | null;
  pesan: string;
  /** Tanggal data terakhir yang benar-benar tersimpan; tidak tertimpa run duplikat, dilewati, atau gagal. */
  last_available_date: string | null;
  /** Umur tanggal itu terhadap hari ini WIB; 0 untuk data prakiraan yang menjangkau masa depan. */
  umur_hari: number | null;
  /** Run jadwal/manual terbaru, apa pun statusnya. */
  run_terakhir: RunKesegaranMl | null;
  /** Run terbaru yang membawa data baru (FRESH dengan jumlah_baru > 0). */
  run_segar_terakhir?: RunKesegaranMl | null;
}

export interface LampiranMlResponse {
  tersedia: boolean;
  alasan?: string;
  data_utama: string;
  siklus?: SiklusMlResponse;
  inflasi?: MetaMlResponse & {
    target: string | null;
    label_target: string | null;
    bukan_inflasi_resmi: boolean;
    wilayah: InflasiWilayahMlResponse[];
  };
  forecast_ringkas?: MetaMlResponse & {
    kabupaten_kode: string | null;
    wilayah_tersedia: string[];
    items: ForecastMlResponse[];
  };
  forecast?: MetaMlResponse & {
    komoditas_kode: string;
    kabupaten_kode: string;
    wilayah_tersedia: string[];
    item: ForecastDetailMlResponse | null;
  };
  model?: MetaMlResponse & {
    status: string;
    target_inflasi: string | null;
    label_target: string | null;
    klasifikasi: {
      model: string | null;
      f1: number | null;
      roc_auc: number | null;
      brier: number | null;
      n_uji: number | null;
    } | null;
    regresi: {
      pemenang: Record<string, number>;
      mape_median: number | null;
      rmse_median: number | null;
      mape_baseline_median: number | null;
      n_seri: number | null;
      mengalahkan_baseline: number | null;
    } | null;
  };
  ews?: MetaMlResponse & {
    ringkasan: {
      aktif: number;
      kritis: number;
      siaga: number;
      waspada: number;
      info: number;
    };
    sinyal: SinyalEwsMlResponse[];
  };
  kesegaran?: MetaMlResponse & {
    dihitung_pada: string;
    ringkasan: {
      segar: number;
      basi: number;
      gagal: number;
      dilewati: number;
      belum_ada_run_terjadwal: number;
    };
    sumber: SumberKesegaranMlResponse[];
  };
  wilayah?: MetaMlResponse & {
    items: {
      wilayah_kode: string;
      tingkat: string;
      komoditas_forecast: string[];
      klaster?: {
        cluster_id: number;
        cluster_label: string;
        centroid_distance: number;
        volatility_score: number;
        climate_exposure_score: number;
        silhouette_score?: number | null;
      } | null;
    }[];
  };
  makro?: MetaMlResponse & {
    items: {
      domain: string;
      indikator: string;
      wilayah_kode: string | null;
      periode: string | null;
      nilai: number | null;
      satuan: string;
      perubahan: number | null;
      sumber: string;
      is_carried_forward: boolean;
      last_available_date: string | null;
    }[];
  };
}

const namaKabupaten = (kode: string | null | undefined): string =>
  (kode && KABUPATEN.find((k) => k.kode === kode)?.nama) ||
  (kode ? `Wilayah ${kode}` : "Provinsi Aceh");

/** Sinyal ini inflasi resmi BPS (bukan indeks harga pangan PIHPS). */
function inflasiResmi(w: Pick<InflasiWilayahMlResponse, "target" | "bukan_inflasi_resmi">): boolean {
  return w.target === "RESMI_BPS" && !w.bukan_inflasi_resmi;
}

/** Kelas/siklus klasifikasi hanya boleh dipakai sebagai prediksi bila LAYAK; dokumen lama tanpa `layak` = TIDAK_DIKETAHUI. */
function klasifikasiLayak(w: Pick<InflasiWilayahMlResponse, "kelayakan" | "layak">): boolean {
  return toKelayakan(w.kelayakan, w.layak) === "LAYAK";
}

function mapSiklus(raw?: string | null): Siklus {
  const s = (raw ?? "").toLowerCase();
  if (s === "tekanan" || s === "defisit") return "tekanan";
  if (s === "surplus") return "surplus";
  return "normal";
}

function mapJenisEws(raw: string): JenisEws {
  switch (raw) {
    case "LONJAKAN_HARGA":
    case "PROYEKSI_LONJAKAN":
    case "ANOMALI_HARGA":
    case "TEKANAN_INFLASI":
      return "LONJAKAN_HARGA";
    default:
      return toJenisEws(raw);
  }
}

export function ringkasanEksekutifKosong(): RingkasanEksekutif {
  return {
    demo: false,
    inflasi: null,
    neraca: null,
    fiskal: null,
    ews: { INFO: 0, WASPADA: 0, SIAGA: 0, KRITIS: 0 },
    intervensi: {
      normal: { aktif: 0, selesai: 0 },
      tekanan: { aktif: 0, selesai: 0 },
      surplus: { aktif: 0, selesai: 0 },
    },
    siklusDominan: "normal",
  };
}

export function toRingkasanEksekutifProd(
  pg: RingkasanEksekutifResponse,
  ml?: LampiranMlResponse,
): RingkasanEksekutif {
  const base = toRingkasanEksekutif({ ...pg, demo: false });

  // Saring keras sisa blok DEMO dari PostgreSQL jika ada.
  if (pg.inflasi?.sumber === "DEMO") base.inflasi = null;
  if (pg.neraca?.sumber === "DEMO") base.neraca = null;
  if (pg.fiskal?.sumber === "DEMO") base.fiskal = null;
  base.demo = false;

  if (ml?.tersedia && ml.inflasi?.tersedia && ml.inflasi.wilayah.length > 0) {
    const prov =
      ml.inflasi.wilayah.find((w) => w.wilayah_kode === "11") ??
      ml.inflasi.wilayah[0];
    const periode =
      prov.periode ?? prov.aktual.periode ?? ml.siklus?.cycle_timestamp;
    const yoy = prov.aktual.yoy ?? prov.proyeksi.yoy;
    // Kartu "inflasi" hanya untuk inflasi resmi BPS: indeks harga pangan (INDEKS_PANGAN) tidak pernah tampil sebagai
    // inflasi (docs/PIPELINE-DATA-ML.md §3), dan ditampilkan terpisah di panel tekanan harga.
    // Angka resmi dari basis data diutamakan: hanya itu yang punya riwayat 12 bulan dan andil inflasi yang benar.
    if (!base.inflasi && periode && yoy !== null && inflasiResmi(prov)) {
      const sumber: SumberAngka = prov.target === "RESMI_BPS" ? "BPS" : "BI";
      base.inflasi = {
        periode: tanggalLokal(periode),
        sumber,
        diimporPada: ml.siklus?.cycle_timestamp ?? tanggalLokal(periode),
        yoy,
        mtm: prov.aktual.mtm ?? prov.proyeksi.mtm ?? 0,
        ytd: prov.aktual.ytd ?? prov.proyeksi.ytd ?? 0,
        sasaran: { bawah: 1.5, atas: 3.5 },
        seri: [
          {
            bulan: tanggalLokal(periode).slice(5, 7),
            yoy,
          },
        ],
        // Andil di samping `tekanan_harga` adalah andil indeks harga pangan, bukan andil inflasi.
        penyumbang: (prov.tekanan_harga ? [] : prov.penyumbang).map((p) => ({
          nama: p.nama || namaKomoditasMl(p.komoditas_kode),
          andil: p.andil ?? 0,
        })),
      };
    }
    // Siklus dari klasifikasi hanya dipakai bila modelnya LAYAK; selain itu tetap siklus dari PostgreSQL.
    if (klasifikasiLayak(prov)) base.siklusDominan = mapSiklus(prov.siklus);
  }

  if (ml?.tersedia && ml.ews?.tersedia) {
    base.ews = {
      KRITIS: ml.ews.ringkasan.kritis,
      SIAGA: ml.ews.ringkasan.siaga,
      WASPADA: ml.ews.ringkasan.waspada,
      INFO: ml.ews.ringkasan.info,
    };
  } else if (pg.demo) {
    base.ews = { KRITIS: 0, SIAGA: 0, WASPADA: 0, INFO: 0 };
  }

  return base;
}

export function toSiklusAktifProd(
  pg: SiklusAktifResponse,
  ml?: LampiranMlResponse,
): SiklusAktif {
  const prov =
    ml?.tersedia && ml.inflasi?.tersedia
      ? (ml.inflasi.wilayah.find((w) => w.wilayah_kode === "11") ??
        ml.inflasi.wilayah[0])
      : undefined;
  // Siklus klasifikasi yang belum layak (TIDAK_LAYAK/TIDAK_DIKETAHUI) bukan prediksi: tema tetap dari PostgreSQL.
  if (ml && prov && klasifikasiLayak(prov)) {
    const siklus = mapSiklus(prov.siklus);
    return {
      siklus,
      sejak: (ml.siklus?.cycle_timestamp ?? pg.sejak).slice(0, 10),
      otomatis: true,
      alasan: {
        ringkasan: `Siklus ${siklus.toUpperCase()} dari model ML ml_predictions (${ml.siklus?.cycle_id ?? "aktif"}).`,
        pemicu: [],
        ditekan: [],
      },
    };
  }
  return toSiklusAktif(pg);
}

function titikTargetHorizon(
  kurva: TitikKurvaMlResponse[],
): TitikKurvaMlResponse | undefined {
  return (
    kurva.find((t) => t.horizon === 14) ??
    kurva.find((t) => t.horizon === 7) ??
    kurva[0]
  );
}

export function toBarisProyeksiProd(ml?: LampiranMlResponse): BarisProyeksi[] {
  if (!ml?.tersedia || !ml.forecast_ringkas?.tersedia) return [];
  return (ml.forecast_ringkas.items ?? []).map((item) => {
    const t = titikTargetHorizon(item.kurva);
    const kini = item.harga_terakhir;
    return {
      id: item.komoditas_kode,
      nama: namaKomoditasMl(item.komoditas_kode),
      kini: kini === null ? null : Math.round(kini),
      tanggalHarga: item.tanggal_terakhir,
      proyeksi: t?.p50 == null ? null : Math.round(t.p50),
      pct: t?.perubahan_p50_pct ?? perubahanPersen(t?.p50, kini),
      lo: perubahanPersen(t?.p10, kini),
      hi: perubahanPersen(t?.p90, kini),
      mape: item.metrik.mape,
      demo: false,
    };
  });
}

/**
 * Mode Prod hanya memakai lampiran ML. Konteks kesegaran (cutoff, seri crawler/lapangan, kartu kendala, model terpilih)
 * ikut dibawa dari `data` bila detail itu berasal dari siklus ML sungguhan, bukan DEMO.
 */
export function toProyeksiXaiProd(
  komoditasKode: string,
  ml?: LampiranMlResponse,
  data?: ProyeksiResponse | null,
): ProyeksiXaiLengkap {
  const xai = toProyeksiXaiLampiran(komoditasKode, ml);
  if (!data || isDemo(data.sumber) || !adaKonteks(data)) return xai;
  return {
    ...xai,
    kabupatenKode: data.kabupaten_kode,
    kabupatenNama: data.kabupaten_nama,
    sumber: data.sumber,
    konteks: toKonteksProyeksi(data),
  };
}

function toProyeksiXaiLampiran(
  komoditasKode: string,
  ml?: LampiranMlResponse,
): ProyeksiXai {
  if (!ml?.tersedia || !ml.forecast?.tersedia || !ml.forecast.item) {
    throw new ApiError(
      404,
      `Belum ada hasil training ML untuk ${namaKomoditasMl(komoditasKode)}.`,
    );
  }
  const f = ml.forecast.item;
  const target = titikTargetHorizon(f.kurva);
  const hargaKini = f.harga_terakhir;
  const pct = target?.perubahan_p50_pct ?? perubahanPersen(target?.p50, hargaKini);
  const bawahPct = perubahanPersen(target?.p10, hargaKini);
  const atasPct = perubahanPersen(target?.p90, hargaKini);

  const seriHist = (f.riwayat ?? []).map((r) => ({
    tanggal: r.tanggal,
    aktual: r.nilai ?? undefined,
  }));
  const seriKurva = f.kurva.map((t) => ({
    tanggal: t.tanggal,
    proyeksi: t.p50 ?? undefined,
    rentang:
      t.p10 !== null && t.p90 !== null
        ? ([t.p10, t.p90] as [number, number])
        : undefined,
  }));

  const faktor = (f.penjelasan?.faktor ?? []).map((fk) => ({
    nama: fk.label || fk.kelompok,
    kontribusi: fk.kontribusi ?? 0,
    detail: (fk.fitur ?? [])
      .slice(0, 3)
      .map((ft) => ft.nama)
      .join(", "),
  }));

  return {
    komoditasKode: f.komoditas_kode,
    nama: namaKomoditasMl(f.komoditas_kode),
    horizonHari: target?.horizon ?? 14,
    perubahanPct: pct,
    interval: bawahPct === null || atasPct === null ? null : [bawahPct, atasPct],
    hargaKini,
    seri: [...seriHist, ...seriKurva],
    faktor,
    narasi:
      f.penjelasan?.narasi ||
      (pct === null
        ? "Harga terakhir komoditas ini belum tercatat, jadi perubahannya belum dapat dihitung."
        : `Model ${f.model.nama} memproyeksikan perubahan ${pct.toFixed(1)}% dalam ${target?.horizon ?? 14} hari.`),
    model: {
      // Baseline ditulis jujur: "Persistensi (belum ada model yang mengalahkan baseline)".
      nama: labelModelForecast({ nama: f.model.nama, adalahBaseline: namaBaseline(f.model.nama) }),
      versi: ml.siklus?.cycle_id ?? "ml_predictions",
      mape: f.metrik.mape,
      dilatih: ml.siklus?.cycle_timestamp ?? f.tanggal_terakhir ?? "",
    },
    rekomendasi: [],
    demo: false,
  };
}

export function toBarisModelProd(ml?: LampiranMlResponse): BarisModel[] {
  if (!ml?.tersedia || !ml.model?.tersedia) return [];
  const rows: BarisModel[] = [];
  const dilatih = ml.siklus?.cycle_timestamp ?? "";
  const cycleId = ml.siklus?.cycle_id ?? "ml_predictions";

  if (ml.forecast_ringkas?.tersedia) {
    for (const f of ml.forecast_ringkas.items) {
      rows.push({
        id: `${cycleId}:${f.komoditas_kode}:${f.kabupaten_kode}`,
        kode: `${f.komoditas_kode}-${cycleId}`,
        komoditasKode: f.komoditas_kode,
        komoditas: namaKomoditasMl(f.komoditas_kode),
        versi: `${f.model.nama} (${cycleId})`,
        mape: f.metrik.mape,
        drift: null,
        status: "PRODUKSI",
        dilatihPada: dilatih,
        catatan: f.model.alasan ?? `Wilayah ${namaKabupaten(f.kabupaten_kode)}`,
        baselineMape: f.metrik.mape_baseline,
        mapeRealisasi: null,
        nEvaluasi: 0,
        demo: false,
        terbitan: true,
      });
    }
  }
  return rows;
}

export function toEwsListProd(
  pgRows: EwsAlertResponse[],
  ml?: LampiranMlResponse,
): EwsAlert[] {
  const nyataPg = pgRows
    .filter((r) => r.sumber.toUpperCase() !== "DEMO")
    .map(toEwsAlert);

  if (!ml?.tersedia || !ml.ews?.tersedia) return nyataPg;

  const adaIds = new Set(nyataPg.map((a) => a.id));
  const sinyalMl: EwsAlert[] = ml.ews.sinyal
    // INFO (termasuk sumber yang sengaja dilewati) tidak pernah menjadi alert (§5.4): tidak ditampilkan sebagai alert.
    .filter((s) => s.menjadi_alert !== false)
    .filter((s) => !(s.alert && adaIds.has(s.alert.id)))
    .map((s) => ({
      id: s.alert?.id ?? s.sinyal_kunci,
      kode: s.alert?.kode ?? s.sinyal_kunci,
      severity: s.severity,
      jenis: mapJenisEws(s.jenis),
      judul: s.judul,
      komoditasKode: s.komoditas_kode ?? undefined,
      komoditasNama: s.komoditas_kode
        ? namaKomoditasMl(s.komoditas_kode)
        : undefined,
      kabupatenKode: s.kabupaten_kode ?? "11",
      wilayah: namaKabupaten(s.kabupaten_kode),
      nilai: s.nilai ?? 0,
      satuanNilai: "%",
      pesan: s.pesan,
      waktu: ml.siklus?.cycle_timestamp ?? new Date().toISOString(),
      status: (s.alert?.status as EwsAlert["status"]) ?? "BARU",
      skorDampak:
        s.severity === "KRITIS" ? 95 : s.severity === "SIAGA" ? 75 : 50,
      sumber: "ML_DATASAFE",
    }));

  return [...nyataPg, ...sinyalMl];
}
