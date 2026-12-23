import type { WilayahMl } from "@/lib/api/ml";
import type { MarkerWilayah } from "./aceh";

/** `prediksi`: hasil model per horizon. `neraca`: status pasokan dari neraca pangan yang diimpor. */
export type LapisanPeta = "prediksi" | "neraca";

/** Sama dengan jangka proyeksi di analisis per daerah, supaya semua peta bercerita hal yang sama. */
export const HORIZON_BAWAAN = 30;

/** Penanda peta dari prediksi model; wilayah tanpa prediksi pada horizon itu tetap "tanpa_data". */
export function markerPrediksi(
  markers: MarkerWilayah[],
  wilayah: WilayahMl[],
  horizon: number,
): MarkerWilayah[] {
  const per = new Map(
    wilayah.map((w) => [
      w.wilayahKode,
      w.prediksi.find((p) => p.horizon === horizon),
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

/** Horizon yang benar-benar diterbitkan siklus ini, urut naik. */
export function horizonPrediksi(wilayah: WilayahMl[]): number[] {
  return [
    ...new Set(wilayah.flatMap((w) => w.prediksi.map((p) => p.horizon))),
  ].sort((a, b) => a - b);
}

/** Berapa deret yang prediksinya dari model, bukan harga terakhir yang dipertahankan. */
export function asalPrediksi(wilayah: WilayahMl[], horizon: number) {
  let total = 0;
  let model = 0;
  for (const w of wilayah) {
    const p = w.prediksi.find((x) => x.horizon === horizon);
    total += p?.jumlahKomoditas ?? 0;
    model += p?.dariModel ?? 0;
  }
  return { total, model };
}

/**
 * Lapisan bawaan: neraca bila ada isinya, kalau tidak prediksi. Tanpa ini peta kosong selama neraca belum diimpor
 * walau model sudah menerbitkan hasil.
 */
export function lapisanBawaan(
  markers: MarkerWilayah[] | undefined,
  adaPrediksi: boolean,
): LapisanPeta {
  const adaNeraca = markers?.some((m) => m.status !== "tanpa_data") ?? false;
  return adaPrediksi && !adaNeraca ? "prediksi" : "neraca";
}
