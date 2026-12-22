"use client";

import { ChevronRight, Info } from "lucide-react";
import { useId } from "react";
import { CountUp } from "@/components/motion/count-up";
import type { DaerahEksekutif, DampakAgregat } from "@/lib/data/types";
import { formatBps, formatPp } from "@/lib/peta/pemerataan";
import { cn } from "@/lib/utils";

/**
 * Dampak agregat paket pemerataan sebagai rantai: kab/kota → Provinsi Aceh → andil nasional. Kab → provinsi
 * ditimbang porsi penduduk/konsumsi; provinsi → nasional ditimbang porsi penduduk Aceh. Asumsi selalu tampil.
 */
export function DampakAgregatPanel({
  dampak,
  daerah,
  className,
}: {
  dampak: DampakAgregat;
  daerah?: DaerahEksekutif[];
  className?: string;
}) {
  const id = useId();
  const nama = (kode: string) =>
    daerah?.find((d) => d.kode === kode)?.nama ?? kode;
  const turun = dampak.penurunanInflasiKabPp.filter((d) => d.pp > 0);
  const terbesar = turun.reduce<{ kode: string; pp: number } | null>(
    (a, b) => (!a || b.pp > a.pp ? b : a),
    null,
  );

  return (
    <section
      aria-labelledby={id}
      className={cn(
        "glass flex min-w-0 flex-col gap-2.5 rounded-lg p-3.5",
        className,
      )}
    >
      <div>
        <h2
          id={id}
          className="text-display-sm font-semibold text-navy-900 dark:text-white"
        >
          Dampak agregat pemerataan
        </h2>
        <p className="text-xs text-muted-foreground">
          Estimasi penurunan inflasi bila paket pemerataan dijalankan: kab/kota
          → provinsi → nasional.
        </p>
      </div>
      <ol
        aria-label="Rantai dampak"
        className="grid gap-2 sm:grid-cols-[1fr_auto_1fr_auto_1fr] sm:items-stretch"
      >
        <Kartu
          label="Kab/kota (terbesar)"
          nilai={terbesar?.pp ?? 0}
          format={(n) => formatPp(n)}
          keterangan={
            terbesar
              ? `${nama(terbesar.kode)}; ${turun.length} kab/kota turun (m-t-m)`
              : "Belum ada kab/kota dengan estimasi penurunan"
          }
        />
        <Panah />
        <Kartu
          label="Provinsi Aceh"
          nilai={dampak.penurunanInflasiProvinsiPp}
          format={(n) => formatPp(n, 3)}
          keterangan="Ditimbang bobot konsumsi/penduduk kab/kota"
          utama
        />
        <Panah />
        <Kartu
          label="Andil nasional"
          nilai={dampak.andilNasionalBps}
          format={(n) => formatBps(n)}
          keterangan="Basis poin terhadap inflasi nasional"
        />
      </ol>
      <div className="rounded-md border border-dashed border-border bg-secondary/50 px-2.5 py-2 text-[11px] text-muted-foreground">
        <p className="flex items-center gap-1 font-medium text-foreground">
          <Info className="size-3.5" aria-hidden /> Asumsi & catatan
        </p>
        <ul
          aria-label="Asumsi dampak"
          className="mt-1 list-disc space-y-0.5 pl-4"
        >
          {(dampak.asumsi.length > 0
            ? dampak.asumsi
            : ["Estimasi model; bukan angka resmi BPS."]
          ).map((a) => (
            <li key={a}>{a}</li>
          ))}
        </ul>
      </div>
    </section>
  );
}

function Kartu({
  label,
  nilai,
  format,
  keterangan,
  utama,
}: {
  label: string;
  nilai: number;
  format: (n: number) => string;
  keterangan: string;
  utama?: boolean;
}) {
  return (
    <li
      className={cn(
        "flex min-w-0 flex-col gap-0.5 rounded-lg border border-border bg-card/70 px-3 py-2",
        utama && "border-data-500/40 bg-data-50/60 dark:bg-data-950/30",
      )}
    >
      <span className="text-xs text-muted-foreground">{label}</span>
      <CountUp
        value={nilai}
        onView={false}
        format={format}
        className="text-display-sm font-semibold"
      />
      <span className="text-[11px] text-muted-foreground">{keterangan}</span>
    </li>
  );
}

function Panah() {
  return (
    <li
      aria-hidden
      className="hidden items-center justify-center text-muted-foreground sm:flex"
    >
      <ChevronRight className="size-4" />
    </li>
  );
}
