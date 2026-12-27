/** Isian form tugas lapangan: pemeriksaan, waktu WIB, dan bagian yang berubah. */

import type { TugasKelola, UbahTugas } from "@/lib/api/tugas-kelola";
import type { TipeHarga } from "@/lib/data/types";

export interface IsianTugas {
  judul: string;
  pasar_id: string;
  petugas_ids: string[];
  komoditas: string[];
  tipe: TipeHarga;
  /** `YYYY-MM-DDTHH:mm:ss` menurut WIB, seperti yang diketik. */
  tenggat: string;
}

const WIB_MS = 7 * 3_600_000;

/** RFC 3339 → isian waktu WIB, apa pun zona waktu komputernya. */
export function keIsianWib(iso: string): string {
  return new Date(Date.parse(iso) + WIB_MS).toISOString().slice(0, 19);
}

export function dariIsianWib(isian: string): string | null {
  const ms = Date.parse(`${isian}+07:00`);
  return Number.isNaN(ms) ? null : new Date(ms).toISOString();
}

export function isianAwal(t: TugasKelola | null): IsianTugas {
  return {
    judul: t?.judul ?? "",
    pasar_id: t?.pasarId ?? "",
    petugas_ids: t ? [t.petugasId] : [],
    komoditas: t ? [...t.komoditas] : [],
    tipe: t?.tipe ?? "KONSUMEN",
    tenggat: t ? keIsianWib(t.tenggat) : "",
  };
}

/** Galat per isian. `asal` = tugas yang sedang diubah: tenggatnya boleh lewat selama tidak diganti. */
export function periksaIsian(
  i: IsianTugas,
  asal: TugasKelola | null,
  kini = Date.now(),
): Partial<Record<keyof IsianTugas, string>> {
  const tenggat = dariIsianWib(i.tenggat);
  const tetap = !!asal && i.tenggat === keIsianWib(asal.tenggat);
  return {
    judul: i.judul.trim() ? undefined : "Judul wajib diisi.",
    pasar_id: i.pasar_id ? undefined : "Pilih pasar.",
    petugas_ids: i.petugas_ids.length
      ? undefined
      : "Pilih minimal satu petugas.",
    komoditas: i.komoditas.length
      ? undefined
      : "Pilih minimal satu komoditas.",
    tenggat: !tenggat
      ? "Isi tanggal dan jam tenggat."
      : !tetap && Date.parse(tenggat) <= kini
        ? "Tenggat harus di masa depan."
        : undefined,
  };
}

/** Hanya yang berubah: server menolak perubahan isi tugas yang sudah punya harga. */
export function bedaTugas(asal: TugasKelola, i: IsianTugas): UbahTugas {
  const lama = isianAwal(asal);
  const beda: UbahTugas = {};
  if (i.judul.trim() !== lama.judul) beda.judul = i.judul.trim();
  if (i.pasar_id !== lama.pasar_id) beda.pasar_id = i.pasar_id;
  if (i.tipe !== lama.tipe) beda.tipe = i.tipe;
  if (i.komoditas.join() !== lama.komoditas.join())
    beda.komoditas = i.komoditas;
  if (i.petugas_ids[0] !== asal.petugasId) beda.petugas_id = i.petugas_ids[0];
  if (i.tenggat !== lama.tenggat)
    beda.tenggat = dariIsianWib(i.tenggat) ?? undefined;
  return beda;
}
