"use client";

import { ChevronsDownUp, ChevronsUpDown, Copy, FileDown } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { EmptyState } from "@/components/garda/empty-state";
import { PanelGalat } from "@/components/garda/panel-galat";
import { TableSkeleton } from "@/components/garda/shimmer";
import { Button } from "@/components/ui/button";
import type { PratinjauDataset } from "@/lib/api/crawler-dataset";
import { formatAngka } from "@/lib/format";
import { cn } from "@/lib/utils";
import { JsonTree } from "./json-tree";
import { namaBerkas } from "./util";

/** Salin teks ke papan klip dan beri tahu hasilnya. */
export async function salinTeks(teks: string, label: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(teks);
    toast.success(`${label} disalin.`);
  } catch {
    toast.error("Gagal menyalin ke papan klip.");
  }
}

/** Unduh teks sebagai berkas di peramban. */
export function unduhTeks(
  teks: string,
  nama: string,
  tipe = "application/json",
): void {
  const url = URL.createObjectURL(
    new Blob([teks], { type: `${tipe};charset=utf-8` }),
  );
  const a = Object.assign(document.createElement("a"), {
    href: url,
    download: nama,
  });
  a.click();
  URL.revokeObjectURL(url);
}

type Dokumen = "baris" | "manifest";

export function PanelJson({
  data,
  isLoading,
  error,
  onCoba,
}: {
  data: PratinjauDataset | undefined;
  isLoading: boolean;
  error: unknown;
  onCoba: () => void;
}) {
  const [dokumen, setDokumen] = useState<Dokumen>("baris");
  // Mengganti versi memasang ulang pohon dengan kedalaman terbuka yang baru.
  const [tampilan, setTampilan] = useState({ versi: 0, buka: 1 });

  if (isLoading) return <TableSkeleton rows={8} cols={3} />;
  if (error && !data)
    return (
      <PanelGalat
        judul="Isi dataset gagal dimuat"
        error={error}
        onCoba={onCoba}
      />
    );
  if (!data) return <EmptyState title="Pilih run untuk melihat isinya" />;

  const isi =
    dokumen === "baris"
      ? data.raw_json.baris
      : { meta: data.meta, manifest: data.raw_json.manifest ?? null };
  const teks = () => JSON.stringify(isi, null, 2);
  const nama = `${namaBerkas("dataset", data.meta.sumber, data.meta.dataset, data.meta.run_id, dokumen === "baris" ? `halaman-${data.halaman.page}` : "manifest")}.json`;

  const pilihan: { nilai: Dokumen; label: string }[] = [
    {
      nilai: "baris",
      label: `Baris halaman ini (${formatAngka(data.raw_json.baris.length)})`,
    },
    { nilai: "manifest", label: "Manifest & metadata run" },
  ];

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2.5">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
        <div
          role="group"
          aria-label="Dokumen JSON"
          className="inline-flex rounded-lg bg-muted p-0.5"
        >
          {pilihan.map((p) => (
            <button
              key={p.nilai}
              type="button"
              aria-pressed={dokumen === p.nilai}
              onClick={() => {
                setDokumen(p.nilai);
                setTampilan((t) => ({
                  versi: t.versi + 1,
                  buka: p.nilai === "manifest" ? 2 : 1,
                }));
              }}
              className={cn(
                "rounded-md px-2.5 py-1 text-xs font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50",
                dokumen === p.nilai &&
                  "bg-background text-foreground shadow-sm",
              )}
            >
              {p.label}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="h-8 px-2 text-xs"
            onClick={() =>
              setTampilan((t) => ({
                versi: t.versi + 1,
                buka: Number.POSITIVE_INFINITY,
              }))
            }
          >
            <ChevronsUpDown className="mr-1 size-3.5" />
            Buka semua
          </Button>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="h-8 px-2 text-xs"
            onClick={() =>
              setTampilan((t) => ({ versi: t.versi + 1, buka: 1 }))
            }
          >
            <ChevronsDownUp className="mr-1 size-3.5" />
            Tutup semua
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-8 px-2.5 text-xs"
            onClick={() => void salinTeks(teks(), "JSON")}
          >
            <Copy className="mr-1 size-3.5" />
            Salin JSON
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-8 px-2.5 text-xs"
            onClick={() => {
              unduhTeks(teks(), nama);
              toast.success("Berkas JSON diunduh.");
            }}
          >
            <FileDown className="mr-1 size-3.5" />
            Unduh JSON
          </Button>
        </div>
      </div>
      <div
        role="region"
        aria-label="Isi JSON"
        tabIndex={0}
        className="scrollbar-thin min-h-0 flex-1 overflow-auto rounded-lg border border-border bg-secondary/30 p-3 outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
      >
        <JsonTree
          key={`${dokumen}-${tampilan.versi}`}
          data={isi}
          bukaSampai={tampilan.buka}
          label={
            dokumen === "baris"
              ? "JSON baris halaman ini"
              : "JSON manifest dan metadata run"
          }
        />
      </div>
    </div>
  );
}
