"use client";

import { useMemo } from "react";
import { META_HARGA, META_STATUS } from "@/lib/peta/aceh";
import {
  JENDELA_BAWAAN,
  jendelaHarga,
  lapisanBawaan,
  markerHarga,
  type LapisanPeta,
} from "@/lib/peta/perubahan-harga";
import { useMarkerWilayah } from "./hooks";
import { useLampiranMl, useMlAktif } from "./ml-hooks";

const PATH = "/v1/spasial/wilayah";

/**
 * Penanda 23 kab/kota beserta lapisan yang mewarnainya, dipakai semua peta status wilayah. Selama neraca pasokan
 * kosong, warnanya dari perubahan harga terbit; tanpa ini tiap peta tampil abu-abu walau harganya sudah ada.
 */
export function usePetaWilayah({
  cycleId,
  lapisan: pilihanLapisan,
  jendela: pilihanJendela = JENDELA_BAWAAN,
  opsiMarker,
}: {
  cycleId?: string;
  /** Pilihan pengguna; kosong = bawaan. */
  lapisan?: LapisanPeta;
  jendela?: number;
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
  const daftarJendela = useMemo(() => jendelaHarga(wilayahMl), [wilayahMl]);
  const jendela = daftarJendela.includes(pilihanJendela)
    ? pilihanJendela
    : (daftarJendela[0] ?? JENDELA_BAWAAN);
  const lapisan =
    pilihanLapisan ?? lapisanBawaan(kueri.data, daftarJendela.length > 0);
  const hargaTampil = lapisan === "harga";
  const markers = useMemo(
    () =>
      hargaTampil && kueri.data
        ? markerHarga(kueri.data, wilayahMl, jendela)
        : kueri.data,
    [hargaTampil, kueri.data, wilayahMl, jendela],
  );
  return {
    kueri,
    markers,
    markerNeraca: kueri.data,
    metaStatus: hargaTampil ? META_HARGA : META_STATUS,
    lapisan,
    hargaTampil,
    jendela,
    daftarJendela,
    wilayahMl,
    // Peta menunggu lampiran ML supaya tidak berkedip dari "belum ada data" ke perubahan harga.
    memuat: kueri.isLoading || (lampiran.isLoading && !pilihanLapisan),
  };
}
