"use client";

import type { ColumnDef } from "@tanstack/react-table";
import { CopyPlus, Download, FileUp, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { DataTable, SelTeks } from "@/components/data-table/data-table";
import { IsiPas } from "@/components/garda/halaman-pas";
import { SpringButton } from "@/components/garda/spring-button";
import { FilterSelect } from "@/components/master/filter-select";
import { useTabelServer } from "@/components/master/tabel-server";
import { Button } from "@/components/ui/button";
import {
  KATEGORI_KALENDER,
  STATUS_KALENDER,
  type Peristiwa,
} from "@/lib/api/kalender";
import {
  META_STATUS,
  metaKategori,
  namaRegulasi,
  teksCakupan,
  teksRentang,
} from "@/lib/kalender/tampilan";
import {
  useDaftarKalender,
  useEksporKalender,
  useHakKalender,
} from "@/lib/query/kalender-hooks";
import {
  LabelKategori,
  LencanaPerkiraan,
  OPSI_KABUPATEN,
  StatusKalenderBadge,
  opsiTahun,
  tahunIni,
} from "./bagian";
import { ImporDialog } from "./impor-dialog";

export function TabDaftar({
  onBuka,
  onTambah,
  onSalin,
}: {
  onBuka: (id: string) => void;
  onTambah: () => void;
  onSalin: (dari: number) => void;
}) {
  const { kelola } = useHakKalender();
  const { state, setFilter, tabel } = useTabelServer();
  const [impor, setImpor] = useState(false);
  const f = state.filter;
  // Bawaan tahun berjalan; "semua" tercatat sebagai kunci bernilai undefined.
  const tahun = "tahun" in f ? f.tahun : String(tahunIni());
  const saring = {
    tahun,
    kategori: f.kategori,
    status: f.status,
    kabupaten: f.kabupaten,
    q: state.search || undefined,
  };
  const { data, isLoading, isFetching, error, refetch } = useDaftarKalender(
    { ...saring, page: state.page, limit: state.limit },
    { tahan: true },
  );
  const ekspor = useEksporKalender();

  const kolom = useMemo<ColumnDef<Peristiwa>[]>(
    () => [
      {
        id: "nama",
        header: "Peristiwa",
        enableSorting: false,
        cell: ({ row: { original: p } }) => (
          <div className="min-w-0 max-w-[20rem]">
            {/* Tombol: baris yang bisa diklik tetap terjangkau papan ketik. */}
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onBuka(p.id);
              }}
              title={p.nama}
              className="block max-w-full truncate rounded font-medium outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
            >
              {p.nama}
            </button>
            <span className="block truncate font-mono text-[11px] text-muted-foreground">
              {p.kode}
            </span>
          </div>
        ),
      },
      {
        id: "tanggal",
        header: "Tanggal",
        enableSorting: false,
        cell: ({ row: { original: p } }) => (
          <span className="flex items-center gap-2 whitespace-nowrap">
            <span className="num text-xs">
              {teksRentang(p.tanggal_mulai, p.tanggal_selesai)}
            </span>
            {p.kepastian === "PERKIRAAN" && <LencanaPerkiraan />}
          </span>
        ),
      },
      {
        id: "kategori",
        header: "Kategori",
        enableSorting: false,
        cell: ({ row: { original: p } }) => (
          <LabelKategori kategori={p.kategori} />
        ),
      },
      {
        id: "libur",
        header: "Libur",
        enableSorting: false,
        cell: ({ row: { original: p } }) => (p.hari_libur ? "Ya" : "Tidak"),
      },
      {
        id: "wilayah",
        header: "Wilayah",
        enableSorting: false,
        cell: ({ row: { original: p } }) => (
          <SelTeks className="max-w-[12rem] text-xs">{teksCakupan(p)}</SelTeks>
        ),
      },
      {
        id: "regulasi",
        header: "Dasar hukum",
        enableSorting: false,
        cell: ({ row: { original: p } }) => (
          <SelTeks className="max-w-[14rem] text-xs text-muted-foreground">
            {p.regulasi ? namaRegulasi(p.regulasi) : "Belum ada"}
          </SelTeks>
        ),
      },
      {
        id: "status",
        header: "Status",
        enableSorting: false,
        cell: ({ row: { original: p } }) => (
          <StatusKalenderBadge status={p.status} />
        ),
      },
    ],
    [onBuka],
  );

  return (
    <IsiPas>
      <DataTable
        isiPenuh
        data={data?.data}
        isLoading={isLoading}
        error={error}
        onCoba={() => void refetch()}
        columns={kolom}
        getRowId={(p) => p.id}
        entityLabel="peristiwa"
        searchPlaceholder="Cari nama atau kode"
        onRowClick={(p) => onBuka(p.id)}
        server={tabel(data?.total ?? 0, isFetching)}
        filterBar={
          <>
            <FilterSelect
              label="Tahun"
              value={tahun}
              onChange={(v) => setFilter("tahun", v)}
              options={opsiTahun()}
            />
            <FilterSelect
              label="Kategori"
              value={f.kategori}
              onChange={(v) => setFilter("kategori", v)}
              options={KATEGORI_KALENDER.map((k) => ({
                value: k,
                label: metaKategori(k).label,
              }))}
            />
            <FilterSelect
              label="Status"
              value={f.status}
              onChange={(v) => setFilter("status", v)}
              options={STATUS_KALENDER.map((s) => ({
                value: s,
                label: META_STATUS[s].label,
              }))}
            />
            <FilterSelect
              label="Kabupaten/kota"
              value={f.kabupaten}
              onChange={(v) => setFilter("kabupaten", v)}
              options={OPSI_KABUPATEN}
            />
          </>
        }
        toolbar={
          <>
            <Button
              variant="outline"
              size="sm"
              disabled={ekspor.isPending}
              onClick={() => ekspor.mutate(saring)}
            >
              <Download /> {ekspor.isPending ? "Mengekspor…" : "Ekspor CSV"}
            </Button>
            {kelola && (
              <>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => setImpor(true)}
                >
                  <FileUp /> Impor
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => onSalin(Number(tahun ?? tahunIni()))}
                >
                  <CopyPlus /> Salin tahun
                </Button>
                <SpringButton size="sm" onClick={onTambah}>
                  <Plus /> Tambah peristiwa
                </SpringButton>
              </>
            )}
          </>
        }
        empty={{
          title: "Tidak ada peristiwa",
          description:
            "Belum ada peristiwa untuk filter ini. Ubah filter atau pilih tahun lain.",
        }}
      />
      <ImporDialog open={impor} onClose={() => setImpor(false)} />
    </IsiPas>
  );
}
