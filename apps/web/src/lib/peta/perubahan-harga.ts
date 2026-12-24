import type { WilayahMl } from "@/lib/api/ml";
import type { MarkerWilayah } from "./aceh";

/** `harga`: perubahan harga terbit per jendela hari. `neraca`: status pasokan dari neraca pangan yang diimpor. */
export type LapisanPeta = "harga" | "neraca";

export const JENDELA_BAWAAN = 30;

/** Penanda peta dari perubahan harga terbit; wilayah tanpa pasangan harga pada jendela itu tetap "tanpa_data". */
export function markerHarga(
  markers: MarkerWilayah[],
  wilayah: WilayahMl[],
  jendela: number,
): MarkerWilayah[] {
  const per = new Map(
    wilayah.map((w) => [
      w.wilayahKode,
      w.perubahan.find((p) => p.jendela === jendela),
    ]),
  );
  return markers.map((m) => {
    const p = per.get(m.kode);
    return {
      ...m,
      delta: p?.perubahanPct ?? 0,
      komoditas: p?.komoditas ?? "",
      status: p?.status ?? "tanpa_data",
    };
  });
}

/** Jendela hari yang tersedia, urut naik. */
export function jendelaHarga(wilayah: WilayahMl[]): number[] {
  return [
    ...new Set(wilayah.flatMap((w) => w.perubahan.map((p) => p.jendela))),
  ].sort((a, b) => a - b);
}

/**
 * Lapisan bawaan: neraca bila ada isinya, kalau tidak perubahan harga. Tanpa ini peta kosong selama neraca belum
 * diimpor walau harga terbit sudah ada.
 */
export function lapisanBawaan(
  markers: MarkerWilayah[] | undefined,
  adaHarga: boolean,
): LapisanPeta {
  const adaNeraca = markers?.some((m) => m.status !== "tanpa_data") ?? false;
  return adaHarga && !adaNeraca ? "harga" : "neraca";
}
