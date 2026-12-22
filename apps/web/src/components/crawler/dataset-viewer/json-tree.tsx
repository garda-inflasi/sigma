"use client";

import { ChevronRight } from "lucide-react";
import { useState } from "react";
import { cn } from "@/lib/utils";

/** Jumlah anak yang dirender sekaligus; sisanya dibuka dengan tombol "tampilkan lagi". */
const POTONGAN = 200;

type Wadah = Record<string, unknown> | unknown[];

const adalahWadah = (v: unknown): v is Wadah =>
  typeof v === "object" && v !== null;

function Primitif({ nilai }: { nilai: unknown }) {
  if (nilai === null || nilai === undefined)
    return <span className="text-muted-foreground italic">null</span>;
  if (typeof nilai === "string")
    return (
      <span className="break-all text-emerald-700 dark:text-emerald-300">
        &quot;{nilai}&quot;
      </span>
    );
  if (typeof nilai === "number")
    return (
      <span className="text-sky-700 tabular-nums dark:text-sky-300">
        {String(nilai)}
      </span>
    );
  if (typeof nilai === "boolean")
    return (
      <span className="text-violet-700 dark:text-violet-300">
        {String(nilai)}
      </span>
    );
  return <span>{String(nilai)}</span>;
}

function Kunci({ nama }: { nama: string | number | null }) {
  if (nama === null) return null;
  return (
    <>
      <span
        className={
          typeof nama === "number"
            ? "text-muted-foreground"
            : "text-rose-700 dark:text-rose-300"
        }
      >
        {typeof nama === "number" ? nama : `"${nama}"`}
      </span>
      <span className="text-muted-foreground">: </span>
    </>
  );
}

function Simpul({
  nama,
  nilai,
  kedalaman,
  bukaSampai,
}: {
  nama: string | number | null;
  nilai: unknown;
  kedalaman: number;
  bukaSampai: number;
}) {
  const [buka, setBuka] = useState(kedalaman < bukaSampai);
  const [tampil, setTampil] = useState(POTONGAN);

  if (!adalahWadah(nilai)) {
    return (
      <li className="py-px pl-5">
        <Kunci nama={nama} />
        <Primitif nilai={nilai} />
      </li>
    );
  }

  const larik = Array.isArray(nilai);
  const isi: [string | number, unknown][] = larik
    ? nilai.map((v, i) => [i, v])
    : Object.entries(nilai);
  const [kurungBuka, kurungTutup] = larik ? ["[", "]"] : ["{", "}"];
  const ringkas = larik ? `${isi.length} item` : `${isi.length} kunci`;

  return (
    <li className="py-px">
      <button
        type="button"
        aria-expanded={buka}
        onClick={() => setBuka((b) => !b)}
        className="inline-flex max-w-full items-center gap-0.5 rounded-sm text-left outline-none hover:bg-secondary focus-visible:ring-2 focus-visible:ring-ring/50"
      >
        <ChevronRight
          aria-hidden
          className={cn(
            "size-4 shrink-0 text-muted-foreground transition-transform motion-reduce:transition-none",
            buka && "rotate-90",
          )}
        />
        <span className="min-w-0">
          <Kunci nama={nama} />
          <span className="text-muted-foreground">{kurungBuka}</span>
          {!buka && (
            <span className="text-muted-foreground">
              {isi.length > 0 ? "…" : ""}
              {kurungTutup} <span className="text-[11px]">{ringkas}</span>
            </span>
          )}
        </span>
      </button>
      {buka && (
        <>
          <ul role="group" className="ml-2 border-l border-border/70 pl-2">
            {isi.slice(0, tampil).map(([k, v]) => (
              <Simpul
                key={k}
                nama={k}
                nilai={v}
                kedalaman={kedalaman + 1}
                bukaSampai={bukaSampai}
              />
            ))}
            {isi.length > tampil && (
              <li className="py-1 pl-5">
                <button
                  type="button"
                  className="text-xs font-medium text-primary underline-offset-2 hover:underline focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none"
                  onClick={() => setTampil((t) => t + POTONGAN)}
                >
                  Tampilkan {Math.min(POTONGAN, isi.length - tampil)} lagi dari{" "}
                  {isi.length - tampil}
                </button>
              </li>
            )}
          </ul>
          <span className="pl-5 text-muted-foreground">{kurungTutup}</span>
        </>
      )}
    </li>
  );
}

/**
 * Penampil JSON yang bisa dilipat dengan pewarnaan sintaks. Tiap objek/larik adalah tombol `aria-expanded`, jadi
 * dapat dibuka-tutup dengan Tab lalu Enter atau Spasi. Ubah `key` komponen untuk menerapkan `bukaSampai` yang baru
 * (mis. tombol "Buka semua").
 */
export function JsonTree({
  data,
  bukaSampai = 1,
  label,
  className,
}: {
  data: unknown;
  /** Kedalaman yang terbuka saat tampil; 1 = hanya akar. */
  bukaSampai?: number;
  label: string;
  className?: string;
}) {
  return (
    <ul
      aria-label={label}
      className={cn(
        "font-mono text-xs leading-relaxed text-foreground",
        className,
      )}
    >
      <Simpul nama={null} nilai={data} kedalaman={0} bukaSampai={bukaSampai} />
    </ul>
  );
}
