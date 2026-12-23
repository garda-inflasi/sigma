/**
 * Kalender Aceh: hari libur, tradisi, bencana, dan pemulihan yang juga dibaca model ML (`/v1/kalender*`).
 * Izin: `kalender.lihat` (baca), `kalender.kelola` (menyusun dan mengajukan), `kalender.setujui` (memutuskan).
 * Bentuk data mengikuti docs/kontrak-dan-rute.md bagian "Kalender Aceh" apa adanya (snake_case).
 *
 * Mode mock (tanpa backend) sengaja kosong: tanggal libur dan nomor peraturan contoh mudah disangka data resmi.
 * Membaca menghasilkan daftar kosong, menulis menolak dengan penjelasan.
 */
import { fetchSesi } from "@/lib/auth/sesi-client";
import type { BarisBerkas } from "@/lib/impor-data/berkas";
import { getLingkunganData } from "@/lib/stores/ui-store";
import {
  API_BASE,
  ApiError,
  HEADER_DATA_ENV,
  MODE_MOCK,
  apiFetch,
  apiFetchHalaman,
  mockDelay,
} from "./client";

// ── Kontrak ──────────────────────────────────────────────────────────

export const KATEGORI_KALENDER = [
  "LIBUR_NASIONAL",
  "CUTI_BERSAMA",
  "LIBUR_DAERAH",
  "KEAGAMAAN",
  "TRADISI",
  "PERINGATAN",
  "EVENT",
  "PANEN",
  "BENCANA",
] as const;
export type Kategori = (typeof KATEGORI_KALENDER)[number];

export const STATUS_KALENDER = [
  "DRAF",
  "DIAJUKAN",
  "DISETUJUI",
  "DITOLAK",
  "DIARSIPKAN",
] as const;
export type StatusKalender = (typeof STATUS_KALENDER)[number];

export const JENIS_REGULASI = [
  "SKB_MENTERI",
  "QANUN",
  "PERGUB",
  "KEPGUB",
  "SE_GUBERNUR",
  "PERBUP_PERWAL",
  "KEPBUP_KEPWAL",
  "LAINNYA",
] as const;
export type JenisRegulasi = (typeof JENIS_REGULASI)[number];

export const STATUS_REGULASI = ["BERLAKU", "DIUBAH", "DICABUT"] as const;
export type StatusRegulasi = (typeof STATUS_REGULASI)[number];

export const FASE_BENCANA = [
  "SIAGA",
  "TANGGAP_DARURAT",
  "TRANSISI_PEMULIHAN",
  "REHAB_REKON",
  "SELESAI",
] as const;
export type NamaFase = (typeof FASE_BENCANA)[number];

/** Jenis bencana yang diterima basis data (`chk_kalender_bencana_jenis`). */
export const JENIS_BENCANA = [
  "BANJIR",
  "BANJIR_BANDANG",
  "LONGSOR",
  "GEMPA",
  "TSUNAMI",
  "KEKERINGAN",
  "KARHUTLA",
  "ERUPSI",
  "LAINNYA",
] as const;

export const KEPARAHAN = ["RINGAN", "SEDANG", "BERAT", "SANGAT_BERAT"] as const;
export type Keparahan = (typeof KEPARAHAN)[number];

export type Kepastian = "PERKIRAAN" | "DITETAPKAN";
export type Cakupan = "PROVINSI" | "KABUPATEN";

export interface KodeNama {
  kode: string;
  nama: string;
}
export interface IdNama {
  id: string;
  nama: string;
}

export interface RegulasiRingkas {
  id: string;
  jenis: string;
  nomor: string;
  tahun: number;
  tentang: string;
  url_sumber: string | null;
  status: string;
}

export interface RincianBencana {
  jenis: string;
  keparahan: Keparahan;
  dampak_pasokan: string;
  sumber_data: string;
}

export interface Peristiwa {
  id: string;
  kode: string;
  seri_kode: string;
  nama: string;
  deskripsi: string;
  kategori: Kategori;
  hari_libur: boolean;
  tanggal_mulai: string;
  tanggal_selesai: string | null;
  tanggal_hijriah: string | null;
  kepastian: Kepastian;
  diketahui_pada: string;
  cakupan: Cakupan;
  kabupaten: KodeNama[];
  komoditas: KodeNama[];
  regulasi: RegulasiRingkas | null;
  url_sumber: string | null;
  catatan: string;
  status: StatusKalender;
  versi: number;
  asal: "MANUAL" | "REFERENSI" | "SALIN_TAHUN" | "IMPOR";
  menggantikan_id: string | null;
  revisi_terbuka_id: string | null;
  diajukan_oleh: IdNama | null;
  diajukan_pada: string | null;
  diputuskan_oleh: IdNama | null;
  diputuskan_pada: string | null;
  alasan: string | null;
  dibuat_pada: string;
  diperbarui_pada: string;
  bencana: RincianBencana | null;
}

export interface Fase {
  id: string;
  bencana_id: string;
  kabupaten: KodeNama;
  fase: NamaFase;
  mulai: string;
  selesai: string | null;
  diketahui_pada: string;
  regulasi: RegulasiRingkas | null;
  perpanjangan_dari: string | null;
  catatan: string;
  versi: number;
}

export interface Gangguan {
  id: string;
  kode: string;
  judul: string;
  jenis: string;
  tingkat: string;
  kabupaten_kode: string | null;
  aktif: boolean;
  mulai: string;
  perkiraan_selesai: string | null;
}

export interface PeristiwaDetail extends Peristiwa {
  /** Baris yang digantikan revisi ini. */
  sebelumnya: Peristiwa | null;
  fase: Fase[];
  gangguan_jalan: Gangguan[];
  siklus_ml: {
    jumlah: number;
    terakhir: { cycle_id: string; pada: string } | null;
  };
}

export type Bencana = Peristiwa & { fase: Fase[]; gangguan_jalan: Gangguan[] };

export interface RiwayatKalender {
  waktu: string;
  aksi: string;
  aktor_nama: string | null;
  aktor_peran: string | null;
  sebelum: unknown;
  sesudah: unknown;
  alasan: string | null;
}

export interface Regulasi {
  id: string;
  jenis: JenisRegulasi;
  nomor: string;
  tahun: number;
  tentang: string;
  tanggal_penetapan: string | null;
  tanggal_berlaku: string | null;
  url_sumber: string | null;
  status: StatusRegulasi;
  pengganti_id: string | null;
  catatan: string;
  versi: number;
  jumlah_peristiwa: number;
}

export interface PeristiwaRingkas {
  kode: string;
  seri_kode: string;
  nama: string;
  kategori: Kategori;
  tanggal_mulai: string;
  tanggal_selesai: string | null;
  kepastian: string;
  hari_libur: boolean;
}

export interface Kelengkapan {
  tahun: number;
  perlu_perhatian: boolean;
  belum_ada: { seri_kode: string; nama: string }[];
  perkiraan: PeristiwaRingkas[];
  tanpa_dasar_hukum: PeristiwaRingkas[];
  belum_disetujui: PeristiwaRingkas[];
  jumlah: { disetujui: number; libur_nasional: number; cuti_bersama: number };
}

export interface AkurasiHari {
  mape: number;
  n: number;
}

export interface Pergerakan {
  seri_kode: string;
  komoditas_kode: string;
  komoditas_nama: string;
  jumlah_kejadian: number;
  cukup: boolean;
  titik: { hari: number; perubahan_pct: number }[];
}

export interface Dampak {
  versi: number;
  siklus_terakhir: {
    cycle_id: string;
    pada: string;
    kalender_versi: number | null;
    kalender_hash: string | null;
    sumber: string | null;
    peringatan: string | null;
    komponen: Record<string, unknown> | null;
  } | null;
  akurasi: {
    peristiwa: AkurasiHari | null;
    biasa: AkurasiHari | null;
  } | null;
  seri: { seri_kode: string; nama: string; jumlah_kejadian: number }[];
  pergerakan: Pergerakan[];
}

export interface HasilSalinTahun {
  tahun: number;
  pratinjau: boolean;
  dibuat: PeristiwaRingkas[];
  dilewati: { kode: string; nama: string; alasan: string }[];
}

export interface HasilImporKalender {
  jumlah_baris: number;
  valid: boolean;
  galat: { baris: number; kolom: string | null; pesan: string }[];
  pratinjau: PeristiwaRingkas[];
  ditambah: number;
}

export interface FilterKalender {
  tahun?: string;
  dari?: string;
  sampai?: string;
  kategori?: string;
  /** Dipisah koma; kosong = semua kecuali DIARSIPKAN. */
  status?: string;
  kabupaten?: string;
  regulasi_id?: string;
  q?: string;
  page?: number;
  limit?: number;
}

export interface BadanPeristiwa {
  seri_kode: string;
  nama: string;
  deskripsi: string;
  kategori: Kategori;
  hari_libur: boolean;
  tanggal_mulai: string;
  tanggal_selesai: string | null;
  tanggal_hijriah: string | null;
  kepastian: Kepastian;
  diketahui_pada: string;
  cakupan: Cakupan;
  kabupaten: string[];
  komoditas: string[];
  regulasi_id: string | null;
  url_sumber: string | null;
  catatan: string;
  bencana: RincianBencana | null;
}

export type BadanRegulasi = Omit<
  Regulasi,
  "id" | "versi" | "jumlah_peristiwa"
>;

export interface BadanFase {
  kabupaten: string[];
  fase: NamaFase;
  mulai: string;
  selesai: string | null;
  diketahui_pada: string;
  regulasi_id: string | null;
  catatan: string;
}

// ── Galat ────────────────────────────────────────────────────────────

const PESAN_KODE: Record<string, string> = {
  KALENDER_VERSI_BASI:
    "Data ini sudah diubah orang lain. Tutup, periksa isi terbaru, lalu ulangi perubahan Anda.",
  KALENDER_DUPLIKAT:
    "Peristiwa dengan seri, tanggal mulai, dan wilayah yang sama sudah ada.",
  KALENDER_FASE_TUMPANG_TINDIH:
    "Tanggal fase bertumpuk dengan fase lain di kabupaten yang sama.",
  KALENDER_DIRUJUK:
    "Dasar hukum ini masih dipakai peristiwa atau fase, jadi tidak dapat dihapus.",
  KALENDER_STATUS:
    "Aksi ini tidak berlaku untuk status peristiwa saat ini. Periksa status terbarunya.",
  KALENDER_PENGAJU:
    "Anda yang mengajukan usulan ini. Keputusan harus dari orang lain yang berhak menyetujui.",
  KALENDER_REGULASI_WAJIB:
    "Libur nasional, cuti bersama, dan libur daerah wajib punya dasar hukum.",
};

export function kodeGalatKalender(err: unknown): string | undefined {
  const code = (err as { payload?: { code?: unknown } | null } | null)?.payload
    ?.code;
  return typeof code === "string" ? code : undefined;
}

/** Galat API kalender menjadi kalimat untuk pengguna. */
export function pesanGalatKalender(err: unknown): string {
  const kode = kodeGalatKalender(err);
  if (kode && PESAN_KODE[kode]) return PESAN_KODE[kode];
  if (err instanceof ApiError) {
    if (err.status >= 500)
      return "Server sedang bermasalah. Coba lagi beberapa saat.";
    if (!err.message.startsWith("Permintaan gagal (")) return err.message;
    if (err.status === 403) return "Anda tidak punya izin untuk aksi ini.";
    if (err.status === 404) return "Data tidak ditemukan. Muat ulang halaman.";
    return err.message;
  }
  // Galat jaringan bawaan peramban (TypeError) berbahasa Inggris.
  if (err instanceof Error && !(err instanceof TypeError) && err.message)
    return err.message;
  return "Periksa sambungan internet, lalu coba lagi.";
}

// ── Permintaan ───────────────────────────────────────────────────────

const PATH = "/v1/kalender";
export const BATAS_HALAMAN_KALENDER = 500;

const seg = encodeURIComponent;

export function kueriKalender(filter: object): string {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(filter))
    if (v !== undefined && v !== null && v !== "") q.set(k, String(v));
  const s = q.toString();
  return s ? `?${s}` : "";
}

/** Penulisan di mode mock ditolak, bukan pura-pura berhasil. */
function tulis<T>(
  path: string,
  method: "POST" | "PATCH" | "DELETE",
  badan?: unknown,
  idempotencyKey?: string,
): Promise<T> {
  if (MODE_MOCK)
    return Promise.reject(
      new Error("Mengubah Kalender Aceh tersedia setelah backend aktif."),
    );
  return apiFetch<T>(`${PATH}${path}`, {
    method,
    ...(badan === undefined ? {} : { body: JSON.stringify(badan) }),
    idempotencyKey,
  });
}

export async function daftarKalender(
  filter: FilterKalender = {},
): Promise<{ data: Peristiwa[]; total: number }> {
  if (MODE_MOCK) return mockDelay({ data: [], total: 0 });
  const { data, total } = await apiFetchHalaman<Peristiwa>(
    `${PATH}${kueriKalender(filter)}`,
  );
  return { data, total: total ?? data.length };
}

export function detailKalender(id: string): Promise<PeristiwaDetail> {
  if (MODE_MOCK)
    return mockDelay(() => {
      throw new ApiError(404, "Peristiwa tidak ditemukan.");
    });
  return apiFetch(`${PATH}/${seg(id)}`);
}

export async function riwayatKalender(id: string): Promise<RiwayatKalender[]> {
  if (MODE_MOCK) return mockDelay([]);
  return (await apiFetch<RiwayatKalender[]>(`${PATH}/${seg(id)}/riwayat`)) ?? [];
}

export const buatPeristiwa = (b: BadanPeristiwa) =>
  tulis<Peristiwa>("", "POST", b);

/** Peristiwa DISETUJUI tidak ditimpa: jawabannya revisi DRAF baru dengan `id` lain. */
export const ubahPeristiwa = (
  id: string,
  versi: number,
  b: Partial<BadanPeristiwa>,
) => tulis<Peristiwa>(`/${seg(id)}`, "PATCH", { ...b, versi });

export const hapusPeristiwa = (id: string, versi: number, alasan?: string) =>
  tulis<{ id: string; hasil: "DIHAPUS" | "DIARSIPKAN" }>(
    `/${seg(id)}${kueriKalender({ versi, alasan })}`,
    "DELETE",
  );

export const ajukanPeristiwa = (id: string, versi: number) =>
  tulis<Peristiwa>(`/${seg(id)}/ajukan`, "POST", { versi });
export const setujuiPeristiwa = (id: string, versi: number) =>
  tulis<Peristiwa>(`/${seg(id)}/setujui`, "POST", { versi });
export const tolakPeristiwa = (id: string, versi: number, alasan: string) =>
  tulis<Peristiwa>(`/${seg(id)}/tolak`, "POST", { versi, alasan });

export async function daftarRegulasi(): Promise<Regulasi[]> {
  if (MODE_MOCK) return mockDelay([]);
  return (await apiFetch<Regulasi[]>(`${PATH}/regulasi`)) ?? [];
}
export const buatRegulasi = (b: BadanRegulasi) =>
  tulis<Regulasi>("/regulasi", "POST", b);
export const ubahRegulasi = (id: string, versi: number, b: BadanRegulasi) =>
  tulis<Regulasi>(`/regulasi/${seg(id)}`, "PATCH", { ...b, versi });
export const hapusRegulasi = (id: string) =>
  tulis<unknown>(`/regulasi/${seg(id)}`, "DELETE");

export async function daftarBencana(): Promise<Bencana[]> {
  if (MODE_MOCK) return mockDelay([]);
  return (await apiFetch<Bencana[]>(`${PATH}/bencana`)) ?? [];
}
export const tambahFase = (bencanaId: string, b: BadanFase) =>
  tulis<Fase[]>(`/${seg(bencanaId)}/fase`, "POST", b);
export const ubahFase = (
  id: string,
  b: {
    versi: number;
    selesai?: string;
    regulasi_id?: string | null;
    catatan?: string;
  },
) => tulis<Fase>(`/fase/${seg(id)}`, "PATCH", b);
export const hapusFase = (id: string, versi: number) =>
  tulis<{ id: string }>(`/fase/${seg(id)}${kueriKalender({ versi })}`, "DELETE");
export const perpanjangFase = (
  id: string,
  b: {
    selesai: string;
    diketahui_pada: string;
    regulasi_id: string | null;
    catatan: string;
  },
) => tulis<Fase>(`/fase/${seg(id)}/perpanjang`, "POST", b);

export const salinTahun = (dari_tahun: number, pratinjau: boolean) =>
  tulis<HasilSalinTahun>("/salin-tahun", "POST", { dari_tahun, pratinjau });

export interface PermintaanImporKalender {
  nama_berkas: string;
  baris: BarisBerkas[];
}

/** Tanpa `idempotencyKey` = pratinjau (tidak menulis); dengan kunci = menulis, aman diulang. */
export const imporKalender = (
  p: PermintaanImporKalender,
  idempotencyKey?: string,
) =>
  tulis<HasilImporKalender>(
    "/impor",
    "POST",
    { ...p, pratinjau: !idempotencyKey },
    idempotencyKey,
  );

export function kelengkapanKalender(tahun: number): Promise<Kelengkapan> {
  if (MODE_MOCK)
    return mockDelay({
      tahun,
      perlu_perhatian: false,
      belum_ada: [],
      perkiraan: [],
      tanpa_dasar_hukum: [],
      belum_disetujui: [],
      jumlah: { disetujui: 0, libur_nasional: 0, cuti_bersama: 0 },
    });
  return apiFetch(`${PATH}/kelengkapan${kueriKalender({ tahun })}`);
}

export function dampakKalender(seri?: string): Promise<Dampak> {
  if (MODE_MOCK)
    return mockDelay({
      versi: 0,
      siklus_terakhir: null,
      akurasi: null,
      seri: [],
      pergerakan: [],
    });
  return apiFetch(`${PATH}/dampak${kueriKalender({ seri })}`);
}

/** Mengunduh CSV dengan kueri yang sama dengan daftar; nama berkas ditentukan di sini. */
export async function eksporKalender(filter: FilterKalender): Promise<void> {
  if (MODE_MOCK)
    throw new Error("Ekspor Kalender Aceh tersedia setelah backend aktif.");
  const saring = { ...filter, page: undefined, limit: undefined };
  const res = await fetchSesi(
    `${API_BASE}${PATH}/ekspor${kueriKalender(saring)}`,
    {
      credentials: "include",
      headers: { Accept: "text/csv", [HEADER_DATA_ENV]: getLingkunganData() },
    },
  );
  if (!res.ok) {
    const payload = (await res.json().catch(() => undefined)) as
      | { message?: string }
      | undefined;
    throw new ApiError(
      res.status,
      payload?.message ?? `Unduhan gagal (${res.status})`,
      payload,
    );
  }
  const url = URL.createObjectURL(await res.blob());
  Object.assign(document.createElement("a"), {
    href: url,
    download: `kalender-aceh${filter.tahun ? `-${filter.tahun}` : ""}.csv`,
  }).click();
  URL.revokeObjectURL(url);
}
