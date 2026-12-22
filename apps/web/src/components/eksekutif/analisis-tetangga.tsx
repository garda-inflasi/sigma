"use client";

import { ArrowRight, Ship } from "lucide-react";
import { useId } from "react";
import { StatusBadge } from "@/components/garda/status-badge";
import type {
  AliranPemerataan,
  AnalisisPemerataan,
  DaerahEksekutif,
  PemerataanRingkas,
} from "@/lib/data/types";
import { formatAngka, formatRupiah } from "@/lib/format";
import {
  META_KATEGORI,
  URUTAN_KATEGORI,
  kelompokKategori,
} from "@/lib/peta/pemerataan";
import { cn } from "@/lib/utils";

/**
 * Analisis tetangga & solusi pemerataan: Moran's I global (apakah tekanan inflasi mengelompok), pembagian kab/kota
 * per peran spasial, dan aliran redistribusi teratas.
 */
export function AnalisisTetanggaPanel({
  analisis,
  daerah,
  ringkas,
  onPilih,
  bolehSpasial,
  memuat,
  galat = false,
  className,
}: {
  analisis?: AnalisisPemerataan;
  daerah?: DaerahEksekutif[];
  ringkas?: PemerataanRingkas | null;
  onPilih: (kode: string) => void;
  bolehSpasial: boolean;
  memuat: boolean;
  galat?: boolean;
  className?: string;
}) {
  const id = useId();
  const kategori = kelompokKategori(daerah, analisis);
  const aliran: AliranPemerataan[] =
    analisis && analisis.aliran.length > 0
      ? [...analisis.aliran]
          .sort((a, b) => b.volumeTon - a.volumeTon)
          .slice(0, 5)
      : (ringkas?.aliranTeratas ?? []);
  const totalVolume =
    ringkas?.totalVolumeTon ??
    analisis?.aliran.reduce((s, a) => s + a.volumeTon, 0) ??
    0;
  const totalBiaya =
    ringkas?.totalBiayaRp ??
    analisis?.aliran.reduce((s, a) => s + a.biayaRp, 0) ??
    0;
  const moran = analisis?.moranGlobal ?? null;

  return (
    <section
      aria-labelledby={id}
      className={cn(
        "glass flex min-w-0 flex-col gap-3 rounded-lg p-3.5",
        className,
      )}
    >
      <div>
        <h2
          id={id}
          className="text-display-sm font-semibold text-navy-900 dark:text-white"
        >
          Analisis tetangga & solusi pemerataan
        </h2>
        <p className="text-xs text-muted-foreground">
          Daerah surplus terdekat dipasangkan dengan daerah defisit memakai
          waktu tempuh jalan dan kapal.
        </p>
      </div>

      <div className="rounded-lg border border-border bg-card/60 p-2.5">
        <h3 className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
          Indeks Moran global
        </h3>
        {moran ? (
          <div className="mt-1 space-y-1.5">
            <p className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5">
              <span
                className="num text-display-sm font-semibold"
                aria-label={`Moran's I ${formatAngka(moran.nilai, 3)}`}
              >
                I = {formatAngka(moran.nilai, 3)}
              </span>
              <span className="num text-xs text-muted-foreground">
                z = {formatAngka(moran.z, 2)} · p ≈{" "}
                {formatAngka(moran.pKira, 3)}
              </span>
            </p>
            <SkalaMoran nilai={moran.nilai} />
            {moran.interpretasi && (
              <p className="text-[13px]">{moran.interpretasi}</p>
            )}
          </div>
        ) : (
          <p className="mt-1 text-xs text-muted-foreground">
            {!bolehSpasial
              ? "Butuh izin melihat data spasial."
              : memuat
                ? "Memuat analisis spasial…"
                : galat
                  ? "Analisis spasial gagal dimuat; coba lagi beberapa saat."
                  : "Belum ada analisis spasial untuk periode ini."}
          </p>
        )}
      </div>

      <div className="grid gap-2 sm:grid-cols-2">
        {URUTAN_KATEGORI.map((k) => (
          <div
            key={k}
            className="rounded-lg border border-border bg-card/60 p-2.5"
          >
            <div className="flex items-center justify-between gap-2">
              <StatusBadge tone={META_KATEGORI[k].tone}>
                {META_KATEGORI[k].label}
              </StatusBadge>
              <span className="num text-sm font-semibold">
                {kategori[k].length}
              </span>
            </div>
            <p className="mt-1 text-[11px] text-muted-foreground">
              {META_KATEGORI[k].arti}
            </p>
            {kategori[k].length > 0 && (
              <ul
                aria-label={`Kab/kota ${META_KATEGORI[k].label}`}
                className="mt-1.5 flex flex-wrap gap-1"
              >
                {kategori[k].map((w) => (
                  <li key={w.kode}>
                    <button
                      type="button"
                      onClick={() => onPilih(w.kode)}
                      className="rounded-md border border-border bg-secondary/70 px-1.5 py-0.5 text-[11px] hover:bg-secondary"
                    >
                      {w.nama}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ))}
      </div>

      <div>
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h3 className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
            Aliran teratas
          </h3>
          {aliran.length > 0 && (
            <span className="num text-[11px] text-muted-foreground">
              Total {formatAngka(totalVolume, 1)} ton ·{" "}
              {formatRupiah(totalBiaya, { compact: true })}
            </span>
          )}
        </div>
        {aliran.length === 0 ? (
          <p className="mt-1 text-xs text-muted-foreground">
            Belum ada usulan aliran surplus → defisit.
          </p>
        ) : (
          <ol
            aria-label="Aliran pemerataan teratas"
            className="mt-1 divide-y divide-border rounded-md border border-border"
          >
            {aliran.map((a) => (
              <li key={`${a.asalKode}-${a.tujuanKode}-${a.komoditasKode}`}>
                <button
                  type="button"
                  onClick={() => onPilih(a.tujuanKode)}
                  className="flex w-full flex-wrap items-center gap-x-2 gap-y-0.5 px-2.5 py-1.5 text-left text-[13px] hover:bg-secondary/60"
                >
                  <span className="flex min-w-0 items-center gap-1.5 font-medium">
                    {a.asalNama}
                    <ArrowRight
                      className="size-3.5 shrink-0 text-muted-foreground"
                      aria-label="ke"
                    />
                    {a.tujuanNama}
                    {a.moda !== "DARAT" && (
                      <Ship
                        className="size-3.5 text-muted-foreground"
                        aria-label="dengan kapal"
                      />
                    )}
                  </span>
                  <span className="num ml-auto text-xs text-muted-foreground">
                    {a.komoditasNama} · {formatAngka(a.volumeTon, 1)} ton ·{" "}
                    {formatAngka(a.jamTempuh, 1)} jam ·{" "}
                    {formatRupiah(a.biayaRp, { compact: true })}
                  </span>
                </button>
              </li>
            ))}
          </ol>
        )}
      </div>

      {analisis && analisis.metode.length > 0 && (
        <details className="text-[11px] text-muted-foreground">
          <summary className="cursor-pointer font-medium text-foreground">
            Metode
          </summary>
          <dl className="mt-1 space-y-0.5">
            {analisis.metode.map((m) => (
              <div key={m.kunci} className="flex gap-1">
                <dt className="shrink-0 capitalize">
                  {m.kunci.replaceAll("_", " ")}:
                </dt>
                <dd className="min-w-0 break-words">{m.nilai}</dd>
              </div>
            ))}
          </dl>
        </details>
      )}
    </section>
  );
}

/** Garis −1 … +1 dengan penanda nilai I; kanan = mengelompok, kiri = menyebar. */
function SkalaMoran({ nilai }: { nilai: number }) {
  const posisi = Math.min(100, Math.max(0, ((nilai + 1) / 2) * 100));
  return (
    <div aria-hidden className="space-y-0.5">
      <div className="relative h-2 rounded-full bg-gradient-to-r from-sky-300 via-slate-200 to-rose-400 dark:via-slate-600">
        <span
          className="absolute top-1/2 size-3 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-card bg-foreground"
          style={{ left: `${posisi}%` }}
        />
      </div>
      <div className="flex justify-between text-[10px] text-muted-foreground">
        <span>−1 menyebar</span>
        <span>0 acak</span>
        <span>+1 mengelompok</span>
      </div>
    </div>
  );
}
