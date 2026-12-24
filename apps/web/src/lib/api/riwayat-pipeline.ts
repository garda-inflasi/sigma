import { MODE_MOCK, apiFetch } from "./client";

export type JenisRiwayat = "LATIH" | "CRAWL";

/** Satu pelatihan ML atau satu dataset yang di-crawl (`GET /v1/ml/riwayat`). */
export interface BarisRiwayat {
  jenis: JenisRiwayat;
  id: string;
  mulai: string;
  selesai: string | null;
  durasi_ms: number | null;
  status: string;
  pemicu: string;
  sumber: string | null;
  dataset: string | null;
  cycle_id: string | null;
  data_sampai: string | null;
  /** Deret yang terbit (LATIH) atau baris baru (CRAWL). */
  jumlah: number;
  /** CRAWL: baris baru per sumber dari seluruh crawl yang dimulai bersamaan. */
  baris_baru_siklus?: Record<string, number> | null;
  pesan: string;
  ringkasan: {
    pemenang?: Record<string, number> | null;
    mape_median?: number | null;
  };
}

export interface HalamanRiwayat {
  items: BarisRiwayat[];
  total: number;
  page: number;
  limit: number;
}

/** Kosong = tidak disaring. */
export interface FilterRiwayat {
  jenis: string;
  status: string;
  pemicu: string;
  sumber: string;
  dari: string;
  sampai: string;
  cari: string;
}

export const FILTER_KOSONG: FilterRiwayat = {
  jenis: "",
  status: "",
  pemicu: "",
  sumber: "",
  dari: "",
  sampai: "",
  cari: "",
};

export function kueriRiwayat(
  filter: FilterRiwayat,
  page: number,
  limit: number,
): string {
  const q = new URLSearchParams({ page: String(page), limit: String(limit) });
  for (const [k, v] of Object.entries(filter)) if (v.trim()) q.set(k, v.trim());
  return q.toString();
}

export async function daftarRiwayat(
  filter: FilterRiwayat,
  page: number,
  limit: number,
): Promise<HalamanRiwayat> {
  if (MODE_MOCK) return { items: [], total: 0, page, limit };
  return apiFetch<HalamanRiwayat>(
    `/v1/ml/riwayat?${kueriRiwayat(filter, page, limit)}`,
  );
}
