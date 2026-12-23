/**
 * Label, skala warna, dan penggabungan data untuk analisis tetangga & pemerataan inflasi (ringkasan eksekutif dan
 * lapisan Pemerataan di /peta). Semua fungsi murni agar mudah diuji.
 */

import type {
  AliranPemerataan,
  AnalisisPemerataan,
  DaerahEksekutif,
  JenisLangkahPemerataan,
  KategoriSpasial,
  LangkahPemerataan,
  RingkasanEksekutif,
  StatusNeracaDaerah,
  TetanggaPemerataan,
  WilayahPemerataan,
} from "@/lib/data/types";
import { komoditasByKode } from "@/lib/data/reference";
import type { PrediksiWilayahMl } from "@/lib/api/ml";
import type { Tone } from "@/lib/design/tokens";
import {
  META_PREDIKSI,
  type MarkerWilayah,
  type StatusWilayah,
} from "./aceh";

export const META_NERACA: Record<
  StatusNeracaDaerah,
  { label: string; tone: Tone; warna: string; arti: string }
> = {
  SURPLUS: {
    label: "Surplus",
    tone: "surplus",
    warna: "#2563eb",
    arti: "Pasokan melebihi kebutuhan; dapat memasok tetangga.",
  },
  SEIMBANG: {
    label: "Seimbang",
    tone: "netral",
    warna: "#94a3b8",
    arti: "Pasokan kira-kira sama dengan kebutuhan.",
  },
  DEFISIT: {
    label: "Defisit",
    tone: "defisit",
    warna: "#dc2626",
    arti: "Pasokan kurang dari kebutuhan; perlu kiriman dari luar.",
  },
  TANPA_DATA: {
    label: "Neraca belum ada",
    tone: "netral",
    warna: "#cbd5e1",
    arti: "Neraca pasokan belum diisi, jadi surplus atau defisitnya tidak diketahui.",
  },
};

export const META_KATEGORI: Record<
  KategoriSpasial,
  { label: string; tone: Tone; arti: string; urutan: number }
> = {
  EPICENTER: {
    label: "Episentrum",
    tone: "defisit",
    arti: "Tekanan tinggi dan tetangganya juga tinggi: pusat rambatan inflasi.",
    urutan: 0,
  },
  TERDAMPAK_RAMBATAN: {
    label: "Terdampak rambatan",
    tone: "waspada",
    arti: "Tekanan naik karena tetangga yang tertekan.",
    urutan: 1,
  },
  PENYANGGA_SURPLUS: {
    label: "Penyangga surplus",
    tone: "surplus",
    arti: "Surplus dan tekanan rendah: sumber pasokan untuk tetangga.",
    urutan: 2,
  },
  NETRAL: {
    label: "Netral",
    tone: "netral",
    arti: "Tidak ada pola rambatan yang menonjol.",
    urutan: 3,
  },
};

export const URUTAN_KATEGORI = (
  Object.keys(META_KATEGORI) as KategoriSpasial[]
).sort((a, b) => META_KATEGORI[a].urutan - META_KATEGORI[b].urutan);

export const META_LANGKAH: Record<
  JenisLangkahPemerataan,
  { label: string; tone: Tone }
> = {
  REDISTRIBUSI: { label: "Redistribusi antardaerah", tone: "data" },
  COLD_STORAGE: { label: "Pelepasan stok cold storage", tone: "surplus" },
  OPERASI_PASAR: { label: "Operasi pasar murah", tone: "waspada" },
  SUBSIDI_ONGKOS: { label: "Subsidi ongkos angkut", tone: "normal" },
  MITIGASI: { label: "Mitigasi pasokan", tone: "netral" },
};

export const LABEL_METODE = {
  BPS_RESMI: "Inflasi resmi BPS",
  PROKSI_HARGA_PANGAN: "Proksi harga pangan (bukan angka resmi)",
} as const;

/** Peran tetangga bagi daerah yang sedang dilihat. */
export function peranTetangga(status: StatusNeracaDaerah): {
  label: string;
  tone: Tone;
} {
  if (status === "SURPLUS")
    return { label: "Pemasok potensial", tone: "surplus" };
  if (status === "DEFISIT")
    return { label: "Sama-sama defisit", tone: "defisit" };
  if (status === "TANPA_DATA")
    return { label: "Neraca belum ada", tone: "netral" };
  return { label: "Seimbang", tone: "netral" };
}

// ── Skala warna ──────────────────────────────────────────────────────

export interface LangkahSkala {
  /** Batas bawah (inklusif); langkah pertama berlaku untuk semua nilai di bawah langkah kedua. */
  dari: number;
  warna: string;
  label: string;
}

export const WARNA_TANPA_DATA = "#cbd5e1";

/** Inflasi m-t-m (%): biru deflasi → hijau stabil → kuning/oranye naik → merah tekanan tinggi. */
export const SKALA_INFLASI: LangkahSkala[] = [
  { dari: -Infinity, warna: "#60a5fa", label: "Deflasi (< −0,25%)" },
  { dari: -0.25, warna: "#34d399", label: "Stabil (±0,25%)" },
  { dari: 0.25, warna: "#fbbf24", label: "Naik (0,25–0,6%)" },
  { dari: 0.6, warna: "#f97316", label: "Naik tajam (0,6–1%)" },
  { dari: 1, warna: "#ef4444", label: "Tekanan tinggi (≥ 1%)" },
];

/** Skor risiko 0..100. */
export const SKALA_RISIKO: LangkahSkala[] = [
  { dari: -Infinity, warna: "#34d399", label: "Rendah (< 25)" },
  { dari: 25, warna: "#fbbf24", label: "Sedang (25–50)" },
  { dari: 50, warna: "#f97316", label: "Tinggi (50–75)" },
  { dari: 75, warna: "#ef4444", label: "Sangat tinggi (≥ 75)" },
];

export function warnaSkala(
  skala: LangkahSkala[],
  nilai: number | null | undefined,
): string {
  if (nilai === null || nilai === undefined || !Number.isFinite(nilai))
    return WARNA_TANPA_DATA;
  let warna = skala[0].warna;
  for (const l of skala) if (nilai >= l.dari) warna = l.warna;
  return warna;
}

export type ModeWarna = "prediksi" | "inflasi" | "risiko";

/** Prediksi model per kode kab/kota untuk satu horizon. */
export type PrediksiDaerah = ReadonlyMap<string, PrediksiWilayahMl>;

export const warnaDaerah = (
  d: DaerahEksekutif,
  mode: ModeWarna,
  prediksi?: PrediksiDaerah,
) =>
  mode === "prediksi"
    ? META_PREDIKSI[prediksi?.get(d.kode)?.status ?? "tanpa_data"].warna
    : mode === "inflasi"
      ? warnaSkala(SKALA_INFLASI, d.inflasiMtmPct)
      : warnaSkala(SKALA_RISIKO, d.skorRisiko);

/** Legenda untuk satu cara mewarnai. */
export const skalaMode = (mode: ModeWarna) =>
  mode === "prediksi"
    ? STATUS_PREDIKSI.map((s) => META_PREDIKSI[s])
    : mode === "inflasi"
      ? SKALA_INFLASI
      : SKALA_RISIKO;

const STATUS_PREDIKSI: StatusWilayah[] = [
  "surplus",
  "normal",
  "waspada",
  "defisit",
  "tanpa_data",
];

/** Daerah yang diberi denyut: skor risiko sangat tinggi atau inflasi m-t-m ≥ 1%. */
export const tekananTinggi = (
  d: Pick<DaerahEksekutif, "skorRisiko" | "inflasiMtmPct">,
) => d.skorRisiko >= 75 || (d.inflasiMtmPct ?? 0) >= 1;

// ── Format ───────────────────────────────────────────────────────────

const desimal = (n: number, digit: number) =>
  Math.abs(n).toLocaleString("id-ID", {
    minimumFractionDigits: digit,
    maximumFractionDigits: digit,
  });

/** Penurunan (angka positif) ditulis bertanda minus, mis. 0,184 → "−0,18 pp"; kenaikan bertanda plus. */
export function formatPenurunan(
  nilai: number,
  satuan: string,
  digit = 2,
): string {
  const tanda = nilai > 0 ? "−" : nilai < 0 ? "+" : "";
  return `${tanda}${desimal(nilai, digit)} ${satuan}`.trim();
}

export const formatPp = (pp: number, digit = 2) =>
  formatPenurunan(pp, "pp", digit);
export const formatBps = (bps: number, digit = 2) =>
  formatPenurunan(bps, "bps", digit);

/** Persentase bertanda, mis. "+0,88%" atau "−0,18%"; "–" bila tidak ada. */
export function formatPersenBertanda(
  n: number | null | undefined,
  digit = 2,
): string {
  if (n === null || n === undefined || !Number.isFinite(n)) return "–";
  return `${n > 0 ? "+" : n < 0 ? "−" : ""}${desimal(n, digit)}%`;
}

export function formatTonNeraca(ton: number): string {
  const nilai = Math.abs(ton).toLocaleString("id-ID", {
    maximumFractionDigits: 1,
  });
  if (ton > 0) return `surplus ${nilai} ton`;
  if (ton < 0) return `defisit ${nilai} ton`;
  return "seimbang";
}

/** Neraca satu daerah dalam kata; tanpa neraca tidak pernah disebut seimbang. */
export const teksNeraca = (
  d: Pick<DaerahEksekutif, "statusNeraca" | "surplusDefisitTon">,
) =>
  d.statusNeraca === "TANPA_DATA"
    ? "neraca belum ada"
    : formatTonNeraca(d.surplusDefisitTon);

/** Perubahan harga terbesar yang diprediksi, mis. "+23,1% cabai merah keriting". */
function teksPrediksi(p: PrediksiWilayahMl | undefined): string {
  if (!p) return "belum ada prediksi";
  return p.komoditas
    ? `${formatPersenBertanda(p.perubahanPct, 1)} ${p.komoditas.toLowerCase()}`
    : "harga diperkirakan tetap";
}

export const labelDaerah = (d: DaerahEksekutif, prediksi?: PrediksiDaerah) =>
  `${d.nama}: ${prediksi ? `prediksi ${teksPrediksi(prediksi.get(d.kode))}, ` : ""}inflasi m-t-m ${formatPersenBertanda(d.inflasiMtmPct)}, ${teksNeraca(d)}, skor risiko ${d.skorRisiko}`;

/** Penanda peta Daerah: warna mengikuti mode, cincin dari status neraca, denyut dari tekanan tinggi. */
export function markerDaerah(
  daerah: DaerahEksekutif[],
  mode: ModeWarna,
  prediksi?: PrediksiDaerah,
): MarkerWilayah[] {
  const maksTon = Math.max(1, ...daerah.map((d) => Math.abs(d.surplusDefisitTon)));
  return daerah.map((d) => {
    const p = prediksi?.get(d.kode);
    const status: StatusWilayah =
      mode === "prediksi" ? (p?.status ?? "tanpa_data") : "normal";
    const warna = warnaDaerah(d, mode, prediksi);
    const nilai =
      mode === "prediksi"
        ? formatPersenBertanda(p?.perubahanPct, 1)
        : mode === "inflasi"
          ? formatPersenBertanda(d.inflasiMtmPct)
          : `${d.skorRisiko}/100`;
    return {
      kode: d.kode,
      nama: d.nama,
      lat: d.lat,
      lng: d.lng,
      delta: p?.perubahanPct ?? 0,
      komoditas:
        mode === "prediksi"
          ? (p?.komoditas ?? "")
          : d.komoditasPemicu.join(", "),
      status,
      punyaPasar: true,
      tampilan: {
        warna,
        label:
          skalaMode(mode).find((s) => s.warna === warna)?.label ??
          "Belum ada data",
        nilai,
        aria: labelDaerah(d, prediksi),
        denyut: tekananTinggi(d),
        cincin:
          d.statusNeraca === "SURPLUS" || d.statusNeraca === "DEFISIT"
            ? {
                warna: META_NERACA[d.statusNeraca].warna,
                jari: Math.round(
                  10 + 9 * Math.sqrt(Math.abs(d.surplusDefisitTon) / maksTon),
                ),
                putus: d.statusNeraca === "DEFISIT" ? "4 3" : undefined,
              }
            : undefined,
      },
    };
  });
}

// ── Penggabungan data per daerah ─────────────────────────────────────

export interface DetailDaerah {
  daerah: DaerahEksekutif;
  /** Data analisis tetangga untuk daerah ini (butuh izin `spasial.lihat`). */
  wilayah?: WilayahPemerataan;
  tetangga: TetanggaPemerataan[];
  masuk: AliranPemerataan[];
  keluar: AliranPemerataan[];
  langkah: LangkahPemerataan[];
  /** Aksi dari daftar prioritas bila paket lengkap tidak tersedia. */
  aksiPrioritas?: string;
  penurunanInflasiPp: number | null;
  penurunanHargaPct: number | null;
}

/** Semua aliran yang diketahui: hasil analisis lengkap, atau lima teratas dari ringkasan eksekutif. */
export function aliranTersedia(
  ringkasan: Pick<RingkasanEksekutif, "pemerataanRingkas"> | undefined,
  analisis: AnalisisPemerataan | undefined,
): AliranPemerataan[] {
  if (analisis && analisis.aliran.length > 0) return analisis.aliran;
  return ringkasan?.pemerataanRingkas?.aliranTeratas ?? [];
}

export function detailDaerah(
  kode: string,
  ringkasan:
    | Pick<
        RingkasanEksekutif,
        "daerah" | "prioritas" | "dampakAgregat" | "pemerataanRingkas"
      >
    | undefined,
  analisis: AnalisisPemerataan | undefined,
): DetailDaerah | null {
  const daerah = ringkasan?.daerah?.find((d) => d.kode === kode);
  if (!daerah) return null;
  const wilayah = analisis?.wilayah.find((w) => w.kode === kode);
  const aliran = aliranTersedia(ringkasan, analisis);
  const paket = analisis?.paket.find((p) => p.kabupatenKode === kode);
  const dampakKab =
    ringkasan?.dampakAgregat?.penurunanInflasiKabPp.find((d) => d.kode === kode)
      ?.pp ??
    analisis?.dampak.perKabupaten.find((d) => d.kode === kode)
      ?.penurunanInflasiPp ??
    paket?.estimasi.penurunanInflasiKabPp ??
    null;
  return {
    daerah,
    wilayah,
    tetangga: [...(wilayah?.tetangga ?? [])].sort((a, b) => b.bobot - a.bobot),
    masuk: aliran.filter((a) => a.tujuanKode === kode),
    keluar: aliran.filter((a) => a.asalKode === kode),
    langkah: paket?.langkah ?? [],
    aksiPrioritas:
      ringkasan?.prioritas?.find((p) => p.kabupatenKode === kode)
        ?.aksiRekomendasi || undefined,
    penurunanInflasiPp: dampakKab,
    penurunanHargaPct: paket ? paket.estimasi.penurunanHargaPct : null,
  };
}

/** Kab/kota per kategori spasial: dari analisis bila ada, jika tidak dari `daerah` ringkasan eksekutif. */
export function kelompokKategori(
  daerah: DaerahEksekutif[] | undefined,
  analisis: AnalisisPemerataan | undefined,
): Record<KategoriSpasial, { kode: string; nama: string }[]> {
  const hasil: Record<KategoriSpasial, { kode: string; nama: string }[]> = {
    EPICENTER: [],
    TERDAMPAK_RAMBATAN: [],
    PENYANGGA_SURPLUS: [],
    NETRAL: [],
  };
  const sumber =
    analisis && analisis.wilayah.length > 0
      ? analisis.wilayah.map((w) => ({
          kode: w.kode,
          nama: w.nama,
          kategori: w.kategori,
        }))
      : (daerah ?? []).map((d) => ({
          kode: d.kode,
          nama: d.nama,
          kategori: d.kategoriSpasial,
        }));
  for (const s of sumber)
    hasil[s.kategori].push({ kode: s.kode, nama: s.nama });
  return hasil;
}

/** Status pin/poligon /peta dari analisis pemerataan: defisit, tekanan tinggi tanpa defisit = waspada, surplus. */
export function statusPetaPemerataan(
  w: Pick<WilayahPemerataan, "statusNeraca" | "tekananPct">,
): StatusWilayah {
  if (w.statusNeraca === "DEFISIT") return "defisit";
  if (w.statusNeraca === "SURPLUS") return "surplus";
  return w.tekananPct >= 0.6 ? "waspada" : "normal";
}

export function markerDariPemerataan(
  wilayah: WilayahPemerataan[],
): MarkerWilayah[] {
  return wilayah.map((w) => ({
    kode: w.kode,
    nama: w.nama,
    lat: w.lat,
    lng: w.lng,
    delta: w.tekananPct,
    komoditas:
      w.komoditasPemicu.map((k) => komoditasByKode[k]?.nama ?? k).join(", ") ||
      META_KATEGORI[w.kategori].label,
    status: statusPetaPemerataan(w),
    punyaPasar: true,
  }));
}
