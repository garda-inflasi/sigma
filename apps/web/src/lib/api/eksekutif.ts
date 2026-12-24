/**
 * Pemetaan ringkasan eksekutif dari representasi API Go (snake_case) ke model UI.
 * Endpoint: GET /v1/dashboard/eksekutif.
 */

import type {
  ApbdRingkas,
  DaerahEksekutif,
  PerkiraanBeras,
  PrioritasDaerah,
  RingkasanEksekutif,
  SumberAngka,
} from "@/lib/data/types";
import type { Severity, Siklus } from "@/lib/design/tokens";
import { formatTanggal } from "@/lib/format";
import {
  toAliranPemerataan,
  toKategoriSpasial,
  toStatusNeraca,
  type AliranResponse,
} from "./pemerataan";

/** Satu daerah prioritas dewan pengarah (field baru, opsional pada API lama). */
export interface PrioritasResponse {
  prioritas: number;
  kabupaten_kode: string;
  kabupaten_nama: string;
  komoditas_kode: string;
  komoditas_nama: string;
  tekanan_inflasi_pct: number;
  status_neraca: string;
  penyebab_utama: string;
  aksi_rekomendasi: string;
  target_penurunan_inflasi_pct: number | null;
  estimasi_biaya_intervensi: number | null;
}

/** Kondisi satu kab/kota untuk peta 23 kab/kota. */
export interface DaerahResponse {
  kabupaten_kode: string;
  kabupaten_nama: string;
  lat: number;
  lng: number;
  inflasi_mtm_pct: number | null;
  inflasi_yoy_pct?: number | null;
  andil_provinsi_pct?: number | null;
  status_neraca: string;
  surplus_defisit_ton: number;
  komoditas_pemicu?: string[];
  penyebab_ringkas?: string[];
  skor_risiko: number;
  kategori_spasial: string;
  metode: string;
}

export interface DampakAgregatResponse {
  penurunan_inflasi_kab_pp?: { kode: string; pp: number }[];
  penurunan_inflasi_provinsi_pp: number;
  andil_nasional_bps: number;
  asumsi?: string[];
}

export interface PemerataanRingkasResponse {
  aliran_teratas?: AliranResponse[];
  total_volume_ton: number;
  total_biaya_rp: number;
  /** false = tidak ada neraca pasokan; API lama tidak mengirimnya. */
  neraca_tersedia?: boolean;
}

export interface PerkiraanEksekutifResponse {
  beras?: {
    tahun: number;
    produksi_gkg_ton: number;
    produksi_beras_ton: number;
    konsumsi_kg_per_kapita_minggu: number;
    penduduk: number;
    tahun_penduduk: number;
    konsumsi_rumah_tangga_ton: number;
    rasio: number;
    faktor_beras: number;
  } | null;
  apbd?: {
    tahun: number;
    ruang_fiskal_pct: number | null;
    serapan_belanja_pct: number | null;
    serapan_sejak: string | null;
    per_kabupaten: {
      kode: string;
      nama: string;
      ruang_fiskal_pct: number | null;
      serapan_belanja_pct: number | null;
    }[];
  } | null;
}

/** Field ringkasan dewan pengarah; semuanya aditif dan boleh tidak dikirim. */
export interface TambahanEksekutifResponse {
  prioritas?: PrioritasResponse[] | null;
  daerah?: DaerahResponse[] | null;
  dampak_agregat?: DampakAgregatResponse | null;
  pemerataan_ringkas?: PemerataanRingkasResponse | null;
}

export interface RingkasanEksekutifResponse extends TambahanEksekutifResponse {
  demo: boolean;
  inflasi: {
    periode: string;
    sumber: string;
    diimpor_pada: string;
    turunan?: boolean;
    ihk: number;
    yoy: number;
    mtm: number;
    ytd: number;
    sasaran: { tahun: number; bawah: number; atas: number };
    seri: { periode: string; yoy: number }[];
    penyumbang: { kode: string; nama: string; andil: number }[];
  } | null;
  neraca: {
    periode: string;
    sumber: string;
    items: {
      komoditas_kode: string;
      nama: string;
      produksi_ton: number;
      konsumsi_ton: number;
      stok_ton: number | null;
    }[];
  } | null;
  fiskal: {
    sumber: string;
    per_tanggal: string;
    pagu: number;
    realisasi: number;
    skor: number;
    status: string;
    instrumen: { nama: string; pagu: number; realisasi: number }[];
  } | null;
  ews: Record<string, number>;
  intervensi: Record<string, { aktif: number; selesai: number }>;
  siklus_dominan: string;
  perkiraan?: PerkiraanEksekutifResponse | null;
}

const SUMBER = ["BPS", "BI", "DJPB", "BAPANAS", "DINAS", "BPKA", "DEMO"] as const;

/** Nama tampil asal angka resmi; dipakai panel eksekutif dan halaman impor data resmi. */
export const LABEL_SUMBER_ANGKA: Record<SumberAngka, string> = {
  BPS: "BPS",
  BI: "BI",
  DJPB: "Kanwil DJPb",
  BAPANAS: "BAPANAS",
  DINAS: "Dinas Pangan / Distanbun Aceh",
  BPKA: "BPKA Aceh",
  PERKIRAAN: "Perkiraan",
  DEMO: "Data demo",
};

/** Nama tampil satu sumber; kode yang tidak dikenal ditampilkan apa adanya. */
export function labelSumberAngka(sumber: string): string {
  return LABEL_SUMBER_ANGKA[sumber as SumberAngka] ?? sumber;
}
const FISKAL = ["MEMADAI", "TERBATAS", "KRITIS"] as const;
type StatusFiskal = "MEMADAI" | "TERBATAS" | "KRITIS";
const SIKLUS: readonly Siklus[] = ["normal", "tekanan", "surplus"];
const SEVERITY: readonly Severity[] = ["INFO", "WASPADA", "SIAGA", "KRITIS"];

/** Tanggal "YYYY-MM-DD" dari API → ISO lokal siang hari, agar bulan/tanggal tidak bergeser oleh zona waktu. */
export function tanggalLokal(tanggal: string): string {
  return `${tanggal.slice(0, 10)}T12:00:00`;
}

/** Sumber tak dikenal diperlakukan sebagai DEMO: lebih baik berlabel demo daripada tampak resmi. */
function toSumber(sumber: string): SumberAngka {
  return (SUMBER as readonly string[]).includes(sumber)
    ? (sumber as SumberAngka)
    : "DEMO";
}

const angka = (v: unknown, cadangan = 0): number =>
  typeof v === "number" && Number.isFinite(v) ? v : cadangan;
const angkaAtauNull = (v: unknown): number | null =>
  typeof v === "number" && Number.isFinite(v) ? v : null;
const teks = (v: unknown): string => (typeof v === "string" ? v : "");
const daftarTeks = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];

function toPrioritas(
  p: PrioritasResponse,
  adaNeraca: boolean,
): PrioritasDaerah {
  return {
    prioritas: angka(p.prioritas),
    kabupatenKode: teks(p.kabupaten_kode),
    kabupatenNama: teks(p.kabupaten_nama) || teks(p.kabupaten_kode),
    komoditasKode: teks(p.komoditas_kode),
    komoditasNama: teks(p.komoditas_nama) || teks(p.komoditas_kode),
    tekananInflasiPct: angka(p.tekanan_inflasi_pct),
    statusNeraca: toStatusNeraca(p.status_neraca, adaNeraca),
    penyebabUtama: teks(p.penyebab_utama),
    aksiRekomendasi: teks(p.aksi_rekomendasi),
    targetPenurunanInflasiPct: angkaAtauNull(p.target_penurunan_inflasi_pct),
    estimasiBiayaIntervensi: angkaAtauNull(p.estimasi_biaya_intervensi),
  };
}

function toDaerah(d: DaerahResponse, adaNeraca: boolean): DaerahEksekutif {
  return {
    kode: teks(d.kabupaten_kode),
    nama: teks(d.kabupaten_nama) || teks(d.kabupaten_kode),
    lat: angka(d.lat),
    lng: angka(d.lng),
    inflasiMtmPct: angkaAtauNull(d.inflasi_mtm_pct),
    inflasiYoyPct: angkaAtauNull(d.inflasi_yoy_pct),
    andilProvinsiPct: angkaAtauNull(d.andil_provinsi_pct),
    statusNeraca: toStatusNeraca(d.status_neraca, adaNeraca),
    surplusDefisitTon: angka(d.surplus_defisit_ton),
    komoditasPemicu: daftarTeks(d.komoditas_pemicu),
    penyebabRingkas: daftarTeks(d.penyebab_ringkas),
    skorRisiko: Math.min(100, Math.max(0, angka(d.skor_risiko))),
    kategoriSpasial: toKategoriSpasial(d.kategori_spasial),
    // Metode tak dikenal tidak boleh tampil sebagai angka resmi BPS.
    metode: d.metode === "BPS_RESMI" ? "BPS_RESMI" : "PROKSI_HARGA_PANGAN",
  };
}

/**
 * Field ringkasan dewan pengarah (prioritas, 23 daerah, dampak agregat, aliran teratas). Field yang tidak dikirim API
 * tidak muncul di hasil, sehingga UI dapat membedakan "API lama" dari "belum ada data".
 */
export function toTambahanEksekutif(
  r: TambahanEksekutifResponse,
): Pick<
  RingkasanEksekutif,
  "prioritas" | "daerah" | "dampakAgregat" | "pemerataanRingkas"
> {
  const hasil: Pick<
    RingkasanEksekutif,
    "prioritas" | "daerah" | "dampakAgregat" | "pemerataanRingkas"
  > = {};
  const adaNeraca = r.pemerataan_ringkas?.neraca_tersedia !== false;
  if (Array.isArray(r.prioritas))
    hasil.prioritas = r.prioritas
      .map((p) => toPrioritas(p, adaNeraca))
      .sort((a, b) => a.prioritas - b.prioritas);
  if (Array.isArray(r.daerah)) 
    hasil.daerah = r.daerah.map((d) => toDaerah(d, adaNeraca));
  if (r.dampak_agregat !== undefined)
    hasil.dampakAgregat = r.dampak_agregat && {
      penurunanInflasiKabPp: (
        r.dampak_agregat.penurunan_inflasi_kab_pp ?? []
      ).map((d) => ({ kode: teks(d.kode), pp: angka(d.pp) })),
      penurunanInflasiProvinsiPp: angka(
        r.dampak_agregat.penurunan_inflasi_provinsi_pp,
      ),
      andilNasionalBps: angka(r.dampak_agregat.andil_nasional_bps),
      asumsi: daftarTeks(r.dampak_agregat.asumsi),
    };
  if (r.pemerataan_ringkas !== undefined)
    hasil.pemerataanRingkas = r.pemerataan_ringkas && {
      aliranTeratas: (r.pemerataan_ringkas.aliran_teratas ?? []).map(
        toAliranPemerataan,
      ),
      totalVolumeTon: angka(r.pemerataan_ringkas.total_volume_ton),
      totalBiayaRp: angka(r.pemerataan_ringkas.total_biaya_rp),
    };
  return hasil;
}

const toBeras = (
  b: NonNullable<PerkiraanEksekutifResponse["beras"]>,
): PerkiraanBeras => ({
  tahun: b.tahun,
  produksiGkgTon: b.produksi_gkg_ton,
  produksiBerasTon: b.produksi_beras_ton,
  konsumsiKgPerKapitaMinggu: b.konsumsi_kg_per_kapita_minggu,
  penduduk: b.penduduk,
  tahunPenduduk: b.tahun_penduduk,
  konsumsiRumahTanggaTon: b.konsumsi_rumah_tangga_ton,
  rasio: b.rasio,
  faktorBeras: b.faktor_beras,
});

const toApbd = (
  a: NonNullable<PerkiraanEksekutifResponse["apbd"]>,
): ApbdRingkas => ({
  tahun: a.tahun,
  ruangFiskalPct: a.ruang_fiskal_pct,
  serapanBelanjaPct: a.serapan_belanja_pct,
  serapanSejak: a.serapan_sejak && tanggalLokal(a.serapan_sejak),
  perKabupaten: a.per_kabupaten.map((k) => ({
    kode: k.kode,
    nama: k.nama,
    ruangFiskalPct: k.ruang_fiskal_pct,
    serapanBelanjaPct: k.serapan_belanja_pct,
  })),
});

export function toRingkasanEksekutif(
  r: RingkasanEksekutifResponse,
): RingkasanEksekutif {
  return {
    ...toTambahanEksekutif(r),
    demo: r.demo,
    inflasi: r.inflasi && {
      periode: tanggalLokal(r.inflasi.periode),
      sumber: toSumber(r.inflasi.sumber),
      diimporPada: r.inflasi.diimpor_pada,
      ...(r.inflasi.turunan && { turunan: true }),
      yoy: r.inflasi.yoy,
      mtm: r.inflasi.mtm,
      ytd: r.inflasi.ytd,
      sasaran: { bawah: r.inflasi.sasaran.bawah, atas: r.inflasi.sasaran.atas },
      seri: r.inflasi.seri.map((t) => ({
        bulan: formatTanggal(tanggalLokal(t.periode), "MMM"),
        yoy: t.yoy,
      })),
      penyumbang: r.inflasi.penyumbang.map((p) => ({
        nama: p.nama,
        andil: p.andil,
      })),
    },
    neraca: r.neraca && {
      periode: tanggalLokal(r.neraca.periode),
      sumber: toSumber(r.neraca.sumber),
      items: r.neraca.items.map((i) => ({
        komoditasKode: i.komoditas_kode,
        nama: i.nama,
        produksi: i.produksi_ton,
        kebutuhan: i.konsumsi_ton,
      })),
    },
    fiskal: r.fiskal && {
      sumber: toSumber(r.fiskal.sumber),
      pagu: r.fiskal.pagu,
      realisasi: r.fiskal.realisasi,
      skor: r.fiskal.skor,
      status: (FISKAL as readonly string[]).includes(r.fiskal.status)
        ? (r.fiskal.status as StatusFiskal)
        : "KRITIS",
      perTanggal: tanggalLokal(r.fiskal.per_tanggal),
      instrumen: r.fiskal.instrumen.map((i) => ({
        nama: i.nama,
        pagu: i.pagu,
        realisasi: i.realisasi,
      })),
    },
    ews: Object.fromEntries(SEVERITY.map((s) => [s, r.ews[s] ?? 0])) as Record<
      Severity,
      number
    >,
    intervensi: Object.fromEntries(
      SIKLUS.map((s) => [s, r.intervensi[s] ?? { aktif: 0, selesai: 0 }]),
    ) as Record<Siklus, { aktif: number; selesai: number }>,
    siklusDominan: (SIKLUS as readonly string[]).includes(r.siklus_dominan)
      ? (r.siklus_dominan as Siklus)
      : "normal",
    ...(r.perkiraan && {
      perkiraan: {
        beras: r.perkiraan.beras ? toBeras(r.perkiraan.beras) : null,
        apbd: r.perkiraan.apbd ? toApbd(r.perkiraan.apbd) : null,
      },
    }),
  };
}
