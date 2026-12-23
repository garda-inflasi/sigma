"use client";

import type { ColumnDef } from "@tanstack/react-table";
import { useMemo, useState } from "react";
import { DataTable, SelTeks } from "@/components/data-table/data-table";
import { PanelTitle } from "@/components/garda/page-header";
import { StatusBadge } from "@/components/garda/status-badge";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ringkasNeraca, type NeracaWilayah } from "@/lib/api/spasial";
import { KOMODITAS } from "@/lib/data/reference";
import { formatAngka, formatPersen, formatTanggal } from "@/lib/format";
import {
  KOMODITAS_NERACA_BAWAAN,
  TANPA_PERKIRAAN,
  keteranganPerkiraan,
} from "@/lib/peta/neraca-perkiraan";
import { useNeracaWilayah } from "@/lib/query/hooks";
import { cn } from "@/lib/utils";

const SEMUA = "__semua";

const STATUS = {
  surplus: {
    tone: "surplus",
    label: "Surplus",
    teks: "text-surplus-ink dark:text-blue-300",
  },
  defisit: {
    tone: "defisit",
    label: "Defisit",
    teks: "text-defisit-ink dark:text-rose-300",
  },
  seimbang: {
    tone: "netral",
    label: "Seimbang",
    teks: "text-muted-foreground",
  },
} as const;

/**
 * Neraca pasokan per wilayah (periode terbaru): ton positif = surplus, negatif = defisit.
 * Klik baris memilih wilayah di peta.
 */
export function NeracaPanel({
  pilih,
  onPilih,
}: {
  pilih?: string;
  onPilih: (kode: string) => void;
}) {
  const [komoditas, setKomoditas] = useState(KOMODITAS_NERACA_BAWAAN);
  const { data, isLoading, isError, error } = useNeracaWilayah(
    komoditas === SEMUA ? "" : komoditas,
  );

  const ringkas = useMemo(() => ringkasNeraca(data ?? []), [data]);
  const periode = data?.[0]?.periode;
  const demo = data?.some((n) => n.demo) ?? false;
  const perkiraan = keteranganPerkiraan(data);

  const kolom = useMemo<ColumnDef<NeracaWilayah>[]>(
    () => [
      {
        accessorKey: "wilayah",
        header: "Wilayah",
        cell: ({ getValue }) => (
          <SelTeks className="font-medium">{getValue<string>()}</SelTeks>
        ),
      },
      {
        accessorKey: "komoditas",
        header: "Komoditas",
        cell: ({ getValue }) => <SelTeks>{getValue<string>()}</SelTeks>,
      },
      {
        accessorKey: "surplusDefisitTon",
        header: "Surplus/defisit",
        cell: ({ row: { original: n } }) => {
          const s = STATUS[n.status];
          return (
            <span className="flex items-center gap-2 whitespace-nowrap">
              <span className={cn("num font-semibold", s.teks)}>
                {n.surplusDefisitTon > 0
                  ? "+"
                  : n.surplusDefisitTon < 0
                    ? "−"
                    : ""}
                {formatAngka(Math.abs(n.surplusDefisitTon), 1)} ton
              </span>
              <StatusBadge tone={s.tone} className="h-5 text-[10px]">
                {s.label}
              </StatusBadge>
            </span>
          );
        },
      },
      ...(perkiraan
        ? ([
            ["produksi", "Produksi", (n) => n.perkiraan?.produksiTon],
            ["konsumsi", "Konsumsi rumah tangga", (n) => n.perkiraan?.konsumsiTon],
          ] as [string, string, (n: NeracaWilayah) => number | undefined][]).map(
            ([id, header, nilai]): ColumnDef<NeracaWilayah> => ({
              id,
              accessorFn: nilai,
              header,
              cell: ({ getValue }) => (
                <span className="num">{formatAngka(getValue<number>(), 1)} ton</span>
              ),
            }),
          )
        : [
            {
              accessorKey: "deltaHargaPct",
              header: "Δ harga",
              cell: ({ getValue }) => {
                const v = getValue<number | null>();
                return <span className="num">{v === null ? "–" : formatPersen(v, { signed: true })}</span>;
              },
            } satisfies ColumnDef<NeracaWilayah>,
          ]),
      {
        accessorKey: "sumber",
        header: "Sumber",
        cell: ({ row: { original: n } }) =>
          n.demo ? (
            <StatusBadge tone="waspada" dot={false} className="h-5 text-[10px]">
              Data demo
            </StatusBadge>
          ) : n.perkiraan ? (
            <StatusBadge tone="waspada" dot={false} className="h-5 text-[10px]">
              Perkiraan
            </StatusBadge>
          ) : (
            <SelTeks className="text-xs text-muted-foreground">
              {n.sumber}
            </SelTeks>
          ),
      },
    ],
    [perkiraan],
  );

  return (
    <section
      className="glass space-y-3 rounded-xl p-5"
      aria-label="Neraca pasokan"
    >
      <PanelTitle
        title="Neraca pasokan"
        description={
          perkiraan ?? (
          <>
            Surplus (+) dan defisit (−) pasokan per wilayah dalam ton
            {periode ? `, periode ${formatTanggal(periode, "MMMM yyyy")}` : ""}
            {demo ? "; data demo" : ""}.
          </>
          )
        }
      />
      {isError ? (
        <p role="alert" className="text-sm text-defisit-ink dark:text-rose-300">
          Gagal memuat neraca pasokan
          {error instanceof Error ? `: ${error.message}` : "."}
        </p>
      ) : (
        <DataTable
          data={data}
          isLoading={isLoading}
          columns={kolom}
          getRowId={(n) => n.id}
          entityLabel="wilayah"
          pageSize={10}
          searchPlaceholder="Cari wilayah"
          initialSorting={[{ id: "surplusDefisitTon", desc: false }]}
          onRowClick={(n) => onPilih(n.kabupatenKode)}
          rowTone={(n) => (n.kabupatenKode === pilih ? "data" : undefined)}
          empty={{
            title: "Belum ada neraca",
            description: TANPA_PERKIRAAN,
          }}
          filterBar={
            <Select value={komoditas} onValueChange={setKomoditas}>
              <SelectTrigger
                size="sm"
                aria-label="Komoditas neraca"
                className="w-full min-w-0 text-[13px] sm:w-auto sm:min-w-36 sm:max-w-48 md:text-[13px]"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={SEMUA}>Semua komoditas</SelectItem>
                {KOMODITAS.map((k) => (
                  <SelectItem key={k.kode} value={k.kode}>
                    {k.nama}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          }
          toolbar={
            data && data.length > 0 ? (
              <p
                className="min-w-0 text-xs text-muted-foreground"
                aria-live="polite"
              >
                <span className="num font-semibold text-surplus-ink dark:text-blue-300">
                  Surplus {formatAngka(ringkas.surplusTon, 1)} ton
                </span>{" "}
                di {ringkas.jumlahSurplus} wilayah ·{" "}
                <span className="num font-semibold text-defisit-ink dark:text-rose-300">
                  Defisit {formatAngka(ringkas.defisitTon, 1)} ton
                </span>{" "}
                di {ringkas.jumlahDefisit} wilayah
              </p>
            ) : undefined
          }
        />
      )}
    </section>
  );
}
