"use client";

import type { ColumnDef } from "@tanstack/react-table";
import { Download } from "lucide-react";
import { useMemo } from "react";
import { DataTable, SelTeks } from "@/components/data-table/data-table";
import {
  IsiPas,
  RingkasanKeputusan,
  type ItemRingkas,
} from "@/components/garda/halaman-pas";
import {
  KATEGORI_INDIKATOR,
  STATUS_JADWAL,
  labelFrekuensi,
  labelKategori,
  labelPeriode,
  labelRilisBerikutnya,
  labelSumber,
  formatNilaiIndikator,
  ringkasCakupan,
  type IndikatorRingkas,
  type RingkasanJadwal,
} from "@/lib/api/indikator";
import { exportCsv } from "@/lib/csv";
import { formatAngka } from "@/lib/format";
import { useDaftarIndikator } from "@/lib/query/indikator-hooks";
import { PerubahanChip, StatusJadwalBadge } from "./jadwal-ui";
import { STATUS_JADWAL_META, metaStatusJadwal } from "./status";

const n = (v: number | undefined) => (v === undefined ? "–" : formatAngka(v));

/** Kartu ringkasan katalog/jadwal dari `ringkasan` API; `total` = indikator atau dataset. */
export function itemRingkasanJadwal(
  r: RingkasanJadwal | undefined,
  {
    total,
    labelTotal,
    onWajibTarik,
  }: {
    total: number | undefined;
    labelTotal: string;
    onWajibTarik?: () => void;
  },
): ItemRingkas[] {
  const wajib = r?.wajib_tarik ?? 0;
  return [
    {
      label: labelTotal,
      nilai: n(total),
      keterangan: r
        ? `${n(r.tidak_aktif)} tidak aktif · ${n(r.belum_ada_data)} belum ada data`
        : undefined,
      tone: "data",
    },
    {
      label: "Valid",
      nilai: n(r?.valid),
      keterangan: "Periode terbaru sudah tersimpan",
      tone: r && r.valid > 0 ? "normal" : "netral",
      arti: STATUS_JADWAL_META.VALID.arti,
    },
    {
      label: "Menunggu rilis sumber",
      nilai: n(r?.menunggu_sumber),
      keterangan: "Sudah ditarik, periode baru belum terbit",
      tone: r && r.menunggu_sumber > 0 ? "data" : "netral",
      arti: STATUS_JADWAL_META.MENUNGGU_SUMBER.arti,
    },
    {
      label: "Wajib tarik ulang",
      nilai: n(r?.wajib_tarik),
      keterangan: r
        ? `${n(r.jatuh_tempo)} jatuh tempo · ${n(r.kedaluwarsa)} kedaluwarsa · ${n(r.gagal)} gagal`
        : undefined,
      tone: !r ? "netral" : wajib > 0 ? "defisit" : "normal",
      arti: "Jatuh tempo, kedaluwarsa, atau gagal: tarik ulang dari sumbernya.",
      onClick: onWajibTarik,
    },
  ];
}

/**
 * Tab "Indikator": katalog seperti master data, satu baris per indikator. Cari, saring (sumber, kategori, status),
 * dan klik baris membuka detail (`?id=`).
 */
export function TabIndikator({
  onBuka,
  onWajibTarik,
}: {
  onBuka: (id: string) => void;
  onWajibTarik: () => void;
}) {
  const { data, isLoading, error, refetch } = useDaftarIndikator();
  const items = data?.items;

  const opsiSumber = useMemo(
    () =>
      [...new Set((items ?? []).map((i) => i.sumber))]
        .sort()
        .map((s) => ({ value: s, label: labelSumber(s) })),
    [items],
  );
  const opsiKategori = useMemo(() => {
    const ada = new Set((items ?? []).map((i) => i.kategori));
    const urut = [
      ...KATEGORI_INDIKATOR.filter((k) => ada.has(k)),
      ...[...ada]
        .filter((k) => !(KATEGORI_INDIKATOR as readonly string[]).includes(k))
        .sort(),
    ];
    return urut.map((k) => ({ value: k, label: labelKategori(k) }));
  }, [items]);

  const kolom = useMemo<ColumnDef<IndikatorRingkas>[]>(
    () => [
      {
        id: "nama",
        header: "Indikator",
        // Teks gabungan agar kotak cari menemukan nama, kunci, maupun id.
        accessorFn: (r) => `${r.nama} ${r.kunci} ${r.id}`,
        sortingFn: (a, b) =>
          a.original.nama.localeCompare(b.original.nama, "id"),
        cell: ({ row: { original: r } }) => (
          <div className="min-w-0 max-w-[18rem]">
            <SelTeks className="max-w-[18rem] font-medium text-foreground">
              {r.nama}
            </SelTeks>
            <span
              className="block truncate font-mono text-[11px] text-muted-foreground"
              title={r.id}
            >
              {r.id}
            </span>
          </div>
        ),
      },
      {
        id: "sumber",
        header: "Sumber & tabel",
        accessorFn: (r) => r.sumber,
        filterFn: "equals",
        cell: ({ row: { original: r } }) => (
          <div className="min-w-0 max-w-[16rem]">
            <span className="block font-mono text-xs font-semibold text-foreground">
              {r.sumber}
            </span>
            <SelTeks className="text-[11px] text-muted-foreground">
              {r.tabel_sumber?.judul ?? r.dataset}
            </SelTeks>
          </div>
        ),
      },
      {
        id: "kategori",
        header: "Kategori",
        accessorFn: (r) => r.kategori,
        filterFn: "equals",
        cell: ({ row: { original: r } }) => (
          <span className="text-xs whitespace-nowrap text-muted-foreground">
            {labelKategori(r.kategori)}
          </span>
        ),
      },
      {
        id: "frekuensi",
        header: "Frekuensi",
        accessorFn: (r) => labelFrekuensi(r.frekuensi),
        cell: ({ getValue }) => (
          <span className="text-xs whitespace-nowrap">
            {getValue<string>()}
          </span>
        ),
      },
      {
        id: "cakupan",
        header: "Cakupan wilayah",
        accessorFn: (r) => r.jumlah_wilayah,
        cell: ({ row: { original: r } }) => (
          <SelTeks className="max-w-[12rem] text-xs text-muted-foreground">
            {ringkasCakupan(r.cakupan_wilayah)}
          </SelTeks>
        ),
      },
      {
        id: "periode",
        header: "Periode terakhir",
        accessorFn: (r) => r.periode_terakhir ?? "",
        cell: ({ row: { original: r } }) => (
          <span className="num text-xs whitespace-nowrap">
            {labelPeriode(r.periode_terakhir, r.frekuensi)}
          </span>
        ),
      },
      {
        id: "nilai",
        header: "Nilai terakhir",
        accessorFn: (r) => r.nilai_terakhir?.nilai ?? Number.NEGATIVE_INFINITY,
        enableGlobalFilter: false,
        cell: ({ row: { original: r } }) => {
          const v = r.nilai_terakhir;
          if (!v)
            return (
              <span className="text-xs text-muted-foreground">Belum ada</span>
            );
          const f = formatNilaiIndikator(v.nilai, r.satuan);
          return (
            <div className="min-w-0 whitespace-nowrap">
              <span className="num text-[13px] font-semibold text-foreground">
                {f.angka}
                {f.satuan === "%" ? "%" : ""}
              </span>
              {f.satuan && f.satuan !== "%" && (
                <span className="ml-1 text-[11px] text-muted-foreground">
                  {f.satuan}
                </span>
              )}
              <span className="mt-0.5 flex items-center gap-1.5">
                <PerubahanChip
                  perubahan={v.perubahan}
                  jenis={v.jenis_perubahan}
                />
                <span className="truncate text-[11px] text-muted-foreground">
                  {v.wilayah_nama}
                </span>
              </span>
            </div>
          );
        },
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
    ],
    [],
  );

  return (
    <>
      <RingkasanKeputusan
        label="Ringkasan katalog indikator"
        items={itemRingkasanJadwal(data?.ringkasan, {
          total: data?.ringkasan.indikator ?? items?.length,
          labelTotal: "Indikator",
          onWajibTarik,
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
          getRowId={(r) => r.id}
          entityLabel="indikator"
          searchPlaceholder="Cari nama atau kunci indikator"
          onRowClick={(r) => onBuka(r.id)}
          rowTone={(r) =>
            r.jadwal.wajib_tarik
              ? metaStatusJadwal(r.jadwal.status).tone
              : undefined
          }
          facets={[
            { columnId: "sumber", label: "Sumber", options: opsiSumber },
            { columnId: "kategori", label: "Kategori", options: opsiKategori },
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
                    { header: "ID", value: (x) => x.id },
                    { header: "Nama", value: (x) => x.nama },
                    { header: "Sumber", value: (x) => x.sumber },
                    { header: "Dataset", value: (x) => x.dataset },
                    {
                      header: "Kategori",
                      value: (x) => labelKategori(x.kategori),
                    },
                    { header: "Satuan", value: (x) => x.satuan },
                    {
                      header: "Frekuensi",
                      value: (x) => labelFrekuensi(x.frekuensi),
                    },
                    {
                      header: "Periode terakhir",
                      value: (x) => x.periode_terakhir ?? "",
                    },
                    {
                      header: "Wilayah nilai terakhir",
                      value: (x) => x.nilai_terakhir?.wilayah_nama ?? "",
                    },
                    {
                      header: "Nilai terakhir",
                      value: (x) => x.nilai_terakhir?.nilai ?? "",
                    },
                    {
                      header: "Status",
                      value: (x) => metaStatusJadwal(x.jadwal.status).label,
                    },
                    {
                      header: "Rilis berikutnya",
                      value: (x) => x.jadwal.perkiraan_rilis_berikutnya ?? "",
                    },
                    {
                      header: "Tabel sumber",
                      value: (x) => x.tabel_sumber?.url ?? "",
                    },
                  ],
                  "katalog-indikator",
                ),
            },
          ]}
          empty={{
            title: "Belum ada indikator",
            description:
              "Katalog terisi setelah crawler BPS menyimpan data baru (run FRESH).",
          }}
        />
      </IsiPas>
    </>
  );
}
