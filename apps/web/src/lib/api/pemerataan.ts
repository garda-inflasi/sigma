/**
 * Analisis tetangga & solusi pemerataan inflasi antardaerah.
 * Endpoint: GET /v1/spasial/pemerataan-inflasi dan POST /v1/spasial/pemerataan-inflasi/simulasi (izin `spasial.lihat`).
 *
 * Mapper sengaja toleran: field yang hilang menjadi kosong/0, enum tak dikenal jatuh ke nilai paling netral, sehingga
 * API versi lama (atau hasil parsial) tidak membuat halaman gagal.
 */

import type {
  AliranPemerataan,
  AnalisisPemerataan,
  JenisLangkahPemerataan,
  KategoriSpasial,
  ModaAliran,
  SkenarioPemerataan,
  StatusNeracaDaerah,
} from "@/lib/data/types";
import { getLingkunganData } from "@/lib/stores/ui-store";
import { apiFetch, mockDelay, MODE_MOCK } from "./client";
import { mockAnalisisPemerataan } from "./pemerataan-mock";

// ── Bentuk API (snake_case) ──────────────────────────────────────────

export interface AliranResponse {
  asal_kode: string;
  asal_nama: string;
  tujuan_kode: string;
  tujuan_nama: string;
  komoditas_kode: string;
  komoditas_nama: string;
  volume_ton: number;
  jarak_km: number;
  jam_tempuh: number;
  biaya_rp: number;
  moda: string;
  jalur?: string[];
  koordinat?: [number, number][];
}

export interface WilayahPemerataanResponse {
  kode: string;
  nama: string;
  lat: number;
  lng: number;
  tekanan_pct: number;
  inflasi_mtm_pct: number | null;
  inflasi_yoy_pct?: number | null;
  z: number;
  lag_z: number;
  moran_i_lokal: number;
  kategori: string;
  skor_rambatan: number;
  status_neraca: string;
  surplus_defisit_ton: number;
  komoditas_pemicu?: string[];
  penyebab?: { kelompok: string; ringkasan: string; bobot: number }[];
  tetangga?: {
    kode: string;
    nama: string;
    jenis: string;
    jam_tempuh: number;
    bobot: number;
    status_neraca: string;
  }[];
}

export interface LangkahResponse {
  jenis: string;
  judul: string;
  rincian: string;
  volume_ton?: number | null;
  asal_kode?: string | null;
  jam_tempuh?: number | null;
  biaya_rp?: number | null;
}

export interface PaketResponse {
  kabupaten_kode: string;
  kabupaten_nama: string;
  komoditas_kode: string;
  komoditas_nama: string;
  prioritas: number;
  langkah?: LangkahResponse[];
  estimasi?: {
    penurunan_harga_pct?: number;
    penurunan_inflasi_kab_pp?: number;
  };
}

export interface SkenarioResponse {
  komoditas_kode?: string | null;
  efektivitas?: number | null;
  maks_jam_tempuh?: number | null;
  penyesuaian?: { kabupaten_kode: string; ton: number }[] | null;
  gangguan_tambahan?: string[] | null;
}

export interface PemerataanResponse {
  periode: string;
  dibuat_pada: string;
  /** false = tidak ada neraca pasokan; API lama tidak mengirimnya. */
  neraca_tersedia?: boolean;
  metode?: Record<string, unknown> | null;
  asumsi?: string[];
  moran_global?: {
    nilai: number;
    z: number;
    p_kira: number;
    interpretasi: string;
  } | null;
  wilayah?: WilayahPemerataanResponse[];
  aliran?: AliranResponse[];
  paket?: PaketResponse[];
  dampak?: {
    per_kabupaten?: { kode: string; penurunan_inflasi_pp: number }[];
    provinsi_pp?: number;
    nasional_bps?: number;
    catatan?: string;
  } | null;
  skenario?: SkenarioResponse | null;
}

/** Body POST simulasi; field kosong tidak dikirim (server memakai nilai bawaannya). */
export interface SimulasiPemerataanBody {
  komoditas_kode?: string;
  efektivitas?: number;
  maks_jam_tempuh?: number;
  penyesuaian?: { kabupaten_kode: string; ton: number }[];
  gangguan_tambahan?: string[];
}

// ── Normalisasi ──────────────────────────────────────────────────────

const angka = (v: unknown, cadangan = 0): number =>
  typeof v === "number" && Number.isFinite(v) ? v : cadangan;
const angkaAtauNull = (v: unknown): number | null =>
  typeof v === "number" && Number.isFinite(v) ? v : null;
const teks = (v: unknown): string => (typeof v === "string" ? v : "");
const daftarTeks = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];

const STATUS_NERACA: readonly StatusNeracaDaerah[] = [
  "SURPLUS",
  "SEIMBANG",
  "DEFISIT",
];
const KATEGORI: readonly KategoriSpasial[] = [
  "EPICENTER",
  "TERDAMPAK_RAMBATAN",
  "PENYANGGA_SURPLUS",
  "NETRAL",
];
const MODA: readonly ModaAliran[] = ["DARAT", "LAUT", "CAMPURAN"];
const LANGKAH: readonly JenisLangkahPemerataan[] = [
  "REDISTRIBUSI",
  "COLD_STORAGE",
  "OPERASI_PASAR",
  "SUBSIDI_ONGKOS",
  "MITIGASI",
];

const pilih = <T extends string>(
  daftar: readonly T[],
  v: unknown,
  cadangan: T,
): T => ((daftar as readonly unknown[]).includes(v) ? (v as T) : cadangan);

/**
 * Status neraca tak dikenal dianggap seimbang: tidak pernah tampil sebagai surplus/defisit palsu. Tanpa neraca
 * (`tersedia` false) API mengirim SEIMBANG untuk semua daerah; itu bukan hasil ukur, jadi menjadi TANPA_DATA.
 */
export const toStatusNeraca = (
  v: unknown,
  tersedia: boolean = true,
): StatusNeracaDaerah =>
  tersedia ? pilih(STATUS_NERACA, v, "SEIMBANG") : "TANPA_DATA";
export const toKategoriSpasial = (v: unknown): KategoriSpasial =>
  pilih(KATEGORI, v, "NETRAL");

/** Koordinat `[lng, lat]` yang valid saja; titik rusak dibuang agar garis peta tidak melompat ke (0, 0). */
function toKoordinat(v: unknown): [number, number][] {
  if (!Array.isArray(v)) return [];
  return v
    .filter(
      (t): t is [number, number] =>
        Array.isArray(t) &&
        t.length >= 2 &&
        typeof t[0] === "number" &&
        typeof t[1] === "number" &&
        Number.isFinite(t[0]) &&
        Number.isFinite(t[1]) &&
        Math.abs(t[0]) <= 180 &&
        Math.abs(t[1]) <= 90,
    )
    .map((t) => [t[0], t[1]]);
}

export function toAliranPemerataan(a: AliranResponse): AliranPemerataan {
  return {
    asalKode: teks(a.asal_kode),
    asalNama: teks(a.asal_nama) || teks(a.asal_kode),
    tujuanKode: teks(a.tujuan_kode),
    tujuanNama: teks(a.tujuan_nama) || teks(a.tujuan_kode),
    komoditasKode: teks(a.komoditas_kode),
    komoditasNama: teks(a.komoditas_nama) || teks(a.komoditas_kode),
    volumeTon: angka(a.volume_ton),
    jarakKm: angka(a.jarak_km),
    jamTempuh: angka(a.jam_tempuh),
    biayaRp: angka(a.biaya_rp),
    moda: pilih(MODA, a.moda, "DARAT"),
    jalur: daftarTeks(a.jalur),
    koordinat: toKoordinat(a.koordinat),
  };
}

function toMetode(
  m: PemerataanResponse["metode"],
): AnalisisPemerataan["metode"] {
  if (!m || typeof m !== "object") return [];
  return Object.entries(m).flatMap(([kunci, v]) => {
    if (typeof v === "string") return v ? [{ kunci, nilai: v }] : [];
    if (typeof v === "number" && Number.isFinite(v))
      return [{ kunci, nilai: String(v) }];
    if (v && typeof v === "object")
      return [{ kunci, nilai: JSON.stringify(v) }];
    return [];
  });
}

export function toSkenario(
  s: SkenarioResponse | null | undefined,
): SkenarioPemerataan | null {
  if (!s) return null;
  const hasil: SkenarioPemerataan = {};
  if (typeof s.komoditas_kode === "string" && s.komoditas_kode)
    hasil.komoditasKode = s.komoditas_kode;
  const efektivitas = angkaAtauNull(s.efektivitas);
  if (efektivitas !== null) hasil.efektivitas = efektivitas;
  const maks = angkaAtauNull(s.maks_jam_tempuh);
  if (maks !== null) hasil.maksJamTempuh = maks;
  if (Array.isArray(s.penyesuaian))
    hasil.penyesuaian = s.penyesuaian.map((p) => ({
      kabupatenKode: teks(p.kabupaten_kode),
      ton: angka(p.ton),
    }));
  if (Array.isArray(s.gangguan_tambahan))
    hasil.gangguanTambahan = daftarTeks(s.gangguan_tambahan);
  return hasil;
}

export function toAnalisisPemerataan(
  r: PemerataanResponse,
): AnalisisPemerataan {
  const moran = r.moran_global;
  const adaNeraca = r.neraca_tersedia !== false;
  return {
    periode: teks(r.periode),
    dibuatPada: teks(r.dibuat_pada),
    metode: toMetode(r.metode),
    asumsi: daftarTeks(r.asumsi),
    moranGlobal:
      moran && typeof moran.nilai === "number"
        ? {
            nilai: angka(moran.nilai),
            z: angka(moran.z),
            pKira: angka(moran.p_kira, 1),
            interpretasi: teks(moran.interpretasi),
          }
        : null,
    wilayah: (r.wilayah ?? []).map((w) => ({
      kode: teks(w.kode),
      nama: teks(w.nama) || teks(w.kode),
      lat: angka(w.lat),
      lng: angka(w.lng),
      tekananPct: angka(w.tekanan_pct),
      inflasiMtmPct: angkaAtauNull(w.inflasi_mtm_pct),
      inflasiYoyPct: angkaAtauNull(w.inflasi_yoy_pct),
      z: angka(w.z),
      lagZ: angka(w.lag_z),
      moranILokal: angka(w.moran_i_lokal),
      kategori: toKategoriSpasial(w.kategori),
      skorRambatan: angka(w.skor_rambatan),
      statusNeraca: toStatusNeraca(w.status_neraca, adaNeraca),
      surplusDefisitTon: angka(w.surplus_defisit_ton),
      komoditasPemicu: daftarTeks(w.komoditas_pemicu),
      penyebab: (w.penyebab ?? []).map((p) => ({
        kelompok: teks(p.kelompok),
        ringkasan: teks(p.ringkasan),
        bobot: angka(p.bobot),
      })),
      tetangga: (w.tetangga ?? []).map((t) => ({
        kode: teks(t.kode),
        nama: teks(t.nama) || teks(t.kode),
        jenis: t.jenis === "LAUT" ? "LAUT" : "DARAT",
        jamTempuh: angka(t.jam_tempuh),
        bobot: angka(t.bobot),
        statusNeraca: toStatusNeraca(t.status_neraca, adaNeraca),
      })),
    })),
    aliran: (r.aliran ?? []).map(toAliranPemerataan),
    paket: (r.paket ?? [])
      .map((p) => ({
        kabupatenKode: teks(p.kabupaten_kode),
        kabupatenNama: teks(p.kabupaten_nama) || teks(p.kabupaten_kode),
        komoditasKode: teks(p.komoditas_kode),
        komoditasNama: teks(p.komoditas_nama) || teks(p.komoditas_kode),
        prioritas: angka(p.prioritas),
        langkah: (p.langkah ?? []).map((l) => ({
          jenis: pilih(LANGKAH, l.jenis, "MITIGASI"),
          judul: teks(l.judul),
          rincian: teks(l.rincian),
          volumeTon: angkaAtauNull(l.volume_ton),
          asalKode:
            typeof l.asal_kode === "string" && l.asal_kode ? l.asal_kode : null,
          jamTempuh: angkaAtauNull(l.jam_tempuh),
          biayaRp: angkaAtauNull(l.biaya_rp),
        })),
        estimasi: {
          penurunanHargaPct: angka(p.estimasi?.penurunan_harga_pct),
          penurunanInflasiKabPp: angka(p.estimasi?.penurunan_inflasi_kab_pp),
        },
      }))
      .sort((a, b) => a.prioritas - b.prioritas),
    dampak: {
      perKabupaten: (r.dampak?.per_kabupaten ?? []).map((d) => ({
        kode: teks(d.kode),
        penurunanInflasiPp: angka(d.penurunan_inflasi_pp),
      })),
      provinsiPp: angka(r.dampak?.provinsi_pp),
      nasionalBps: angka(r.dampak?.nasional_bps),
      catatan: teks(r.dampak?.catatan),
    },
    ...(r.skenario !== undefined ? { skenario: toSkenario(r.skenario) } : {}),
  };
}

// ── Kueri & body ─────────────────────────────────────────────────────

const POLA_KODE_KOMODITAS = /^[A-Z0-9][A-Z0-9_-]{0,31}$/;
const POLA_KODE_WILAYAH = /^\d{2,10}$/;
const POLA_TANGGAL = /^\d{4}-\d{2}-\d{2}$/;

/** Parameter tidak valid dibuang di klien (server tetap memvalidasi ulang). */
export function toPemerataanQuery(
  komoditasKode?: string,
  periode?: string,
): string {
  const q = new URLSearchParams();
  if (komoditasKode && POLA_KODE_KOMODITAS.test(komoditasKode))
    q.set("komoditas", komoditasKode);
  if (periode && POLA_TANGGAL.test(periode)) q.set("periode", periode);
  const s = q.toString();
  return s ? `?${s}` : "";
}

export const BATAS_MAKS_JAM = 240;
export const BATAS_TON_PENYESUAIAN = 100_000;

/** Body simulasi dari skenario UI; nilai di luar batas atau kode tidak sah tidak dikirim. */
export function toSimulasiBody(s: SkenarioPemerataan): SimulasiPemerataanBody {
  const body: SimulasiPemerataanBody = {};
  if (s.komoditasKode && POLA_KODE_KOMODITAS.test(s.komoditasKode))
    body.komoditas_kode = s.komoditasKode;
  if (s.efektivitas !== undefined && Number.isFinite(s.efektivitas))
    body.efektivitas = Math.min(
      1,
      Math.max(0, Math.round(s.efektivitas * 100) / 100),
    );
  if (
    s.maksJamTempuh !== undefined &&
    Number.isFinite(s.maksJamTempuh) &&
    s.maksJamTempuh > 0 &&
    s.maksJamTempuh <= BATAS_MAKS_JAM
  )
    body.maks_jam_tempuh = s.maksJamTempuh;
  const penyesuaian = (s.penyesuaian ?? []).filter(
    (p) =>
      POLA_KODE_WILAYAH.test(p.kabupatenKode) &&
      Number.isFinite(p.ton) &&
      p.ton !== 0 &&
      Math.abs(p.ton) <= BATAS_TON_PENYESUAIAN,
  );
  if (penyesuaian.length > 0)
    body.penyesuaian = penyesuaian.map((p) => ({
      kabupaten_kode: p.kabupatenKode,
      ton: p.ton,
    }));
  const gangguan = [
    ...new Set(
      (s.gangguanTambahan ?? []).filter((k) => POLA_KODE_WILAYAH.test(k)),
    ),
  ];
  if (gangguan.length > 0) body.gangguan_tambahan = gangguan;
  return body;
}

// ── Pengambil data ───────────────────────────────────────────────────

export const PATH_PEMERATAAN = "/v1/spasial/pemerataan-inflasi";

/**
 * Data contoh mode mock; mode Prod (Real) tanpa backend tidak pernah menampilkan data contoh, jadi hasilnya kosong
 * (sama seperti ringkasan eksekutif Prod di mode mock).
 */
function mockSesuaiLingkungan(
  body: SimulasiPemerataanBody,
  simulasi: boolean,
): AnalisisPemerataan {
  if (getLingkunganData() === "prod")
    return toAnalisisPemerataan({
      periode: "",
      dibuat_pada: "",
      asumsi: ["Mode Prod tanpa backend: belum ada analisis pemerataan."],
    });
  return toAnalisisPemerataan(mockAnalisisPemerataan(body, simulasi));
}

export function getPemerataanInflasi(
  komoditasKode?: string,
  periode?: string,
): Promise<AnalisisPemerataan> {
  if (MODE_MOCK)
    return mockDelay(() =>
      mockSesuaiLingkungan({ komoditas_kode: komoditasKode }, false),
    );
  return apiFetch<PemerataanResponse>(
    `${PATH_PEMERATAAN}${toPemerataanQuery(komoditasKode, periode)}`,
  ).then(toAnalisisPemerataan);
}

/** Simulasi what-if; server tidak menulis apa pun ke basis data. */
export function simulasiPemerataanInflasi(
  s: SkenarioPemerataan,
): Promise<AnalisisPemerataan> {
  const body = toSimulasiBody(s);
  if (MODE_MOCK)
    return mockDelay(() => mockSesuaiLingkungan(body, true), 250, 500);
  return apiFetch<PemerataanResponse>(`${PATH_PEMERATAAN}/simulasi`, {
    method: "POST",
    body: JSON.stringify(body),
  }).then(toAnalisisPemerataan);
}
