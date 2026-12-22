"use client";

import type { ColumnDef } from "@tanstack/react-table";
import { Download } from "lucide-react";
import { useMemo } from "react";
import { DataTable, SelTeks } from "@/components/data-table/data-table";
import { IsiPas, RingkasanKeputusan } from "@/components/garda/halaman-pas";
import {
  STATUS_JADWAL,
  labelFrekuensi,
  labelPeriode,
  labelRilisBerikutnya,
  labelSumber,
  labelTanggal,
  type BarisJadwalData,
} from "@/lib/api/indikator";
import { toneClass } from "@/lib/design/tokens";
import { exportCsv } from "@/lib/csv";
import { formatAngka } from "@/lib/format";
import { waktuWib } from "@/lib/ml/label";
import { useBolehTarikUlang, useJadwalData } from "@/lib/query/indikator-hooks";
import { cn } from "@/lib/utils";
import {
  StatusJadwalBadge,
  TombolTarikUlang,
  type StatusCrawler,
} from "./jadwal-ui";
import {
  STATUS_JADWAL_META,
  metaStatusJadwal,
  metaStatusTarik,
} from "./status";
import { itemRingkasanJadwal } from "./tab-indikator";

/** Baris wajib tarik di atas; selebihnya urutan API (status, lalu sumber/dataset) dipertahankan. */
export function urutWajibTarikDulu<
  T extends { jadwal: { wajib_tarik: boolean } },
>(items: readonly T[]): T[] {
  return [...items].sort(
    (a, b) => Number(b.jadwal.wajib_tarik) - Number(a.jadwal.wajib_tarik),
  );
}

/**
 * Tab "Jadwal & validitas": satu baris per (sumber, dataset) dari semua sumber. Menjawab apakah data yang sudah
 * ditarik masih berlaku, kapan terakhir ditarik, kapan rilis berikutnya, dan apakah wajib ditarik ulang.
 */
export function TabJadwal({ crawler }: { crawler: StatusCrawler }) {
  const { data, isLoading, error, refetch } = useJadwalData();
  const boleh = useBolehTarikUlang();
  const items = useMemo(
    () => (data ? urutWajibTarikDulu(data.items) : undefined),
    [data],
  );
  const opsiSumber = useMemo(
    () =>
      [...new Set((items ?? []).map((i) => i.sumber))]
        .sort()
        .map((s) => ({ value: s, label: labelSumber(s) })),
    [items],
  );

  const kolom = useMemo<ColumnDef<BarisJadwalData>[]>(
    () => [
      {
        id: "sumber",
        header: "Sumber",
        accessorFn: (r) => r.sumber,
        filterFn: "equals",
        cell: ({ row: { original: r } }) => (
          <div className="min-w-0 whitespace-nowrap">
            <span className="block font-mono text-xs font-semibold text-foreground">
              {r.sumber}
            </span>
            <span className="block text-[11px] text-muted-foreground">
              {labelSumber(r.sumber)}
            </span>
          </div>
        ),
      },
      {
        id: "dataset",
        header: "Dataset",
        accessorFn: (r) => `${r.nama} ${r.dataset}`,
        sortingFn: (a, b) =>
          a.original.nama.localeCompare(b.original.nama, "id"),
        cell: ({ row: { original: r } }) => (
          <div className="min-w-0 max-w-[16rem]">
            <SelTeks className="font-medium text-foreground">{r.nama}</SelTeks>
            <span className="block truncate font-mono text-[11px] text-muted-foreground">
              {r.dataset}
              {r.jumlah_indikator > 0
                ? ` · ${formatAngka(r.jumlah_indikator)} indikator`
                : ""}
            </span>
          </div>
        ),
      },
      {
        id: "frekuensi",
        header: "Frekuensi & jadwal rilis",
        accessorFn: (r) =>
          `${labelFrekuensi(r.frekuensi)} ${r.jadwal.jadwal_rilis ?? ""}`,
        cell: ({ row: { original: r } }) => (
          <div className="min-w-0 max-w-[14rem]">
            <span className="block text-xs">{labelFrekuensi(r.frekuensi)}</span>
            {r.jadwal.jadwal_rilis && (
              <SelTeks className="text-[11px] text-muted-foreground">
                {r.jadwal.jadwal_rilis}
              </SelTeks>
            )}
          </div>
        ),
      },
      {
        id: "periode",
        header: "Periode terakhir",
        accessorFn: (r) => r.jadwal.periode_terakhir ?? "",
        cell: ({ row: { original: r } }) => (
          <span className="num text-xs whitespace-nowrap">
            {labelPeriode(r.jadwal.periode_terakhir, r.frekuensi)}
          </span>
        ),
      },
      {
        id: "tarik",
        header: "Tarik terakhir",
        accessorFn: (r) => r.jadwal.tarik_terakhir ?? "",
        cell: ({ row: { original: r } }) => {
          const t = metaStatusTarik(r.jadwal.status_tarik_terakhir);
          return (
            <div className="whitespace-nowrap">
              <span className="block text-xs">
                {r.jadwal.tarik_terakhir
                  ? waktuWib(r.jadwal.tarik_terakhir, true)
                  : "Belum pernah"}
              </span>
              {r.jadwal.status_tarik_terakhir && (
                <span
                  className={cn("block text-[11px]", toneClass[t.tone].text)}
                >
                  {t.label}
                </span>
              )}
            </div>
          );
        },
      },
      {
        id: "berlaku",
        header: "Berlaku sampai",
        accessorFn: (r) => r.jadwal.berlaku_sampai ?? "",
        cell: ({ row: { original: r } }) => (
          <span className="num text-xs whitespace-nowrap">
            {labelTanggal(r.jadwal.berlaku_sampai)}
          </span>
        ),
      },
      {
        id: "rilis",
        header: "Rilis berikutnya",
        accessorFn: (r) => r.jadwal.perkiraan_rilis_berikutnya ?? "",
        cell: ({ row: { original: r } }) => (
          <div className="whitespace-nowrap">
            <span className="num block text-xs">
              {labelRilisBerikutnya(r.jadwal)}
            </span>
            {r.jadwal.periode_berikutnya && (
              <span className="block text-[11px] text-muted-foreground">
                periode {labelPeriode(r.jadwal.periode_berikutnya, r.frekuensi)}
              </span>
            )}
          </div>
        ),
      },
      {
        id: "status",
        header: "Status",
        accessorFn: (r) => r.jadwal.status,
        filterFn: "equals",
        cell: ({ row: { original: r } }) => (
          <StatusJadwalBadge status={r.jadwal.status} />
        ),
      },
      {
        id: "rekomendasi",
        header: "Rekomendasi",
        accessorFn: (r) => r.jadwal.rekomendasi ?? "",
        cell: ({ row: { original: r } }) => (
          <div className="min-w-0 max-w-[22rem]">
            {r.jadwal.wajib_tarik && (
              <span
                className={cn(
                  "block text-[11px] font-semibold",
                  toneClass[metaStatusJadwal(r.jadwal.status).tone].text,
                )}
              >
                Wajib tarik ulang
                {r.jadwal.tarik_ulang_pada
                  ? ` · ${labelTanggal(r.jadwal.tarik_ulang_pada)}`
                  : ""}
              </span>
            )}
            <SelTeks className="max-w-[22rem] text-xs text-muted-foreground">
              {r.jadwal.rekomendasi ?? "–"}
            </SelTeks>
            {!r.jadwal.wajib_tarik && r.jadwal.tarik_ulang_pada && (
              <span className="block text-[11px] text-muted-foreground">
                Tarik berikutnya {labelTanggal(r.jadwal.tarik_ulang_pada)}
              </span>
            )}
          </div>
        ),
      },
      ...(boleh
        ? [
            {
              id: "aksi",
              header: () => <span className="sr-only">Aksi</span>,
              enableSorting: false,
              meta: { sematKanan: true },
              cell: ({ row: { original: r } }) => (
                <TombolTarikUlang
                  sumber={r.sumber}
                  crawler={crawler}
                  wajib={r.jadwal.wajib_tarik}
                />
              ),
            } satisfies ColumnDef<BarisJadwalData>,
          ]
        : []),
    ],
    [boleh, crawler],
  );

  return (
    <>
      <RingkasanKeputusan
        label="Ringkasan jadwal & validitas data"
        items={itemRingkasanJadwal(data?.ringkasan, {
          total: data?.ringkasan.dataset ?? items?.length,
          labelTotal: "Dataset",
        })}
      />
      <IsiPas>
        <DataTable
          isiPenuh
          data={items}
          isLoading={isLoading}
          error={error}
          onCoba={() => void refetch()}
          columns={kolom}
          getRowId={(r) => `${r.sumber}:${r.dataset}`}
          entityLabel="dataset"
          searchPlaceholder="Cari sumber, dataset, atau rekomendasi"
          rowTone={(r) =>
            r.jadwal.wajib_tarik
              ? metaStatusJadwal(r.jadwal.status).tone
              : undefined
          }
          facets={[
            { columnId: "sumber", label: "Sumber", options: opsiSumber },
            {
              columnId: "status",
              label: "Status",
              options: STATUS_JADWAL.map((s) => ({
                value: s,
                label: STATUS_JADWAL_META[s].label,
              })),
            },
          ]}
          bulkActions={[
            {
              id: "ekspor",
              label: "Ekspor CSV",
              icon: Download,
              run: (rows) =>
                exportCsv(
                  rows,
                  [
                    { header: "Sumber", value: (x) => x.sumber },
                    { header: "Dataset", value: (x) => x.dataset },
                    { header: "Nama", value: (x) => x.nama },
                    {
                      header: "Frekuensi",
                      value: (x) => labelFrekuensi(x.frekuensi),
                    },
                    {
                      header: "Jadwal rilis",
                      value: (x) => x.jadwal.jadwal_rilis,
                    },
                    {
                      header: "Periode terakhir",
                      value: (x) => x.jadwal.periode_terakhir,
                    },
                    {
                      header: "Tarik terakhir",
                      value: (x) => x.jadwal.tarik_terakhir,
                    },
                    {
                      header: "Status tarik terakhir",
                      value: (x) => x.jadwal.status_tarik_terakhir,
                    },
                    {
                      header: "Berlaku sampai",
                      value: (x) => x.jadwal.berlaku_sampai,
                    },
                    {
                      header: "Perkiraan rilis berikutnya",
                      value: (x) => x.jadwal.perkiraan_rilis_berikutnya,
                    },
                    {
                      header: "Status",
                      value: (x) => metaStatusJadwal(x.jadwal.status).label,
                    },
                    {
                      header: "Wajib tarik",
                      value: (x) => (x.jadwal.wajib_tarik ? "Ya" : "Tidak"),
                    },
                    {
                      header: "Tarik ulang pada",
                      value: (x) => x.jadwal.tarik_ulang_pada,
                    },
                    {
                      header: "Rekomendasi",
                      value: (x) => x.jadwal.rekomendasi,
                    },
                  ],
                  "jadwal-validitas-data",
                ),
            },
          ]}
          empty={{
            title: "Belum ada riwayat crawl",
            description:
              "Jadwal muncul setelah crawler menjalankan sumber data setidaknya sekali.",
          }}
        />
      </IsiPas>
    </>
  );
}
