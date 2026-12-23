"use client";

import { useMemo } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import { PanelTitle } from "@/components/garda/page-header";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Shimmer } from "@/components/garda/shimmer";
import { ringkasNeraca, type NeracaWilayah } from "@/lib/api/spasial";
import { formatAngka } from "@/lib/format";
import {
  formatTonBertanda,
  keteranganPerkiraan,
} from "@/lib/peta/neraca-perkiraan";
import { useNeracaWilayah } from "@/lib/query/hooks";
import { cn } from "@/lib/utils";
import { useFilterOperasional } from "./use-filter-operasional";

/** Neraca per komoditas dalam cakupan filter: selisih total, dan jumlah daerah yang kekurangan. */
export function OpsNeracaCard({ className }: { className?: string } = {}) {
  const { saringan } = useFilterOperasional();
  const { data, isLoading, error, refetch } = useNeracaWilayah("");
  const baris = useMemo(() => {
    const per = new Map<string, NeracaWilayah[]>();
    for (const n of data ?? []) {
      if (saringan.kabupatenKode && n.kabupatenKode !== saringan.kabupatenKode) continue;
      if (saringan.komoditasKode && n.komoditasKode !== saringan.komoditasKode) continue;
      per.set(n.komoditasKode, [...(per.get(n.komoditasKode) ?? []), n]);
    }
    return [...per.values()]
      .map((isi) => ({ kode: isi[0].komoditasKode, nama: isi[0].komoditas, ...ringkasNeraca(isi) }))
      .sort((a, b) => a.surplusTon - a.defisitTon - (b.surplusTon - b.defisitTon));
  }, [data, saringan.kabupatenKode, saringan.komoditasKode]);

  return (
    <section className={cn("glass flex w-full flex-col rounded-lg p-3.5 lg:max-h-full lg:min-h-0", className)}>
      <PanelTitle
        title="Neraca pasokan"
        description={keteranganPerkiraan(data, true) ?? "Surplus dan defisit pasokan, periode terbaru"}
      />
      <div className="scrollbar-thin mt-2 lg:min-h-0 lg:overflow-y-auto">
        {isLoading ? (
          <Shimmer className="h-40 w-full" />
        ) : !data ? (
          <PanelGalat judul="Neraca pasokan gagal dimuat" error={error} onCoba={() => void refetch()} />
        ) : baris.length === 0 ? (
          <EmptyState title="Belum ada neraca untuk pilihan ini." className="py-6" />
        ) : (
          <ul className="divide-y divide-border text-sm">
            {baris.map((b) => {
              const selisih = b.surplusTon - b.defisitTon;
              return (
                <li key={b.kode} className="flex items-center justify-between gap-3 py-2">
                  <span className="min-w-0">
                    <span className="block truncate font-medium">{b.nama}</span>
                    {!saringan.kabupatenKode && (
                      <span className="block text-xs text-muted-foreground">
                        {formatAngka(b.jumlahDefisit)} wilayah defisit, {formatAngka(b.jumlahSurplus)} surplus
                      </span>
                    )}
                  </span>
                  <span
                    className={cn(
                      "num shrink-0 font-semibold",
                      selisih < 0 ? "text-defisit-ink dark:text-rose-300" : "text-foreground",
                    )}
                  >
                    {formatTonBertanda(selisih)}
                  </span>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </section>
  );
}
