/**
 * Pemetaan katalog sumber data dari representasi API (snake_case) ke model UI.
 * Endpoint: GET /v1/sumber-data, GET /v1/sumber-data/{id}, POST /v1/sumber-data/bulk.
 */

import type { EksekusiSumber, PipelineSumber, SampelSumber, SumberData } from "@/lib/data/types";

export interface SumberDataResponse {
  /** UUID sumber. */
  id: string;
  /** Kode tampilan (ID lama, mis. SRC-BI), unik. */
  kode: string;
  nama: string;
  penyedia: string;
  jenis: string;
  cakupan: string;
  jadwal_cron: string;
  status: string;
  terakhir_jalan: string | null;
  keberhasilan_7h: number | null;
  latensi_ms: number;
  robots_txt_patuh: boolean;
  atribusi: string;
  url_dasar: string | null;
  bisa_dijalankan: boolean;
  keterangan?: string | null;
  last_available_date?: string | null;
  dataset_total?: number;
  dataset_segar?: number;
  dataset_duplikat?: number;
  dataset_dilewati?: number;
  dataset_gagal?: number;
  baris_baru?: number;
  /** Hanya pada GET /v1/sumber-data/{id}. */
  dataset?: DatasetCrawlResponse[];
}

export interface DatasetCrawlResponse {
  sumber: string;
  dataset: string;
  status: DatasetCrawl["status"];
  mulai: string;
  selesai: string | null;
  jumlah_baru: number;
  jumlah_diteruskan: number;
  last_available_date: string | null;
  pesan: string;
  arsip_baris: number | null;
  arsip_pada: string | null;
  arsip_lokasi: string | null;
}

/** Hasil terakhir satu dataset crawler dan letak arsip Parquet-nya. */
export interface DatasetCrawl {
  sumber: string;
  nama: string;
  status: "FRESH" | "SKIPPED_DUPLICATE" | "STALE_CARRIED_FORWARD" | "SKIPPED" | "ERROR";
  selesai: string | null;
  barisBaru: number;
  dataTerakhir: string | null;
  pesan: string;
  arsipBaris: number | null;
  arsipLokasi: string | null;
}

export interface EksekusiResponse {
  /** ID BIGINT ditulis sebagai string desimal. */
  id: string;
  pemicu: EksekusiSumber["pemicu"];
  status: EksekusiSumber["status"];
  mulai: string;
  selesai: string | null;
  durasi_ms: number | null;
  latensi_ms: number | null;
  dokumen: number;
  baris_diambil: number;
  baris_ditolak: number;
  galat: string | null;
  ringkasan: {
    tak_terpetakan?: Record<string, number>;
    tidak_valid?: Record<string, number>;
  };
  duplikat?: number;
  dilewati?: number;
  alasan?: string | null;
}

export interface PipelineResponse {
  bronze: number;
  silver: number;
  gold: number;
  demo: boolean;
  mutu: {
    kelengkapan: number | null;
    akurasi: number | null;
    ketepatan_waktu: number | null;
    konsistensi: number | null;
  };
  crawl_7h?: { segar: number; duplikat: number; diteruskan: number; dilewati: number; gagal: number; baris_baru: number };
  arsip?: { dataset: number; terakhir: string | null };
  last_available_date?: string | null;
}

export interface SampelResponse {
  /** ID BIGINT ditulis sebagai string desimal. */
  id: string;
  kunci_permintaan: string;
  diambil_pada: string;
  ukuran: number;
  cuplikan: string;
}

export type SumberBulkAksi = "jeda" | "lanjutkan";

const STATUS = ["BELUM_AKTIF", "SEHAT", "TERTUNDA", "GAGAL", "DIJEDA", "NONAKTIF"] as const;
const HARI = ["Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu"];

const pad = (n: number) => String(n).padStart(2, "0");
const isAngka = (s: string) => /^\d+$/.test(s);

/**
 * Cron WIB lima kolom → teks Indonesia untuk pola yang dipakai katalog
 * (tiap N menit/jam, harian, mingguan). Pola lain ditampilkan apa adanya.
 */
export function formatJadwal(cron: string): string {
  const f = cron.trim().split(/\s+/);
  if (f.length !== 5) return cron;
  const [menit, jam, tanggal, bulan, hari] = f;
  if (tanggal !== "*" || bulan !== "*") return cron;

  if (jam === "*" && hari === "*") {
    if (menit.startsWith("*/") && isAngka(menit.slice(2)))
      return `Tiap ${menit.slice(2)} menit`;
    if (isAngka(menit)) return "Tiap jam";
  }
  if (
    isAngka(menit) &&
    jam.startsWith("*/") &&
    isAngka(jam.slice(2)) &&
    hari === "*"
  )
    return `Tiap ${jam.slice(2)} jam`;
  if (isAngka(menit) && jam.split(",").every(isAngka)) {
    const waktu = jam
      .split(",")
      .map((j) => `${pad(Number(j))}.${pad(Number(menit))}`)
      .join(", ");
    if (hari === "*") return `Harian ${waktu}`;
    const rentang = /^([0-7])-([0-7])$/.exec(hari);
    if (rentang)
      return `${HARI[Number(rentang[1]) % 7]}–${HARI[Number(rentang[2]) % 7]} ${waktu}`;
    if (isAngka(hari)) return `Mingguan ${HARI[Number(hari) % 7]} ${waktu}`;
  }
  return cron;
}

/** Sumber lengkap dari GET /v1/sumber-data/{id}: baris katalog ditambah kolom yang tidak dibawa daftar. */
export interface SumberDetailData extends SumberData {
  /** Ungkapan cron WIB mentah (jadwal terformat ada di `jadwal`). */
  jadwalCron: string;
  robotsTxtPatuh: boolean;
  atribusi: string;
  urlDasar: string | null;
  /** Hasil terakhir per dataset; kosong untuk sumber tanpa konektor crawler. */
  dataset: DatasetCrawl[];
}

export function toSumberDetail(s: SumberDataResponse): SumberDetailData {
  return {
    ...toSumberData(s),
    jadwalCron: s.jadwal_cron,
    robotsTxtPatuh: s.robots_txt_patuh,
    atribusi: s.atribusi,
    urlDasar: s.url_dasar,
    dataset: (s.dataset ?? []).map((d) => ({
      sumber: d.sumber,
      nama: d.dataset,
      status: d.status,
      selesai: d.selesai,
      barisBaru: d.jumlah_baru,
      dataTerakhir: d.last_available_date,
      pesan: d.pesan,
      arsipBaris: d.arsip_baris,
      arsipLokasi: d.arsip_lokasi,
    })),
  };
}

export function toSumberData(s: SumberDataResponse): SumberData {
  return {
    id: s.id,
    kode: s.kode,
    nama: s.nama,
    penyedia: s.penyedia,
    jenis: s.jenis === "SCRAPER" ? "SCRAPER" : "API",
    cakupan: s.cakupan,
    jadwal: formatJadwal(s.jadwal_cron),
    terakhir: s.terakhir_jalan,
    status: (STATUS as readonly string[]).includes(s.status)
      ? (s.status as SumberData["status"])
      : "BELUM_AKTIF",
    keberhasilan7h: s.keberhasilan_7h,
    latensiMs: s.latensi_ms,
    bisaDijalankan: s.bisa_dijalankan,
    ...(s.keterangan ? { keterangan: s.keterangan } : {}),
    ...(s.dataset_total === undefined
      ? {}
      : {
          dataTerakhir: s.last_available_date ?? null,
          crawl: {
            dataset: s.dataset_total,
            segar: s.dataset_segar ?? 0,
            duplikat: s.dataset_duplikat ?? 0,
            dilewati: s.dataset_dilewati ?? 0,
            gagal: s.dataset_gagal ?? 0,
            barisBaru: s.baris_baru ?? 0,
          },
        }),
  };
}

/** Urut menurun menurut jumlah baris, lalu abjad, agar tampilan stabil. */
const hitungan = (m: Record<string, number> | undefined) =>
  Object.entries(m ?? {}).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));

export function toEksekusi(e: EksekusiResponse): EksekusiSumber {
  return {
    id: e.id,
    pemicu: e.pemicu,
    status: e.status,
    mulai: e.mulai,
    selesai: e.selesai,
    durasiMs: e.durasi_ms,
    latensiMs: e.latensi_ms,
    dokumen: e.dokumen,
    barisDiambil: e.baris_diambil,
    barisDitolak: e.baris_ditolak,
    galat: e.galat,
    takTerpetakan: hitungan(e.ringkasan?.tak_terpetakan).map(([alias, baris]) => ({ alias, baris })),
    tidakValid: hitungan(e.ringkasan?.tidak_valid).map(([alasan, baris]) => ({ alasan, baris })),
    duplikat: e.duplikat ?? 0,
    dilewati: e.dilewati ?? 0,
    alasan: e.alasan ?? null,
  };
}

export function toPipeline(p: PipelineResponse): PipelineSumber {
  return {
    bronze: p.bronze,
    silver: p.silver,
    gold: p.gold,
    demo: p.demo,
    mutu: {
      kelengkapan: p.mutu.kelengkapan,
      akurasi: p.mutu.akurasi,
      ketepatanWaktu: p.mutu.ketepatan_waktu,
      konsistensi: p.mutu.konsistensi,
    },
    ...(p.crawl_7h
      ? {
          crawl7h: {
            segar: p.crawl_7h.segar,
            duplikat: p.crawl_7h.duplikat,
            diteruskan: p.crawl_7h.diteruskan,
            dilewati: p.crawl_7h.dilewati,
            gagal: p.crawl_7h.gagal,
            barisBaru: p.crawl_7h.baris_baru,
          },
        }
      : {}),
    ...(p.arsip ? { arsip: p.arsip } : {}),
    ...(p.last_available_date === undefined ? {} : { dataTerakhir: p.last_available_date }),
  };
}

export function toSampel(s: SampelResponse): SampelSumber {
  return { id: s.id, kunci: s.kunci_permintaan, diambilPada: s.diambil_pada, ukuran: s.ukuran, cuplikan: s.cuplikan };
}
