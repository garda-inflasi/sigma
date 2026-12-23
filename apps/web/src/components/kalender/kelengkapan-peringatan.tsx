"use client";

import { AlertTriangle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { pesanGalatKalender } from "@/lib/api/kalender";
import { useHakKalender, useKelengkapan } from "@/lib/query/kalender-hooks";
import { DaftarRingkas, tahunIni } from "./bagian";

/** Peringatan kelengkapan kalender tahun depan; server menentukan kapan mulai perlu perhatian. */
export function KelengkapanPeringatan({
  onSalin,
}: {
  onSalin: (dari: number) => void;
}) {
  const tahun = tahunIni() + 1;
  const { kelola } = useHakKalender();
  const { data: k, error } = useKelengkapan(tahun);
  if (error && !k)
    return (
      <p role="alert" className="shrink-0 text-xs text-destructive">
        Kelengkapan kalender {tahun} tidak dapat diperiksa:{" "}
        {pesanGalatKalender(error)}
      </p>
    );
  if (!k?.perlu_perhatian) return null;
  const bagian = [
    { judul: "Belum disetujui", items: k.belum_disetujui },
    { judul: "Masih perkiraan", items: k.perkiraan },
    { judul: "Tanpa dasar hukum", items: k.tanpa_dasar_hukum },
  ].filter((b) => b.items.length > 0);
  const ringkas = [
    k.belum_ada.length > 0 && `${k.belum_ada.length} belum ada`,
    ...bagian.map((b) => `${b.items.length} ${b.judul.toLowerCase()}`),
  ].filter(Boolean);
  return (
    <section
      aria-label={`Kelengkapan kalender ${tahun}`}
      className="flex shrink-0 flex-wrap items-start gap-2 rounded-lg border border-waspada/30 bg-waspada-soft/60 px-3 py-2 text-[13px] dark:bg-waspada/10"
    >
      <AlertTriangle
        className="mt-0.5 size-4 shrink-0 text-waspada-ink dark:text-amber-300"
        aria-hidden
      />
      <details className="min-w-0 flex-1">
        <summary className="cursor-pointer rounded outline-none focus-visible:ring-2 focus-visible:ring-ring">
          <span className="font-medium">Kalender {k.tahun} belum lengkap</span>
          {ringkas.length > 0 && `: ${ringkas.join(", ")}`}
        </summary>
        <div className="scrollbar-thin mt-2 flex max-h-60 flex-col gap-3 overflow-y-auto">
          {k.belum_ada.length > 0 && (
            <div>
              <h3 className="text-xs font-medium text-muted-foreground">
                Belum ada
              </h3>
              <p>{k.belum_ada.map((b) => b.nama).join(", ")}</p>
            </div>
          )}
          {bagian.map((b) => (
            <div key={b.judul}>
              <h3 className="text-xs font-medium text-muted-foreground">
                {b.judul}
              </h3>
              <DaftarRingkas items={b.items} label={b.judul} />
            </div>
          ))}
        </div>
      </details>
      {kelola && k.belum_ada.length > 0 && (
        <Button variant="outline" size="sm" onClick={() => onSalin(tahun - 1)}>
          Salin dari {tahun - 1}
        </Button>
      )}
    </section>
  );
}
