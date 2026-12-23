/** Isian formulir peristiwa: nilai awal, validasi, dan pemetaan ke badan `POST`/`PATCH /v1/kalender`. */
import type {
  BadanPeristiwa,
  Cakupan,
  Kategori,
  Kepastian,
  Keparahan,
  Peristiwa,
} from "@/lib/api/kalender";
import type { HasilValidasi } from "@/lib/form/skema";
import { hariIniWib } from "@/lib/ml/forecast";
import { urlAman } from "./tampilan";

/** Kategori yang tidak dapat disetujui tanpa dasar hukum. */
export const WAJIB_REGULASI: readonly Kategori[] = [
  "LIBUR_NASIONAL",
  "CUTI_BERSAMA",
  "LIBUR_DAERAH",
];

export interface IsianPeristiwa {
  seri_kode: string;
  nama: string;
  deskripsi: string;
  kategori: Kategori;
  hari_libur: boolean;
  tanggal_mulai: string;
  tanggal_selesai: string;
  tanggal_hijriah: string;
  kepastian: Kepastian;
  diketahui_pada: string;
  cakupan: Cakupan;
  kabupaten: string[];
  komoditas: string[];
  regulasi_id: string;
  url_sumber: string;
  catatan: string;
  jenis: string;
  keparahan: Keparahan;
  dampak_pasokan: string;
  sumber_data: string;
}

/** "Meugang Ramadan 2027" → `MEUGANG_RAMADAN`: tahun dibuang karena seri menghubungkan kejadian antartahun. */
export function kodeSeri(nama: string): string {
  return nama
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toUpperCase()
    .replace(/\b\d{4}\b(\s*(H|M|HIJRIAH|MASEHI)\b)?/g, " ")
    .replace(/[^A-Z0-9]+/g, "_")
    .replace(/^_+|_+$/g, "")
    .slice(0, 48)
    .replace(/_+$/, "");
}

export function isianAwal(
  p: Peristiwa | null,
  hariIni: string,
  kategori: Kategori = "KEAGAMAAN",
): IsianPeristiwa {
  return {
    seri_kode: p?.seri_kode ?? "",
    nama: p?.nama ?? "",
    deskripsi: p?.deskripsi ?? "",
    kategori: p?.kategori ?? kategori,
    hari_libur: p?.hari_libur ?? false,
    tanggal_mulai: p?.tanggal_mulai ?? "",
    tanggal_selesai: p?.tanggal_selesai ?? "",
    tanggal_hijriah: p?.tanggal_hijriah ?? "",
    kepastian: p?.kepastian ?? "PERKIRAAN",
    diketahui_pada: p?.diketahui_pada ?? hariIni,
    cakupan: p?.cakupan ?? "PROVINSI",
    kabupaten: p?.kabupaten.map((k) => k.kode) ?? [],
    komoditas: p?.komoditas.map((k) => k.kode) ?? [],
    regulasi_id: p?.regulasi?.id ?? "",
    url_sumber: p?.url_sumber ?? "",
    catatan: p?.catatan ?? "",
    jenis: p?.bencana?.jenis ?? "BANJIR",
    keparahan: p?.bencana?.keparahan ?? "SEDANG",
    dampak_pasokan: p?.bencana?.dampak_pasokan ?? "",
    sumber_data: p?.bencana?.sumber_data ?? "",
  };
}

/** Hari libur ditentukan kategori untuk libur resmi (selalu) dan bencana (tidak pernah); null = pilihan pengguna. */
export const liburMenurutKategori = (k: Kategori): boolean | null =>
  WAJIB_REGULASI.includes(k) ? true : k === "BENCANA" ? false : null;

export function validasiPeristiwa(
  i: IsianPeristiwa,
  hariIni = hariIniWib(),
): HasilValidasi {
  const g: Record<string, string> = {};
  if (!i.nama.trim()) g.nama = "Nama wajib diisi.";
  else if (i.nama.trim().length > 160) g.nama = "Nama paling banyak 160 huruf.";
  const seri = i.seri_kode.trim() || kodeSeri(i.nama);
  if (i.nama.trim() && !/^[A-Z0-9_]{1,48}$/.test(seri))
    g.seri_kode =
      "Kode seri memakai huruf besar, angka, dan garis bawah, paling banyak 48.";
  if (!i.tanggal_mulai) g.tanggal_mulai = "Tanggal mulai wajib diisi.";
  if (!i.tanggal_selesai) {
    if (i.kategori !== "BENCANA")
      g.tanggal_selesai =
        "Tanggal selesai wajib diisi. Hanya bencana yang boleh masih berlangsung.";
  } else if (i.tanggal_mulai && i.tanggal_selesai < i.tanggal_mulai)
    g.tanggal_selesai = "Tanggal selesai tidak boleh sebelum tanggal mulai.";
  if (!i.diketahui_pada)
    g.diketahui_pada = "Isi kapan informasi ini diketahui publik.";
  else if (i.diketahui_pada > hariIni)
    g.diketahui_pada = "Tidak boleh di masa depan: isi tanggal diumumkan.";
  else if (i.kategori === "BENCANA" && i.diketahui_pada < i.tanggal_mulai)
    g.diketahui_pada = "Tidak boleh sebelum bencana terjadi.";
  if (i.cakupan === "KABUPATEN" && i.kabupaten.length === 0)
    g.kabupaten = "Pilih paling sedikit satu kabupaten/kota.";
  if (i.url_sumber.trim() && !urlAman(i.url_sumber))
    g.url_sumber = "Tautan harus diawali http:// atau https://.";
  return Object.keys(g).length ? g : null;
}

const atauNull = (s: string) => s.trim() || null;

export function badanPeristiwa(i: IsianPeristiwa): BadanPeristiwa {
  return {
    seri_kode: i.seri_kode.trim() || kodeSeri(i.nama),
    nama: i.nama.trim(),
    deskripsi: i.deskripsi.trim(),
    kategori: i.kategori,
    hari_libur: liburMenurutKategori(i.kategori) ?? i.hari_libur,
    tanggal_mulai: i.tanggal_mulai,
    tanggal_selesai: atauNull(i.tanggal_selesai),
    tanggal_hijriah: atauNull(i.tanggal_hijriah),
    kepastian: i.kepastian,
    diketahui_pada: i.diketahui_pada,
    cakupan: i.cakupan,
    kabupaten: i.cakupan === "KABUPATEN" ? [...i.kabupaten].sort() : [],
    komoditas: [...i.komoditas].sort(),
    regulasi_id: atauNull(i.regulasi_id),
    url_sumber: atauNull(i.url_sumber),
    catatan: i.catatan.trim(),
    bencana:
      i.kategori === "BENCANA"
        ? {
            jenis: i.jenis,
            keparahan: i.keparahan,
            dampak_pasokan: i.dampak_pasokan.trim(),
            sumber_data: i.sumber_data.trim(),
          }
        : null,
  };
}

/** Hanya bidang yang berubah dari isi awal, supaya PATCH tidak menulis ulang bidang yang tidak disentuh. */
export function badanBerubah(
  awal: IsianPeristiwa,
  kini: IsianPeristiwa,
): Partial<BadanPeristiwa> {
  const a = badanPeristiwa(awal);
  return Object.fromEntries(
    Object.entries(badanPeristiwa(kini)).filter(
      ([k, v]) =>
        JSON.stringify(v) !== JSON.stringify(a[k as keyof BadanPeristiwa]),
    ),
  );
}

/** Kolom berkas impor; daftar dipisah `;` dan dasar hukum dirujuk lewat jenis, nomor, dan tahunnya. */
export const KOLOM_IMPOR = {
  wajib: [
    "seri_kode",
    "nama",
    "kategori",
    "hari_libur",
    "tanggal_mulai",
    "tanggal_selesai",
    "kepastian",
    "diketahui_pada",
    "cakupan",
  ],
  opsional: [
    "deskripsi",
    "tanggal_hijriah",
    "kabupaten",
    "komoditas",
    "regulasi_jenis",
    "regulasi_nomor",
    "regulasi_tahun",
    "url_sumber",
    "catatan",
  ],
} as const;
