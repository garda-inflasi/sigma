"use client";

import { useMemo, useState } from "react";
import { Shimmer } from "@/components/garda/shimmer";
import { PanelTitle } from "@/components/garda/page-header";
import { useCan } from "@/lib/auth/session-context";
import type { WilayahMl } from "@/lib/api/ml";
import type { RingkasanEksekutif } from "@/lib/data/types";
import { aliranTersedia, detailDaerah } from "@/lib/peta/pemerataan";
import { JENDELA_BAWAAN, jendelaHarga } from "@/lib/peta/perubahan-harga";
import { usePemerataanInflasi } from "@/lib/query/hooks";
import { AnalisisTetanggaPanel } from "./analisis-tetangga";
import { DampakAgregatPanel } from "./dampak-agregat";
import { DetailDaerahPanel } from "./detail-daerah";
import { PetaDaerah } from "./peta-daerah";
import { PrioritasPerbaikan } from "./prioritas-perbaikan";

/**
 * Tab "Daerah" Ringkasan Dewan Pengarah: prioritas perbaikan, peta/matriks animasi 23 kab/kota beserta rinciannya,
 * dampak agregat kab → provinsi → nasional, dan analisis tetangga & solusi pemerataan.
 *
 * Data utama dari `/v1/dashboard/eksekutif`; tetangga, paket langkah, dan Moran's I dari
 * `/v1/spasial/pemerataan-inflasi` (hanya dimuat bila pengguna punya izin `spasial.lihat`).
 */
export function RingkasanDewan({
  data,
  wilayahMl,
  isLoading,
  awal,
}: {
  data?: RingkasanEksekutif;
  /** Perubahan harga terbit per wilayah sampai siklus pilihan. */
  wilayahMl?: WilayahMl[];
  isLoading?: boolean;
  /** Kab/kota yang dipilih saat pertama tampil; bawaan prioritas teratas. */
  awal?: string;
}) {
  const bolehSpasial = useCan("spasial.lihat");
  const adaDaerah = (data?.daerah?.length ?? 0) > 0;
  const analisis = usePemerataanInflasi("", {
    enabled: bolehSpasial && adaDaerah,
  });
  const [pilihan, setPilihan] = useState<string>();
  const pilih = pilihan ?? awal ?? data?.prioritas?.[0]?.kabupatenKode;

  const detail = useMemo(
    () => (pilih ? detailDaerah(pilih, data, analisis.data) : null),
    [pilih, data, analisis.data],
  );
  const aliran = useMemo(
    () => aliranTersedia(data, analisis.data),
    [data, analisis.data],
  );

  const [pilihanJendela, setPilihanJendela] = useState(JENDELA_BAWAAN);
  const daftarJendela = useMemo(
    () => jendelaHarga(wilayahMl ?? []),
    [wilayahMl],
  );
  const jendela = daftarJendela.includes(pilihanJendela)
    ? pilihanJendela
    : daftarJendela[0];
  const perubahan = useMemo(
    () =>
      jendela === undefined
        ? undefined
        : new Map(
            (wilayahMl ?? []).flatMap((w) => {
              const p = w.perubahan.find((x) => x.jendela === jendela);
              return p ? [[w.wilayahKode, p] as const] : [];
            }),
          ),
    [wilayahMl, jendela],
  );

  if (isLoading || !data)
    return (
      <div className="grid gap-3 lg:grid-cols-12">
        <Shimmer className="h-96 rounded-lg lg:col-span-7" />
        <Shimmer className="h-96 rounded-lg lg:col-span-5" />
      </div>
    );

  if (!adaDaerah)
    return (
      <section className="glass rounded-lg p-3.5">
        <PanelTitle
          title="Peta 23 kab/kota"
          description="Belum ada analisis per kab/kota untuk periode ini. Analisis muncul setelah data harga, neraca, dan model ML terbaru diolah."
        />
      </section>
    );

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="grid gap-3 lg:grid-cols-12">
        <PetaDaerah
          daerah={data.daerah ?? []}
          pilih={pilih}
          onPilih={setPilihan}
          aliran={aliran}
          perubahan={perubahan}
          jendela={jendela}
          daftarJendela={daftarJendela}
          onJendela={setPilihanJendela}
          className="lg:col-span-7"
        />
        <DetailDaerahPanel
          detail={detail}
          perubahan={pilih ? perubahan?.get(pilih) : undefined}
          bolehSpasial={bolehSpasial}
          memuatSpasial={analisis.isLoading}
          galatSpasial={analisis.isError}
          onPilih={setPilihan}
          className="lg:col-span-5 lg:self-start"
        />
      </div>
      {data.dampakAgregat && (
        <DampakAgregatPanel dampak={data.dampakAgregat} daerah={data.daerah} />
      )}
      <div className="grid gap-3 lg:grid-cols-12">
        <PrioritasPerbaikan
          prioritas={data.prioritas ?? []}
          pilih={pilih}
          onPilih={setPilihan}
          className="lg:col-span-5 lg:self-start"
        />
        <AnalisisTetanggaPanel
          analisis={analisis.data}
          daerah={data.daerah}
          ringkas={data.pemerataanRingkas}
          onPilih={setPilihan}
          bolehSpasial={bolehSpasial}
          memuat={analisis.isLoading}
          galat={analisis.isError}
          className="lg:col-span-7 lg:self-start"
        />
      </div>
    </div>
  );
}
