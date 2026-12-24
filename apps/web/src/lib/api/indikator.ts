/**
 * Katalog indikator, jadwal & validitas data, dan indikator makro untuk Ringkasan Dewan Pengarah.
 *
 * - `GET /v1/indikator` (izin `sumber.lihat`): seluruh indikator yang dipublikasikan crawler (BPS WebAPI dan tabel web
 *   BPS) beserta nilai terakhir dan jadwalnya; filter opsional `sumber`, `kategori`, `status`, `q`.
 * - `GET /v1/indikator/{id}` (izin `sumber.lihat`): satu indikator + deskripsi, seri semua wilayah, riwayat tarik.
 *   `id` berbentuk `<sumber>:<kunci>` (mis. `BPS:ntp`) dan selalu di-URL-encode.
 * - `GET /v1/jadwal-data` (izin `sumber.lihat`): satu baris per (sumber, dataset) yang pernah di-crawl, semua sumber.
 * - `GET /v1/dashboard/eksekutif/makro` (izin `dashboard.eksekutif`): indikator BPS WebAPI dikelompokkan per kategori.
 *
 * Bentuk respons mengikuti kontrak API apa adanya (snake_case). Pemeta di sini toleran: field yang hilang menjadi null
 * atau daftar kosong, supaya respons parsial tidak membuat halaman gagal.
 */
import { formatAngka, formatPersen, formatRupiah } from "@/lib/format";
import { MODE_MOCK, apiFetch, mockDelay } from "./client";
import {
  mockDaftarIndikator,
  mockDetailIndikator,
  mockJadwalData,
  mockMakroEksekutif,
} from "./indikator-mock";

// ── Kosakata ─────────────────────────────────────────────────────────

/** Status jadwal, urut prioritas seperti di API. */
export const STATUS_JADWAL = [
  "TIDAK_AKTIF",
  "BELUM_ADA_DATA",
  "GAGAL",
  "KEDALUWARSA",
  "JATUH_TEMPO",
  "MENUNGGU_SUMBER",
  "VALID",
] as const;
export type StatusJadwal = (typeof STATUS_JADWAL)[number];

export type JenisPerubahan = "POIN" | "PERSEN";

/** Kategori indikator; urutan = urutan kelompok di Ringkasan Dewan. */
export const KATEGORI_INDIKATOR = [
  "INFLASI_HARGA",
  "PERTANIAN",
  "KETENAGAKERJAAN",
  "EKONOMI_REGIONAL",
  "KONSUMSI",
  "SEKTOR_PRIMER",
  "LAINNYA",
] as const;
export type KategoriIndikator = (typeof KATEGORI_INDIKATOR)[number];

export const LABEL_KATEGORI: Record<KategoriIndikator, string> = {
  INFLASI_HARGA: "Inflasi & harga",
  PERTANIAN: "Pertanian & pangan",
  KETENAGAKERJAAN: "Ketenagakerjaan & upah",
  EKONOMI_REGIONAL: "Ekonomi regional",
  KONSUMSI: "Konsumsi rumah tangga",
  SEKTOR_PRIMER: "Sektor primer",
  LAINNYA: "Lainnya",
};

export const labelKategori = (k: string): string =>
  LABEL_KATEGORI[k as KategoriIndikator] ?? hurufAwal(k);

const LABEL_FREKUENSI: Record<string, string> = {
  HARIAN: "Harian",
  MINGGUAN: "Mingguan",
  BULANAN: "Bulanan",
  TRIWULANAN: "Triwulanan",
  SEMESTERAN: "Semesteran",
  TAHUNAN: "Tahunan",
};

export const labelFrekuensi = (f: string | null | undefined): string =>
  f ? (LABEL_FREKUENSI[f] ?? hurufAwal(f)) : "–";

const LABEL_SUMBER: Record<string, string> = {
  BPS: "BPS WebAPI",
  BPS_TABLES: "Tabel web BPS",
  PIHPS: "PIHPS Bank Indonesia",
  BMKG: "BMKG",
  OPEN_METEO: "Open-Meteo",
  DJPK: "DJPK Kemenkeu",
  BAPANAS: "Bapanas",
  SP2KP: "SP2KP Kemendag",
  LAPANGAN: "Entri harga lapangan",
};

export const labelSumber = (s: string): string => LABEL_SUMBER[s] ?? s;

/** Sumber yang tidak bisa ditarik manual: API menolak `POST /v1/ml/crawler/run` untuknya. */
export const SUMBER_TANPA_TARIK_MANUAL = "LAPANGAN";

function hurufAwal(t: string): string {
  const s = t.replaceAll("_", " ").toLowerCase();
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/**
 * Nama tampilan per kunci (dan per nama `indikator` panjang) indikator BPS WebAPI, sesuai tabel kontrak. Dipakai juga
 * oleh blok makro lampiran ML, yang hanya membawa nama `indikator`.
 */
const NAMA_INDIKATOR_BPS: readonly (readonly [
  kunci: string,
  indikator: string,
  nama: string,
])[] = [
  ["inflasi_mtm", "inflasi_month_to_month", "Inflasi bulanan (m-to-m)"],
  ["inflasi_yoy", "inflasi_year_on_year", "Inflasi tahunan (y-on-y)"],
  ["inflasi_ytd", "inflasi_year_to_date", "Inflasi tahun kalender (y-to-d)"],
  ["ihk", "indeks_harga_konsumen", "Indeks Harga Konsumen (2022=100)"],
  [
    "ihk_150",
    "indeks_harga_konsumen_150_kabkota",
    "IHK 150 kab/kota (nasional)",
  ],
  [
    "inflasi_mtm_kota",
    "inflasi_mtm_kota",
    "Inflasi bulanan kota inflasi (m-to-m)",
  ],
  [
    "inflasi_tahunan_kota",
    "inflasi_tahunan_kota",
    "Inflasi setahun kota inflasi (Januari–Desember)",
  ],
  ["ntp", "nilai_tukar_petani", "Nilai Tukar Petani (NTP, 2018=100)"],
  ["produksi_padi", "produksi_padi", "Produksi padi (ton)"],
  ["upah_buruh", "rata_rata_upah_buruh", "Rata-rata upah/gaji bersih buruh"],
  ["tpt", "tingkat_pengangguran_terbuka", "Tingkat pengangguran terbuka (TPT)"],
  [
    "tpak",
    "tingkat_partisipasi_angkatan_kerja",
    "Tingkat partisipasi angkatan kerja (TPAK)",
  ],
  [
    "pdrb_adhb",
    "pdrb_atas_dasar_harga_berlaku",
    "PDRB atas dasar harga berlaku",
  ],
  [
    "pdrb_adhk",
    "pdrb_atas_dasar_harga_konstan",
    "PDRB atas dasar harga konstan",
  ],
  [
    "pertumbuhan_ekonomi",
    "laju_pertumbuhan_pdrb",
    "Laju pertumbuhan ekonomi (PDRB ADHK)",
  ],
  [
    "pengeluaran_per_kapita",
    "pengeluaran_per_kapita_disesuaikan",
    "Pengeluaran per kapita disesuaikan",
  ],
  [
    "pengeluaran_makanan",
    "persentase_pengeluaran_makanan",
    "Persentase pengeluaran makanan",
  ],
  ["produksi_kayu", "produksi_kayu_bulat", "Produksi kayu bulat"],
  [
    "produksi_perikanan",
    "produksi_perikanan_tangkap_laut",
    "Produksi perikanan tangkap laut",
  ],
];

const NAMA_PER_KUNCI = new Map<string, string>(
  NAMA_INDIKATOR_BPS.flatMap(([kunci, indikator, nama]) => [
    [kunci, nama],
    [indikator, nama],
  ]),
);

/** Nama tampilan indikator BPS dari kunci atau nama `indikator`-nya; null bila tidak dikenal. */
export const namaIndikatorBps = (kunciAtauIndikator: string): string | null =>
  NAMA_PER_KUNCI.get(kunciAtauIndikator.trim().toLowerCase()) ?? null;

// ── Bentuk API ───────────────────────────────────────────────────────

/** Kelayakan data satu dataset/indikator: sama di semua endpoint. Tanggal `YYYY-MM-DD` (WIB), waktu ISO-8601 UTC. */
export interface Jadwal {
  status: StatusJadwal;
  wajib_tarik: boolean;
  periode_terakhir: string | null;
  tarik_terakhir: string | null;
  status_tarik_terakhir: string | null;
  tarik_berhasil_terakhir: string | null;
  periode_berikutnya: string | null;
  perkiraan_rilis_berikutnya: string | null;
  berlaku_sampai: string | null;
  tarik_ulang_pada: string | null;
  jadwal_rilis: string | null;
  rekomendasi: string | null;
  sla_hari: number | null;
}

/** Jumlah per status; `indikator` hanya di katalog, `dataset` hanya di jadwal data. */
export interface RingkasanJadwal {
  indikator?: number;
  dataset?: number;
  valid: number;
  menunggu_sumber: number;
  jatuh_tempo: number;
  kedaluwarsa: number;
  gagal: number;
  tidak_aktif: number;
  belum_ada_data: number;
  wajib_tarik: number;
}

/** Tabel asal di BPS. Tabel web BPS (`BPS_TABLES`) hanya punya `judul` dan `url`. URL tidak pernah memuat kunci API. */
export interface TabelSumber {
  domain: string | null;
  var_id: string | null;
  turvar: string | null;
  judul: string | null;
  url: string | null;
}

export interface NilaiTerakhir {
  wilayah_kode: string;
  wilayah_nama: string;
  periode: string;
  nilai: number;
  nilai_sebelumnya: number | null;
  perubahan: number | null;
  jenis_perubahan: JenisPerubahan;
}

export interface IndikatorRingkas {
  /** `<sumber>:<kunci>`, mis. `BPS:ntp`. */
  id: string;
  sumber: string;
  dataset: string;
  kunci: string;
  indikator: string;
  nama: string;
  kategori: string;
  satuan: string;
  frekuensi: string;
  tabel_sumber: TabelSumber | null;
  cakupan_wilayah: string[];
  jumlah_wilayah: number;
  jumlah_observasi: number;
  periode_awal: string | null;
  periode_terakhir: string | null;
  /** Wilayah `11` bila ada, selain itu wilayah pertama; null bila belum ada observasi. */
  nilai_terakhir: NilaiTerakhir | null;
  jadwal: Jadwal;
}

export interface DaftarIndikator {
  dihitung_pada: string | null;
  ringkasan: RingkasanJadwal;
  items: IndikatorRingkas[];
}

export interface TitikSeri {
  periode: string;
  nilai: number;
}

export interface SeriWilayah {
  wilayah_kode: string;
  wilayah_nama: string;
  /** Urut periode naik. */
  titik: TitikSeri[];
}

export interface RiwayatTarik {
  run_id: string;
  mulai: string | null;
  status: string;
  jumlah_baru: number;
  pesan: string | null;
}

export interface IndikatorDetail extends IndikatorRingkas {
  deskripsi: string | null;
  seri: SeriWilayah[];
  /** 10 run terbaru dataset indikator ini. */
  riwayat_tarik: RiwayatTarik[];
}

export interface BarisJadwalData {
  sumber: string;
  dataset: string;
  nama: string;
  frekuensi: string;
  jumlah_indikator: number;
  jadwal: Jadwal;
}

export interface DaftarJadwalData {
  dihitung_pada: string | null;
  ringkasan: RingkasanJadwal;
  /** Urutan dari API: wajib tarik dulu, lalu status, lalu sumber/dataset. */
  items: BarisJadwalData[];
}

/** `JUMLAH_KABKOTA`: nilai provinsi = jumlah kab/kota; `DIHITUNG_DARI_ADHK`: pertumbuhan dari jumlah ADHK kab/kota. */
export type AgregatMakro = "JUMLAH_KABKOTA" | "DIHITUNG_DARI_ADHK";

export interface PembandingMakro {
  wilayah_kode: string;
  nama: string;
  periode: string | null;
  nilai: number;
}

export interface NilaiWilayahMakro {
  wilayah_kode: string;
  wilayah_nama: string;
  periode: string;
  nilai: number;
}

export interface IndikatorEksekutif {
  id: string;
  nama: string;
  satuan: string;
  frekuensi: string;
  wilayah_kode: string;
  periode: string | null;
  nilai: number | null;
  nilai_sebelumnya: number | null;
  perubahan: number | null;
  jenis_perubahan: JenisPerubahan;
  agregat: AgregatMakro | string | null;
  /** Indonesia (`0000`) periode sama; null bila tidak ada. */
  pembanding: PembandingMakro | null;
  /** Maks. 24 titik terbaru wilayah utama, urut naik. */
  tren: TitikSeri[];
  /** Nilai periode terakhir tiap kab/kota, urut nilai turun; kosong bila hanya provinsi. */
  per_wilayah: NilaiWilayahMakro[];
  jadwal: Jadwal;
}

export interface KelompokMakro {
  kategori: string;
  judul: string;
  indikator: IndikatorEksekutif[];
}

export interface MakroEksekutif {
  dihitung_pada: string | null;
  kelompok: KelompokMakro[];
  catatan: string[];
}

export interface FilterIndikator {
  sumber?: string;
  kategori?: string;
  status?: string;
  q?: string;
}

// ── Pemeta toleran ───────────────────────────────────────────────────

type Obj = Record<string, unknown>;
const obj = (v: unknown): Obj =>
  v && typeof v === "object" && !Array.isArray(v) ? (v as Obj) : {};
const teks = (v: unknown): string | null =>
  typeof v === "string" && v.trim() !== "" ? v : null;
const teksWajib = (v: unknown, cadangan = ""): string => teks(v) ?? cadangan;
const angka = (v: unknown): number | null =>
  typeof v === "number" && Number.isFinite(v) ? v : null;
const jumlah = (v: unknown): number => angka(v) ?? 0;
const daftar = <T>(v: unknown, f: (x: unknown) => T | null): T[] =>
  Array.isArray(v) ? v.map(f).filter((x): x is T => x !== null) : [];
const daftarTeks = (v: unknown): string[] =>
  daftar(v, (x) => (typeof x === "string" && x !== "" ? x : null));

/** Jenis perubahan dari API; bila hilang, aturan kontrak: satuan persen → POIN, lainnya → PERSEN. */
export function jenisPerubahan(v: unknown, satuan: string): JenisPerubahan {
  if (v === "POIN" || v === "PERSEN") return v;
  return satuan.trim().toLowerCase() === "persen" ? "POIN" : "PERSEN";
}

export function toJadwal(v: unknown): Jadwal {
  const o = obj(v);
  const status = teks(o.status);
  return {
    status: (status ?? "BELUM_ADA_DATA") as StatusJadwal,
    wajib_tarik: o.wajib_tarik === true,
    periode_terakhir: teks(o.periode_terakhir),
    tarik_terakhir: teks(o.tarik_terakhir),
    status_tarik_terakhir: teks(o.status_tarik_terakhir),
    tarik_berhasil_terakhir: teks(o.tarik_berhasil_terakhir),
    periode_berikutnya: teks(o.periode_berikutnya),
    perkiraan_rilis_berikutnya: teks(o.perkiraan_rilis_berikutnya),
    berlaku_sampai: teks(o.berlaku_sampai),
    tarik_ulang_pada: teks(o.tarik_ulang_pada),
    jadwal_rilis: teks(o.jadwal_rilis),
    rekomendasi: teks(o.rekomendasi),
    sla_hari: angka(o.sla_hari),
  };
}

export function toRingkasanJadwal(v: unknown): RingkasanJadwal {
  const o = obj(v);
  return {
    ...(o.indikator !== undefined ? { indikator: jumlah(o.indikator) } : {}),
    ...(o.dataset !== undefined ? { dataset: jumlah(o.dataset) } : {}),
    valid: jumlah(o.valid),
    menunggu_sumber: jumlah(o.menunggu_sumber),
    jatuh_tempo: jumlah(o.jatuh_tempo),
    kedaluwarsa: jumlah(o.kedaluwarsa),
    gagal: jumlah(o.gagal),
    tidak_aktif: jumlah(o.tidak_aktif),
    belum_ada_data: jumlah(o.belum_ada_data),
    wajib_tarik: jumlah(o.wajib_tarik),
  };
}

function toTabelSumber(v: unknown): TabelSumber | null {
  if (!v || typeof v !== "object") return null;
  const o = obj(v);
  const t: TabelSumber = {
    domain: teks(o.domain),
    var_id: teks(o.var_id),
    turvar: teks(o.turvar),
    judul: teks(o.judul),
    url: teks(o.url),
  };
  return Object.values(t).some((x) => x !== null) ? t : null;
}

function toNilaiTerakhir(v: unknown, satuan: string): NilaiTerakhir | null {
  const o = obj(v);
  const nilai = angka(o.nilai);
  const periode = teks(o.periode);
  if (nilai === null || periode === null) return null;
  const kode = teksWajib(o.wilayah_kode);
  return {
    wilayah_kode: kode,
    wilayah_nama: teks(o.wilayah_nama) ?? namaWilayah(kode),
    periode,
    nilai,
    nilai_sebelumnya: angka(o.nilai_sebelumnya),
    perubahan: angka(o.perubahan),
    jenis_perubahan: jenisPerubahan(o.jenis_perubahan, satuan),
  };
}

export function toIndikatorRingkas(v: unknown): IndikatorRingkas | null {
  const o = obj(v);
  const id = teks(o.id);
  if (!id) return null;
  const satuan = teksWajib(o.satuan);
  const cakupan = daftarTeks(o.cakupan_wilayah);
  return {
    id,
    sumber: teksWajib(o.sumber, id.split(":")[0]),
    dataset: teksWajib(o.dataset),
    kunci: teksWajib(o.kunci, id.split(":").slice(1).join(":")),
    indikator: teksWajib(o.indikator),
    nama: teksWajib(o.nama, id),
    kategori: teksWajib(o.kategori, "LAINNYA"),
    satuan,
    frekuensi: teksWajib(o.frekuensi),
    tabel_sumber: toTabelSumber(o.tabel_sumber),
    cakupan_wilayah: cakupan,
    jumlah_wilayah: angka(o.jumlah_wilayah) ?? cakupan.length,
    jumlah_observasi: jumlah(o.jumlah_observasi),
    periode_awal: teks(o.periode_awal),
    periode_terakhir: teks(o.periode_terakhir),
    nilai_terakhir: toNilaiTerakhir(o.nilai_terakhir, satuan),
    jadwal: toJadwal(o.jadwal),
  };
}

const toTitik = (v: unknown): TitikSeri | null => {
  const o = obj(v);
  const periode = teks(o.periode);
  const nilai = angka(o.nilai);
  return periode && nilai !== null ? { periode, nilai } : null;
};

export function toIndikatorDetail(v: unknown): IndikatorDetail | null {
  const dasar = toIndikatorRingkas(v);
  if (!dasar) return null;
  const o = obj(v);
  return {
    ...dasar,
    deskripsi: teks(o.deskripsi),
    seri: daftar(o.seri, (s) => {
      const x = obj(s);
      const kode = teks(x.wilayah_kode);
      if (!kode) return null;
      return {
        wilayah_kode: kode,
        wilayah_nama: teks(x.wilayah_nama) ?? namaWilayah(kode),
        titik: daftar(x.titik, toTitik),
      };
    }),
    riwayat_tarik: daftar(o.riwayat_tarik, (r) => {
      const x = obj(r);
      const runId = teks(x.run_id);
      if (!runId) return null;
      return {
        run_id: runId,
        mulai: teks(x.mulai),
        status: teksWajib(x.status, "–"),
        jumlah_baru: jumlah(x.jumlah_baru),
        pesan: teks(x.pesan),
      };
    }),
  };
}

export function toDaftarIndikator(v: unknown): DaftarIndikator {
  const o = obj(v);
  return {
    dihitung_pada: teks(o.dihitung_pada),
    ringkasan: toRingkasanJadwal(o.ringkasan),
    items: daftar(o.items, toIndikatorRingkas),
  };
}

export function toDaftarJadwalData(v: unknown): DaftarJadwalData {
  const o = obj(v);
  return {
    dihitung_pada: teks(o.dihitung_pada),
    ringkasan: toRingkasanJadwal(o.ringkasan),
    items: daftar(o.items, (r) => {
      const x = obj(r);
      const sumber = teks(x.sumber);
      const dataset = teks(x.dataset);
      if (!sumber || !dataset) return null;
      return {
        sumber,
        dataset,
        nama: teksWajib(x.nama, dataset),
        frekuensi: teksWajib(x.frekuensi),
        jumlah_indikator: jumlah(x.jumlah_indikator),
        jadwal: toJadwal(x.jadwal),
      };
    }),
  };
}

function toIndikatorEksekutif(v: unknown): IndikatorEksekutif | null {
  const o = obj(v);
  const id = teks(o.id);
  if (!id) return null;
  const satuan = teksWajib(o.satuan);
  const p = obj(o.pembanding);
  const nilaiPembanding = angka(p.nilai);
  return {
    id,
    nama: teksWajib(o.nama, id),
    satuan,
    frekuensi: teksWajib(o.frekuensi),
    wilayah_kode: teksWajib(o.wilayah_kode, "11"),
    periode: teks(o.periode),
    nilai: angka(o.nilai),
    nilai_sebelumnya: angka(o.nilai_sebelumnya),
    perubahan: angka(o.perubahan),
    jenis_perubahan: jenisPerubahan(o.jenis_perubahan, satuan),
    agregat: teks(o.agregat),
    pembanding:
      nilaiPembanding === null
        ? null
        : {
            wilayah_kode: teksWajib(p.wilayah_kode, "0000"),
            nama: teksWajib(p.nama, "Indonesia"),
            periode: teks(p.periode),
            nilai: nilaiPembanding,
          },
    tren: daftar(o.tren, toTitik),
    per_wilayah: daftar(o.per_wilayah, (w) => {
      const x = obj(w);
      const kode = teks(x.wilayah_kode);
      const nilai = angka(x.nilai);
      if (!kode || nilai === null) return null;
      return {
        wilayah_kode: kode,
        wilayah_nama: teks(x.wilayah_nama) ?? namaWilayah(kode),
        periode: teksWajib(x.periode),
        nilai,
      };
    }),
    jadwal: toJadwal(o.jadwal),
  };
}

export function toMakroEksekutif(v: unknown): MakroEksekutif {
  const o = obj(v);
  return {
    dihitung_pada: teks(o.dihitung_pada),
    kelompok: daftar(o.kelompok, (k) => {
      const x = obj(k);
      const kategori = teksWajib(x.kategori, "LAINNYA");
      return {
        kategori,
        judul: teks(x.judul) ?? labelKategori(kategori),
        indikator: daftar(x.indikator, toIndikatorEksekutif),
      };
    }).filter((k) => k.indikator.length > 0),
    catatan: daftarTeks(o.catatan),
  };
}

// ── Klien ────────────────────────────────────────────────────────────

export const PATH_INDIKATOR = "/v1/indikator";
export const PATH_JADWAL_DATA = "/v1/jadwal-data";
export const PATH_MAKRO_EKSEKUTIF = "/v1/dashboard/eksekutif/makro";

/** `/v1/indikator` dengan filter yang terisi saja (nilai kosong tidak dikirim). */
export function pathDaftarIndikator(filter: FilterIndikator = {}): string {
  const q = new URLSearchParams();
  for (const k of ["sumber", "kategori", "status", "q"] as const) {
    const v = filter[k]?.trim();
    if (v) q.set(k, v);
  }
  const s = q.toString();
  return s ? `${PATH_INDIKATOR}?${s}` : PATH_INDIKATOR;
}

/** `id` mengandung `:` (dan bisa mengandung karakter lain); selalu di-encode sebagai satu segmen path. */
export const pathDetailIndikator = (id: string): string =>
  `${PATH_INDIKATOR}/${encodeURIComponent(id)}`;

export async function daftarIndikator(
  filter: FilterIndikator = {},
): Promise<DaftarIndikator> {
  if (MODE_MOCK)
    return mockDelay(() => toDaftarIndikator(mockDaftarIndikator(filter)));
  return toDaftarIndikator(
    await apiFetch<unknown>(pathDaftarIndikator(filter)),
  );
}

export async function detailIndikator(id: string): Promise<IndikatorDetail> {
  const raw = MODE_MOCK
    ? await mockDelay(() => mockDetailIndikator(id))
    : await apiFetch<unknown>(pathDetailIndikator(id));
  const detail = toIndikatorDetail(raw);
  if (!detail) throw new Error("Respons detail indikator tidak lengkap.");
  return detail;
}

export async function jadwalData(): Promise<DaftarJadwalData> {
  if (MODE_MOCK) return mockDelay(() => toDaftarJadwalData(mockJadwalData()));
  return toDaftarJadwalData(await apiFetch<unknown>(PATH_JADWAL_DATA));
}

/** Header `X-Garda-Data-Env` ikut terkirim lewat `apiFetch`; isi makro sama di kedua mode (tidak ada baris DEMO). */
export async function makroEksekutif(): Promise<MakroEksekutif> {
  if (MODE_MOCK) return mockDelay(() => toMakroEksekutif(mockMakroEksekutif()));
  return toMakroEksekutif(await apiFetch<unknown>(PATH_MAKRO_EKSEKUTIF));
}

// ── Format tampilan ──────────────────────────────────────────────────

const BULAN_TAHUN = new Intl.DateTimeFormat("id-ID", {
  month: "short",
  year: "numeric",
  timeZone: "UTC",
});
const TANGGAL = new Intl.DateTimeFormat("id-ID", {
  day: "numeric",
  month: "short",
  year: "numeric",
  timeZone: "UTC",
});
const ROMAWI = ["I", "II", "III", "IV"];

/** Tanggal bisnis `YYYY-MM-DD` tanpa geser zona waktu; null bila bukan tanggal. */
function tanggalUtc(t: string | null | undefined): Date | null {
  if (!t) return null;
  const d = new Date(`${t.slice(0, 10)}T00:00:00Z`);
  return Number.isNaN(d.getTime()) ? null : d;
}

/** `2026-12-05` → "5 Des 2026"; "–" bila kosong. */
export function labelTanggal(t: string | null | undefined): string {
  const d = tanggalUtc(t);
  return d ? TANGGAL.format(d) : (t ?? "–");
}

/**
 * Label periode menurut frekuensi data: bulanan "Nov 2026", tahunan "2025", triwulanan "Tw III 2026", harian
 * "5 Des 2026". Frekuensi lain memakai bulan dan tahun.
 */
export function labelPeriode(
  periode: string | null | undefined,
  frekuensi?: string | null,
): string {
  const d = tanggalUtc(periode);
  if (!d) return periode ?? "–";
  switch (frekuensi) {
    case "TAHUNAN":
      return String(d.getUTCFullYear());
    case "TRIWULANAN":
      return `Tw ${ROMAWI[Math.floor(d.getUTCMonth() / 3)]} ${d.getUTCFullYear()}`;
    case "HARIAN":
      return TANGGAL.format(d);
    default:
      return BULAN_TAHUN.format(d);
  }
}

/** "±5 Jan 2027": tanggal rilis selalu perkiraan. */
export const labelRilisBerikutnya = (
  j: Pick<Jadwal, "perkiraan_rilis_berikutnya">,
): string =>
  j.perkiraan_rilis_berikutnya
    ? `±${labelTanggal(j.perkiraan_rilis_berikutnya)}`
    : "–";

const SATUAN_TAMPIL: Record<string, string> = {
  persen: "%",
  indeks: "indeks",
  m3: "m³",
  "Rp/bulan": "per bulan",
};

/** Angka dan satuan untuk ditampilkan terpisah (angka besar, satuan kecil). */
export function formatNilaiIndikator(
  nilai: number,
  satuan: string,
): { angka: string; satuan: string } {
  const s = satuan.trim();
  if (s.toLowerCase() === "persen")
    return { angka: formatAngka(nilai, 2), satuan: "%" };
  if (s === "Rp/bulan")
    return { angka: formatRupiah(nilai), satuan: SATUAN_TAMPIL[s] };
  const digit =
    s.toLowerCase() === "indeks" ? 2 : Math.abs(nilai) >= 1000 ? 0 : 2;
  const angkaTeks = nilai.toLocaleString("id-ID", {
    minimumFractionDigits: s.toLowerCase() === "indeks" ? 2 : 0,
    maximumFractionDigits: digit,
  });
  return { angka: angkaTeks, satuan: SATUAN_TAMPIL[s] ?? s };
}

/** Nilai beserta satuannya dalam satu teks, mis. "2,31%", "128,92 indeks", "Rp3.123.456 per bulan". */
export function teksNilaiIndikator(
  nilai: number | null,
  satuan: string,
): string {
  if (nilai === null) return "–";
  const f = formatNilaiIndikator(nilai, satuan);
  if (!f.satuan) return f.angka;
  return f.satuan === "%" ? `${f.angka}%` : `${f.angka} ${f.satuan}`;
}

/**
 * Perubahan terhadap periode sebelumnya. POIN (satuan persen): selisih poin, mis. "+0,12 poin". PERSEN (satuan lain):
 * persen perubahan, mis. "−1,20%". `arah` untuk ikon; `kalimat` untuk pembaca layar dan tooltip.
 */
export function teksPerubahan(
  perubahan: number | null,
  jenis: JenisPerubahan,
): { teks: string; arah: "naik" | "turun" | "tetap"; kalimat: string } | null {
  if (perubahan === null) return null;
  const arah = perubahan > 0 ? "naik" : perubahan < 0 ? "turun" : "tetap";
  const teksAngka =
    jenis === "POIN"
      ? `${perubahan > 0 ? "+" : perubahan < 0 ? "−" : ""}${formatAngka(Math.abs(perubahan), 2)} poin`
      : formatPersen(perubahan, { digits: 2, signed: true });
  const besaran =
    jenis === "POIN"
      ? `${formatAngka(Math.abs(perubahan), 2)} poin`
      : formatPersen(Math.abs(perubahan), { digits: 2 });
  const kalimat =
    arah === "tetap"
      ? "Tidak berubah dari periode sebelumnya"
      : `${arah === "naik" ? "Naik" : "Turun"} ${besaran} dari periode sebelumnya`;
  return { teks: teksAngka, arah, kalimat };
}

const NAMA_WILAYAH_KHUSUS: Record<string, string> = {
  "0000": "Indonesia",
  "11": "Provinsi Aceh",
};

/** Nama wilayah cadangan bila API tidak mengirim nama. */
export const namaWilayah = (kode: string): string =>
  NAMA_WILAYAH_KHUSUS[kode] ?? kode;

/** "Indonesia, Provinsi Aceh, 23 kab/kota" (+ "N wilayah lain" untuk kode di luar Aceh, mis. IHK 150 kota). */
export function ringkasCakupan(kode: readonly string[]): string {
  if (kode.length === 0) return "–";
  const bagian: string[] = [];
  if (kode.includes("0000")) bagian.push("Indonesia");
  if (kode.includes("11")) bagian.push("Provinsi Aceh");
  const kabKota = kode.filter((k) => /^11\d{2}$/.test(k)).length;
  if (kabKota > 0) bagian.push(`${formatAngka(kabKota)} kab/kota`);
  const lain = kode.filter(
    (k) => k !== "0000" && k !== "11" && !/^11\d{2}$/.test(k),
  ).length;
  if (lain > 0) bagian.push(`${formatAngka(lain)} wilayah lain`);
  return bagian.join(", ");
}

const KETERANGAN_AGREGAT: Record<AgregatMakro, string> = {
  JUMLAH_KABKOTA:
    "Nilai provinsi = jumlah kab/kota periode lengkap terakhir; BPS tidak menerbitkan baris provinsi di tabel ini.",
  DIHITUNG_DARI_ADHK:
    "Dihitung dari jumlah PDRB ADHK kab/kota (y-on-y); BPS tidak menerbitkan baris provinsi di tabel ini.",
};

/** Catatan kaki nilai agregat; null bila nilai langsung dari BPS. */
export function keteranganAgregat(agregat: string | null): string | null {
  if (!agregat) return null;
  return (
    KETERANGAN_AGREGAT[agregat as AgregatMakro] ?? `Nilai agregat (${agregat}).`
  );
}
