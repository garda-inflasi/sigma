/**
 * Dataset viewer crawler (superadmin, izin `sumber.lihat`): daftar run yang menyimpan Parquet Zone 1 dan isi satu
 * run per halaman (`GET /v1/crawler/datasets`, `GET /v1/crawler/datasets/{run_id}/preview`). Kunci objek tidak
 * pernah dikirim web: API mengambilnya dari `crawl_runs.s3_prefix` run itu.
 */
import { MODE_MOCK, apiFetch, mockDelay } from "./client";

export type StatusRunDataset =
  "FRESH" | "SKIPPED_DUPLICATE" | "STALE_CARRIED_FORWARD" | "SKIPPED" | "ERROR";

export interface RunDatasetCrawler {
  run_id: string;
  sumber: string;
  dataset: string;
  status: StatusRunDataset | string;
  /** `FRESH`, `SKIPPED_DUPLICATE`, atau `BASI` (untuk `STALE_CARRIED_FORWARD`). */
  status_label: string;
  pemicu: string;
  mulai: string;
  selesai: string | null;
  selesai_wib: string | null;
  crawl_date: string;
  last_available_date: string | null;
  /** Periode data yang diambil run: rentang potongan backfill, atau hanya hari data terakhirnya. */
  periode_dari?: string | null;
  periode_sampai?: string | null;
  jumlah_baru: number;
  jumlah_diteruskan: number;
  payload_sha256: string;
  pesan: string;
  /** False bila arsip run ini berada di luar `raw/` bucket aktif (mis. path lokal); pratinjau akan ditolak. */
  arsip_tersedia: boolean;
  /** Folder arsip relatif terhadap bucket (`raw/sumber=…/run_id=…/`). */
  lokasi_arsip: string | null;
}

export interface GrupDatasetCrawler {
  sumber: string;
  dataset: string;
  jumlah_run: number;
  run_terbaru: RunDatasetCrawler;
}

/** Isi tersimpan satu dataset untuk satu tahun data. */
export interface CakupanTahun {
  tahun: number;
  jumlah_run: number;
  jumlah_baris: number;
}

export interface DaftarDatasetCrawler {
  /** Per tahun data, terbaru dahulu; terisi bila `dataset` diminta. */
  cakupan?: CakupanTahun[];
  runs: RunDatasetCrawler[];
  grup: GrupDatasetCrawler[];
  halaman: { page: number; limit: number; total: number };
  object_storage_siap: boolean;
}

export interface ParamDaftarDataset {
  sumber?: string;
  dataset?: string;
  /** Tahun data, bukan tahun crawl. */
  tahun?: number;
  page?: number;
  limit?: number;
}

export type TipeKolom =
  "teks" | "angka" | "boolean" | "tanggal" | "json" | "lainnya";

export interface KolomPratinjau {
  nama: string;
  tipe: TipeKolom;
}

export type NilaiSel = string | number | boolean | null;
export type BarisPratinjau = Record<string, NilaiSel>;

export interface MetaPratinjau {
  run_id: string;
  sumber: string;
  dataset: string;
  status: string;
  status_label: string;
  pemicu: string;
  mulai: string;
  selesai: string | null;
  selesai_wib: string | null;
  crawl_date: string;
  last_available_date: string | null;
  jumlah_baru: number;
  jumlah_diteruskan: number;
  jumlah_baris: number;
  payload_sha256: string;
  sha256_berkas: string;
  /** null bila crawl_runs tidak mencatat SHA-256. */
  sha256_cocok: boolean | null;
  ukuran_byte: number;
  lokasi_arsip: string;
  pesan: string;
}

export interface PratinjauDataset {
  meta: MetaPratinjau;
  columns: KolomPratinjau[];
  /** Baris untuk tabel: hanya skalar; `atribut_json` berupa teks JSON ringkas yang sudah disamarkan. */
  rows: BarisPratinjau[];
  /** Baris yang sama dengan `atribut_json` sebagai objek, plus manifest run. */
  raw_json: { manifest: unknown; baris: Record<string, unknown>[] };
  halaman: {
    page: number;
    limit: number;
    total_cocok: number;
    total_baris: number;
    jumlah_halaman: number;
  };
}

export interface SaringPratinjau {
  q?: string;
  kabupaten?: string;
  komoditas?: string;
  indikator?: string;
  periode_dari?: string;
  periode_sampai?: string;
}

export const MAKS_LIMIT_PRATINJAU = 200;
/** Batas baris ekspor CSV dari peramban (25 halaman × 200 baris). */
export const BATAS_EKSPOR_PRATINJAU = 5_000;

/** Query string pratinjau; nilai kosong tidak dikirim. */
export function paramPratinjau(
  saring: SaringPratinjau,
  page: number,
  limit: number,
): URLSearchParams {
  const p = new URLSearchParams();
  p.set("page", String(Math.max(1, Math.floor(page))));
  p.set(
    "limit",
    String(Math.min(MAKS_LIMIT_PRATINJAU, Math.max(1, Math.floor(limit)))),
  );
  for (const k of [
    "q",
    "kabupaten",
    "komoditas",
    "indikator",
    "periode_dari",
    "periode_sampai",
  ] as const) {
    const v = saring[k]?.trim();
    if (v) p.set(k, v);
  }
  return p;
}

export function pathPratinjau(runId: string): string {
  return `/v1/crawler/datasets/${encodeURIComponent(runId)}/preview`;
}

export async function listDatasetCrawler(
  params: ParamDaftarDataset = {},
): Promise<DaftarDatasetCrawler> {
  if (MODE_MOCK) return mockDelay(() => mockDaftar(params));
  const p = new URLSearchParams();
  if (params.sumber) p.set("sumber", params.sumber);
  if (params.dataset) p.set("dataset", params.dataset);
  if (params.tahun) p.set("tahun", String(params.tahun));
  p.set("page", String(params.page ?? 1));
  p.set("limit", String(params.limit ?? 50));
  return apiFetch<DaftarDatasetCrawler>(`/v1/crawler/datasets?${p}`);
}

export async function getPratinjauDataset(
  runId: string,
  saring: SaringPratinjau,
  page = 1,
  limit = 100,
): Promise<PratinjauDataset> {
  if (MODE_MOCK)
    return mockDelay(() => mockPratinjau(runId, saring, page, limit));
  return apiFetch<PratinjauDataset>(
    `${pathPratinjau(runId)}?${paramPratinjau(saring, page, limit)}`,
  );
}

/**
 * Semua baris yang cocok dengan saringan untuk ekspor, dimuat per halaman 200 sampai `batas`. `terpotong` true bila
 * masih ada baris yang tidak ikut.
 */
export async function kumpulkanBarisEkspor(
  runId: string,
  saring: SaringPratinjau,
  batas = BATAS_EKSPOR_PRATINJAU,
): Promise<{
  kolom: KolomPratinjau[];
  baris: BarisPratinjau[];
  total: number;
  terpotong: boolean;
}> {
  const baris: BarisPratinjau[] = [];
  let kolom: KolomPratinjau[] = [];
  let total = 0;
  for (let page = 1; baris.length < batas; page++) {
    const h = await getPratinjauDataset(
      runId,
      saring,
      page,
      MAKS_LIMIT_PRATINJAU,
    );
    if (page === 1) {
      kolom = h.columns;
      total = h.halaman.total_cocok;
    }
    baris.push(...h.rows.slice(0, batas - baris.length));
    if (h.rows.length < MAKS_LIMIT_PRATINJAU || baris.length >= total) break;
  }
  return { kolom, baris, total, terpotong: total > baris.length };
}

// ── Mode mock ────────────────────────────────────────────────────────

const MOCK_RUNS: RunDatasetCrawler[] = [
  ["PIHPS", "pihps_harga_pangan_harian", "FRESH", 2_909, 2],
  ["BMKG", "prakiraan_cuaca_adm4", "FRESH", 92, 3],
  ["OPEN_METEO", "arsip_iklim_harian", "FRESH", 8_280, 4],
  ["LAPANGAN", "entri_harga", "FRESH", 120, 1],
  ["LAPANGAN", "entri_harga", "STALE_CARRIED_FORWARD", 118, 26],
  ["BPS_TABLES", "bps_tbl_01_ihk_01_makanan", "FRESH", 240, 30],
].map(([sumber, dataset, status, baru, jam]) => {
  const selesai = new Date(Date.now() - Number(jam) * 3_600_000).toISOString();
  const tanggal = selesai.slice(0, 10);
  const run_id = `${tanggal}T${String(jam).padStart(2, "0")}:${sumber}:${dataset}:JADWAL`;
  return {
    run_id,
    sumber: String(sumber),
    dataset: String(dataset),
    status: String(status),
    status_label: status === "STALE_CARRIED_FORWARD" ? "BASI" : String(status),
    pemicu: "JADWAL",
    mulai: selesai,
    selesai,
    selesai_wib: null,
    crawl_date: tanggal,
    last_available_date: tanggal,
    jumlah_baru: Number(baru),
    jumlah_diteruskan: 0,
    payload_sha256:
      "9f2c6a41d0b8e7f35a1c4e2d9b6f8a0c3e5d7b9a1f3c5e7d9b0a2c4e6f8a0b1c",
    pesan: "contoh",
    arsip_tersedia: true,
    lokasi_arsip: `raw/sumber=${sumber}/dataset=${dataset}/dt=${tanggal}/run_id=${run_id}/`,
  };
});

function mockDaftar(params: ParamDaftarDataset): DaftarDatasetCrawler {
  const runs = MOCK_RUNS.filter(
    (r) =>
      (!params.sumber || r.sumber === params.sumber) &&
      (!params.dataset || r.dataset === params.dataset),
  );
  const grup = new Map<string, GrupDatasetCrawler>();
  for (const r of MOCK_RUNS.filter(
    (r) => !params.sumber || r.sumber === params.sumber,
  )) {
    const k = `${r.sumber}:${r.dataset}`;
    const ada = grup.get(k);
    if (ada) ada.jumlah_run += 1;
    else
      grup.set(k, {
        sumber: r.sumber,
        dataset: r.dataset,
        jumlah_run: 1,
        run_terbaru: r,
      });
  }
  return {
    runs,
    grup: [...grup.values()],
    halaman: { page: 1, limit: params.limit ?? 50, total: runs.length },
    object_storage_siap: true,
  };
}

const KOLOM_ZONE1: KolomPratinjau[] = [
  { nama: "kunci_seri", tipe: "teks" },
  { nama: "sumber", tipe: "teks" },
  { nama: "dataset", tipe: "teks" },
  { nama: "indikator", tipe: "teks" },
  { nama: "komoditas_kode", tipe: "teks" },
  { nama: "kabupaten_kode", tipe: "teks" },
  { nama: "satuan", tipe: "teks" },
  { nama: "periode", tipe: "teks" },
  { nama: "nilai", tipe: "angka" },
  { nama: "is_carried_forward", tipe: "boolean" },
  { nama: "atribut_json", tipe: "json" },
];

function mockPratinjau(
  runId: string,
  saring: SaringPratinjau,
  page: number,
  limit: number,
): PratinjauDataset {
  const run = MOCK_RUNS.find((r) => r.run_id === runId) ?? MOCK_RUNS[0];
  const kab = ["1171", "1172", "1101", "1106", "1174"];
  const kom = ["BRS", "CBM", "BWM", "TLR"];
  const semua: BarisPratinjau[] = Array.from({ length: 240 }, (_, i) => {
    const periode = new Date(Date.UTC(2026, 11, 1 + (i % 20)))
      .toISOString()
      .slice(0, 10);
    return {
      kunci_seri: `${kom[i % 4]}:${kab[i % 5]}`,
      sumber: run.sumber,
      dataset: run.dataset,
      indikator: `harga_${kom[i % 4].toLowerCase()}`,
      komoditas_kode: kom[i % 4],
      kabupaten_kode: kab[i % 5],
      satuan: "Rp/kg",
      periode,
      nilai: 12_000 + ((i * 137) % 9_000),
      is_carried_forward: i % 17 === 0,
      atribut_json: JSON.stringify({
        pasar_id: `P-${(i % 9) + 1}`,
        petugas_nama: "[disamarkan]",
      }),
    };
  });
  const q = saring.q?.trim().toLowerCase();
  const cocok = semua.filter(
    (b) =>
      (!saring.kabupaten || b.kabupaten_kode === saring.kabupaten) &&
      (!saring.komoditas || b.komoditas_kode === saring.komoditas) &&
      (!saring.indikator || b.indikator === saring.indikator) &&
      (!saring.periode_dari || String(b.periode) >= saring.periode_dari) &&
      (!saring.periode_sampai || String(b.periode) <= saring.periode_sampai) &&
      (!q || Object.values(b).some((v) => String(v).toLowerCase().includes(q))),
  );
  const rows = cocok.slice((page - 1) * limit, page * limit);
  return {
    meta: {
      run_id: run.run_id,
      sumber: run.sumber,
      dataset: run.dataset,
      status: run.status,
      status_label: run.status_label,
      pemicu: run.pemicu,
      mulai: run.mulai,
      selesai: run.selesai,
      selesai_wib: run.selesai_wib,
      crawl_date: run.crawl_date,
      last_available_date: run.last_available_date,
      jumlah_baru: run.jumlah_baru,
      jumlah_diteruskan: 0,
      jumlah_baris: semua.length,
      payload_sha256: run.payload_sha256,
      sha256_berkas: run.payload_sha256,
      sha256_cocok: true,
      ukuran_byte: 48_213,
      lokasi_arsip: run.lokasi_arsip ?? "",
      pesan: run.pesan,
    },
    columns: KOLOM_ZONE1,
    rows,
    raw_json: {
      manifest: {
        run_id: run.run_id,
        row_count: semua.length,
        byte_size: 48_213,
        schema_version: "v1",
      },
      baris: rows.map((b) => ({
        ...b,
        atribut_json: JSON.parse(String(b.atribut_json)) as unknown,
      })),
    },
    halaman: {
      page,
      limit,
      total_cocok: cocok.length,
      total_baris: semua.length,
      jumlah_halaman: Math.max(1, Math.ceil(cocok.length / limit)),
    },
  };
}
