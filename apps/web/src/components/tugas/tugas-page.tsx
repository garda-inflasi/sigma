"use client";

import type { ColumnDef } from "@tanstack/react-table";
import { Pencil, Plus, ShieldAlert } from "lucide-react";
import { useMemo, useState } from "react";
import { DataTable, SelTeks } from "@/components/data-table/data-table";
import { EmptyState } from "@/components/garda/empty-state";
import { HalamanPas, IsiPas } from "@/components/garda/halaman-pas";
import { PageHeader } from "@/components/garda/page-header";
import { SpringButton } from "@/components/garda/spring-button";
import { StatusBadge } from "@/components/garda/status-badge";
import { useCan } from "@/lib/auth/session-context";
import type { TugasKelola } from "@/lib/api/tugas-kelola";
import { waktuWib } from "@/lib/ml/label";
import { usePenerimaTugas, useTugasKelola } from "@/lib/query/tugas-hooks";
import { TugasDialog } from "./tugas-dialog";

const STATUS = {
  BELUM: { label: "Belum mulai", tone: "netral" },
  BERJALAN: { label: "Berjalan", tone: "data" },
  TERLAMBAT: { label: "Terlambat", tone: "defisit" },
  SELESAI: { label: "Selesai", tone: "normal" },
} as const;

type Baris = TugasKelola & { petugas: string };

/** Halaman `/data/tugas` (izin `tugas.kelola`): koordinator membagi tugas mencatat harga ke petugas. */
export function TugasPage() {
  if (!useCan("tugas.kelola"))
    return (
      <HalamanPas>
        <PageHeader title="Tugas lapangan" />
        <EmptyState
          icon={ShieldAlert}
          title="Tidak ada akses"
          description="Membagi tugas lapangan memerlukan izin “Mengelola tugas” (tugas.kelola)."
        />
      </HalamanPas>
    );
  return <Isi />;
}

function Isi() {
  const { data, error, isLoading, refetch } = useTugasKelola();
  const penerima = usePenerimaTugas();
  const [form, setForm] = useState<"baru" | TugasKelola | null>(null);
  // Nama ikut di barisnya: tabel mengingat nilai sel per baris, jadi nama yang datang belakangan tidak akan tampil.
  const baris = useMemo(() => {
    const nama = new Map((penerima.data ?? []).map((p) => [p.id, p.nama]));
    // Akun yang sudah tidak aktif tidak ada di daftar penerima.
    const lain = penerima.isSuccess ? "Petugas tidak aktif" : "…";
    return data?.map((t) => ({
      ...t,
      petugas: nama.get(t.petugasId) ?? lain,
    }));
  }, [data, penerima.data, penerima.isSuccess]);

  const kolom = useMemo<ColumnDef<Baris>[]>(
    () => [
      {
        id: "judul",
        header: "Tugas",
        accessorFn: (t) => `${t.judul} ${t.pasarNama}`,
        cell: ({ row: { original: t } }) => (
          <div className="min-w-0 max-w-[24rem]">
            <SelTeks className="max-w-[24rem] font-medium">{t.judul}</SelTeks>
            <SelTeks className="max-w-[24rem] text-xs text-muted-foreground">
              {t.pasarNama}
            </SelTeks>
          </div>
        ),
      },
      {
        id: "petugas",
        header: "Petugas",
        accessorFn: (t) => t.petugas,
      },
      {
        id: "status",
        header: "Status",
        accessorFn: (t) => t.status,
        filterFn: "equals",
        cell: ({ row: { original: t } }) => (
          <StatusBadge tone={STATUS[t.status].tone}>
            {STATUS[t.status].label}
          </StatusBadge>
        ),
      },
      {
        id: "terisi",
        header: "Tercatat",
        accessorFn: (t) => t.terisi,
        enableGlobalFilter: false,
        cell: ({ row: { original: t } }) => (
          <span className="num whitespace-nowrap">
            {t.terisi} dari {t.target}
          </span>
        ),
      },
      {
        id: "tenggat",
        header: "Tenggat",
        accessorFn: (t) => t.tenggat,
        enableGlobalFilter: false,
        cell: ({ row: { original: t } }) => (
          <span className="num whitespace-nowrap">{waktuWib(t.tenggat)}</span>
        ),
      },
      {
        id: "aksi",
        header: "",
        enableSorting: false,
        enableGlobalFilter: false,
        cell: ({ row: { original: t } }) =>
          t.status !== "SELESAI" && (
            <SpringButton
              size="sm"
              variant="soft"
              aria-label={`Ubah ${t.judul}`}
              onClick={() => setForm(t)}
            >
              <Pencil /> Ubah
            </SpringButton>
          ),
      },
    ],
    [],
  );

  return (
    <HalamanPas>
      <PageHeader
        title="Tugas lapangan"
        description="Bagi tugas mencatat harga ke petugas. Petugas diberi tahu lewat aplikasi Garda Lapangan."
      />
      <IsiPas>
        <DataTable
          isiPenuh
          data={baris}
          isLoading={isLoading}
          error={error}
          onCoba={() => void refetch()}
          columns={kolom}
          getRowId={(t) => t.id}
          entityLabel="tugas"
          searchPlaceholder="Cari tugas, pasar, atau petugas"
          facets={[
            {
              columnId: "status",
              label: "Status",
              options: Object.entries(STATUS).map(([value, s]) => ({
                value,
                label: s.label,
              })),
            },
          ]}
          toolbar={
            <SpringButton size="sm" onClick={() => setForm("baru")}>
              <Plus /> Buat tugas
            </SpringButton>
          }
          empty={{
            title: "Belum ada tugas",
            description: "Buat tugas pertama untuk petugas di wilayah Anda.",
          }}
        />
      </IsiPas>
      <TugasDialog sasaran={form} onClose={() => setForm(null)} />
    </HalamanPas>
  );
}
