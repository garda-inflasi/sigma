"use client";

import { ChevronRight, Wrench } from "lucide-react";
import { motion } from "motion/react";
import { StatusBadge } from "@/components/garda/status-badge";
import type { PrioritasDaerah } from "@/lib/data/types";
import { formatAngka, formatRupiah } from "@/lib/format";
import { fadeUp, stagger } from "@/lib/motion/presets";
import { META_NERACA, formatPersenBertanda } from "@/lib/peta/pemerataan";
import { cn } from "@/lib/utils";

/**
 * "Yang harus segera diperbaiki": kartu bernomor urut prioritas. Memilih kartu memilih daerahnya di peta.
 * `batas` memotong daftar (mis. tiga teratas di tab Ringkasan) dan menampilkan tautan ke daftar lengkap.
 */
export function PrioritasPerbaikan({
  prioritas,
  pilih,
  onPilih,
  batas,
  onLihatSemua,
  className,
}: {
  prioritas: PrioritasDaerah[];
  pilih?: string;
  onPilih: (kode: string) => void;
  batas?: number;
  onLihatSemua?: () => void;
  className?: string;
}) {
  const tampil = batas ? prioritas.slice(0, batas) : prioritas;
  return (
    <section
      aria-labelledby="judul-prioritas"
      className={cn(
        "glass flex min-w-0 flex-col gap-2.5 rounded-lg p-3.5",
        className,
      )}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <h2
            id="judul-prioritas"
            className="text-display-sm font-semibold text-navy-900 dark:text-white"
          >
            Yang harus segera diperbaiki
          </h2>
          <p className="text-xs text-muted-foreground">
            Urut dari tekanan dan risiko tertinggi.
          </p>
        </div>
        {onLihatSemua && (
          <button
            type="button"
            onClick={onLihatSemua}
            className="inline-flex shrink-0 items-center gap-0.5 text-xs font-medium text-data-700 hover:underline dark:text-data-300"
          >
            Peta 23 kab/kota <ChevronRight className="size-3.5" aria-hidden />
          </button>
        )}
      </div>
      {tampil.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          Belum ada daerah prioritas untuk periode ini.
        </p>
      ) : (
        <motion.ol
          aria-label="Daftar prioritas perbaikan"
          variants={stagger(0.05)}
          initial="hidden"
          animate="show"
          className="flex flex-col gap-2"
        >
          {tampil.map((p) => (
            <motion.li
              key={`${p.kabupatenKode}-${p.komoditasKode}`}
              variants={fadeUp}
            >
              <button
                type="button"
                aria-pressed={pilih === p.kabupatenKode}
                onClick={() => onPilih(p.kabupatenKode)}
                className={cn(
                  "flex w-full gap-2.5 rounded-lg border border-border bg-card/70 p-2.5 text-left transition-colors hover:bg-secondary/70 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                  pilih === p.kabupatenKode &&
                    "border-foreground/40 bg-secondary",
                )}
              >
                <span
                  className={cn(
                    "num grid size-7 shrink-0 place-items-center rounded-md text-sm font-bold text-white",
                    p.prioritas <= 3 ? "bg-defisit" : "bg-navy-700",
                  )}
                  aria-label={`Prioritas ${p.prioritas}`}
                >
                  {p.prioritas}
                </span>
                <span className="min-w-0 flex-1 space-y-1">
                  <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                    <span className="font-semibold">{p.kabupatenNama}</span>
                    <span className="text-xs text-muted-foreground">
                      {p.komoditasNama}
                    </span>
                    <span className="num ml-auto text-sm font-semibold text-defisit-ink dark:text-rose-300">
                      {formatPersenBertanda(p.tekananInflasiPct)}
                    </span>
                    <StatusBadge
                      tone={META_NERACA[p.statusNeraca].tone}
                      className="h-5 text-[10px]"
                    >
                      {META_NERACA[p.statusNeraca].label}
                    </StatusBadge>
                  </span>
                  {p.penyebabUtama && (
                    <span className="block text-xs text-muted-foreground">
                      Penyebab: {p.penyebabUtama}
                    </span>
                  )}
                  {p.aksiRekomendasi && (
                    <span className="flex items-start gap-1 text-[13px]">
                      <Wrench
                        className="mt-0.5 size-3.5 shrink-0 text-data-600"
                        aria-hidden
                      />
                      {p.aksiRekomendasi}
                    </span>
                  )}
                  <span className="flex flex-wrap gap-x-3 text-[11px] text-muted-foreground">
                    {p.targetPenurunanInflasiPct !== null && (
                      <span>
                        Target turun{" "}
                        <span className="num font-medium text-foreground">
                          {formatAngka(p.targetPenurunanInflasiPct, 2)} poin %
                        </span>
                      </span>
                    )}
                    {p.estimasiBiayaIntervensi !== null && (
                      <span>
                        Estimasi biaya{" "}
                        <span className="num font-medium text-foreground">
                          {formatRupiah(p.estimasiBiayaIntervensi, {
                            compact: true,
                          })}
                        </span>
                      </span>
                    )}
                  </span>
                </span>
              </button>
            </motion.li>
          ))}
        </motion.ol>
      )}
    </section>
  );
}
