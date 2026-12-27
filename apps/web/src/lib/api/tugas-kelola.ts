/**
 * Tugas lapangan dari sisi koordinator (izin `tugas.kelola`). Koordinator hanya menjangkau kabupatennya; server yang
 * menentukan cakupannya. Endpoint: GET /v1/lapangan/tugas/saya, GET /v1/lapangan/tugas/penerima,
 * POST /v1/lapangan/tugas, PATCH /v1/lapangan/tugas/{id}.
 */

import { apiFetch, MODE_MOCK } from "@/lib/api/client";
import type { TipeHarga, TugasLapangan } from "@/lib/data/types";
import { toTugasLapangan, type TugasLapanganResponse } from "./lapangan";
import { mockTugas } from "./mock";

export interface TugasKelola extends TugasLapangan {
  petugasId: string;
}

export interface PenerimaTugas {
  id: string;
  nama: string;
  kabupaten_kode: string | null;
}

export interface RencanaTugas {
  judul: string;
  pasar_id: string;
  komoditas: string[];
  tipe: TipeHarga;
  /** RFC 3339. */
  tenggat: string;
}

export interface HasilBuatTugas {
  dibuat: { id: string; petugas_id: string }[];
  /** Petugas yang sudah memegang tugas yang sama. */
  sudah_ada: string[];
}

export interface UbahTugas extends Partial<RencanaTugas> {
  petugas_id?: string;
}

const PATH = "/v1/lapangan/tugas";
const PETUGAS_CONTOH = "petugas-contoh";

function tolakMock(): never {
  throw new Error("Mode data contoh tidak menyimpan tugas.");
}

export async function daftarTugas(): Promise<TugasKelola[]> {
  if (MODE_MOCK) {
    return mockTugas().map((t) => ({ ...t, petugasId: PETUGAS_CONTOH }));
  }
  const semua = await apiFetch<
    (TugasLapanganResponse & { petugas_id: string })[]
  >(`${PATH}/saya`);
  return semua.map((t) => ({
    ...toTugasLapangan(t),
    petugasId: t.petugas_id,
  }));
}

export async function daftarPenerima(): Promise<PenerimaTugas[]> {
  if (MODE_MOCK) {
    return [
      { id: PETUGAS_CONTOH, nama: "Petugas contoh", kabupaten_kode: "1171" },
    ];
  }
  return apiFetch<PenerimaTugas[]>(`${PATH}/penerima`);
}

export async function buatTugas(
  rencana: RencanaTugas & { petugas_ids: string[] },
): Promise<HasilBuatTugas> {
  if (MODE_MOCK) tolakMock();
  return apiFetch<HasilBuatTugas>(PATH, {
    method: "POST",
    body: JSON.stringify(rencana),
  });
}

export async function ubahTugas(id: string, ubahan: UbahTugas): Promise<void> {
  if (MODE_MOCK) tolakMock();
  await apiFetch(`${PATH}/${encodeURIComponent(id)}`, {
    method: "PATCH",
    body: JSON.stringify(ubahan),
  });
}
