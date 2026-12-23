"use client";

import { useMemo } from "react";
import { META_PREDIKSI, META_STATUS } from "@/lib/peta/aceh";
import {
  HORIZON_BAWAAN,
  horizonPrediksi,
  lapisanBawaan,
  markerPrediksi,
  type LapisanPeta,
} from "@/lib/peta/prediksi";
import { useMarkerWilayah } from "./hooks";
import { useLampiranMl, useMlAktif } from "./ml-hooks";

const PATH = "/v1/spasial/wilayah";

/**
 * Penanda 23 kab/kota beserta lapisan yang mewarnainya, dipakai semua peta status wilayah. Selama neraca pasokan
 * kosong, warnanya dari prediksi model; tanpa ini tiap peta tampil abu-abu walau model sudah menerbitkan hasil.
 */
export function usePetaWilayah({
  cycleId,
  lapisan: pilihanLapisan,
  horizon: pilihanHorizon = HORIZON_BAWAAN,
  opsiMarker,
}: {
  cycleId?: string;
  /** Pilihan pengguna; kosong = bawaan. */
  lapisan?: LapisanPeta;
  horizon?: number;
  opsiMarker?: Parameters<typeof useMarkerWilayah>[0];
} = {}) {
  const kueri = useMarkerWilayah(opsiMarker);
  const lampiran = useLampiranMl(PATH, {
    cycleId,
    enabled: useMlAktif() && (opsiMarker?.enabled ?? true),
  });
  const wilayahMl = useMemo(
    () => (lampiran.data?.wilayah?.tersedia ? lampiran.data.wilayah.items : []),
    [lampiran.data],
  );
  const daftarHorizon = useMemo(() => horizonPrediksi(wilayahMl), [wilayahMl]);
  const horizon = daftarHorizon.includes(pilihanHorizon)
    ? pilihanHorizon
    : (daftarHorizon[0] ?? HORIZON_BAWAAN);
  const lapisan =
    pilihanLapisan ?? lapisanBawaan(kueri.data, daftarHorizon.length > 0);
  const prediksiTampil = lapisan === "prediksi";
  const markers = useMemo(
    () =>
      prediksiTampil && kueri.data
        ? markerPrediksi(kueri.data, wilayahMl, horizon)
        : kueri.data,
    [prediksiTampil, kueri.data, wilayahMl, horizon],
  );
  return {
    kueri,
    markers,
    markerNeraca: kueri.data,
    metaStatus: prediksiTampil ? META_PREDIKSI : META_STATUS,
    lapisan,
    prediksiTampil,
    horizon,
    daftarHorizon,
    wilayahMl,
    // Peta menunggu lampiran ML supaya tidak berkedip dari "belum ada data" ke prediksi.
    memuat: kueri.isLoading || (lampiran.isLoading && !pilihanLapisan),
  };
}
