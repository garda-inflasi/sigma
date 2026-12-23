"use client";

import type { ColumnDef } from "@tanstack/react-table";
import { Pencil, Plus, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import { DataTable, SelTeks } from "@/components/data-table/data-table";
import { IsiPas } from "@/components/garda/halaman-pas";
import { MetaGrid, MetaItem } from "@/components/garda/inspector";
import { SpringButton } from "@/components/garda/spring-button";
import { StatusBadge } from "@/components/garda/status-badge";
import { SeksiBernama } from "@/components/master/detail-baris";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import {
  BATAS_HALAMAN_KALENDER,
  JENIS_REGULASI,
  STATUS_KALENDER,
  pesanGalatKalender,
  type Regulasi,
} from "@/lib/api/kalender";
import {
  META_STATUS_REGULASI,
  labelJenisRegulasi,
  namaRegulasi,
  teksRentang,
} from "@/lib/kalender/tampilan";
import { tanggalBisnis } from "@/lib/ml/label";
import {
  useDaftarKalender,
  useHakKalender,
  useHapusRegulasi,
  useRegulasi,
} from "@/lib/query/kalender-hooks";
import { StatusKalenderBadge, TautanLuar } from "./bagian";
import { KonfirmasiDialog } from "./konfirmasi-dialog";
import { RegulasiDialog } from "./regulasi-dialog";

export function TabRegulasi({ onBuka }: { onBuka: (id: string) => void }) {
  const { kelola } = useHakKalender();
  const { data, error, isLoading, refetch } = useRegulasi();
  const [id, setId] = useState<string | null>(null);
  const [form, setForm] = useState<"baru" | Regulasi | null>(null);
  const pilih = data?.find((r) => r.id === id);

  const kolom = useMemo<ColumnDef<Regulasi>[]>(
    () => [
      {
        id: "nomor",
        header: "Peraturan",
        accessorFn: (r) => `${namaRegulasi(r)} ${r.tentang}`,
        cell: ({ row: { original: r } }) => (
          <div className="min-w-0 max-w-[30rem]">
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setId(r.id);
              }}
              className="block max-w-full truncate rounded font-medium outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
            >
              {namaRegulasi(r)}
            </button>
            <SelTeks className="max-w-[30rem] text-xs text-muted-foreground">
              {r.tentang}
            </SelTeks>
          </div>
        ),
      },
      {
        id: "jenis",
        header: "Jenis",
        accessorFn: (r) => r.jenis,
        filterFn: "equals",
        cell: ({ row: { original: r } }) => (
          <span className="text-xs whitespace-nowrap">
            {labelJenisRegulasi(r.jenis)}
          </span>
        ),
      },
      {
        id: "tahun",
        header: "Tahun",
        accessorFn: (r) => String(r.tahun),
        filterFn: "equals",
        cell: ({ getValue }) => (
          <span className="num">{getValue<string>()}</span>
        ),
      },
      {
        id: "status",
        header: "Status",
        accessorFn: (r) => META_STATUS_REGULASI[r.status].label,
        cell: ({ row: { original: r } }) => (
          <StatusBadge tone={META_STATUS_REGULASI[r.status].tone}>
            {META_STATUS_REGULASI[r.status].label}
          </StatusBadge>
        ),
      },
      {
        id: "dipakai",
        header: "Dipakai",
        accessorFn: (r) => r.jumlah_peristiwa,
        enableGlobalFilter: false,
        cell: ({ getValue }) => (
          <span className="num whitespace-nowrap">
            {getValue<number>()} peristiwa
          </span>
        ),
      },
    ],
    [],
  );

  return (
    <IsiPas>
      <DataTable
        isiPenuh
        data={data}
        isLoading={isLoading}
        error={error}
        onCoba={() => void refetch()}
        columns={kolom}
        getRowId={(r) => r.id}
        entityLabel="dasar hukum"
        searchPlaceholder="Cari nomor atau judul"
        initialSorting={[{ id: "tahun", desc: true }]}
        onRowClick={(r) => setId(r.id)}
        facets={[
          {
            columnId: "jenis",
            label: "Jenis",
            options: JENIS_REGULASI.map((j) => ({
              value: j,
              label: labelJenisRegulasi(j),
            })),
          },
          {
            columnId: "tahun",
            label: "Tahun",
            options: [...new Set((data ?? []).map((r) => String(r.tahun)))]
              .sort()
              .reverse()
              .map((t) => ({ value: t, label: t })),
          },
        ]}
        toolbar={
          kelola && (
            <SpringButton size="sm" onClick={() => setForm("baru")}>
              <Plus /> Tambah dasar hukum
            </SpringButton>
          )
        }
        empty={{
          title: "Tidak ada dasar hukum",
          description: "Belum ada peraturan yang tercatat atau cocok.",
        }}
      />
      <Sheet open={!!pilih} onOpenChange={(o) => !o && setId(null)}>
        <SheetContent className="sm:max-w-lg">
          {pilih && (
            <Detail
              r={pilih}
              pengganti={data?.find((x) => x.id === pilih.pengganti_id)}
              kelola={kelola}
              onUbah={() => setForm(pilih)}
              onTutup={() => setId(null)}
              onBuka={onBuka}
            />
          )}
        </SheetContent>
      </Sheet>
      <RegulasiDialog sasaran={form} onClose={() => setForm(null)} />
    </IsiPas>
  );
}

function Detail({
  r,
  pengganti,
  kelola,
  onUbah,
  onTutup,
  onBuka,
}: {
  r: Regulasi;
  pengganti?: Regulasi;
  kelola: boolean;
  onUbah: () => void;
  onTutup: () => void;
  onBuka: (id: string) => void;
}) {
  const [konfirmasi, setKonfirmasi] = useState(false);
  const hapus = useHapusRegulasi();
  const pemakai = useDaftarKalender({
    regulasi_id: r.id,
    // Arsip ikut ditampilkan: ia juga menahan penghapusan.
    status: STATUS_KALENDER.join(","),
    limit: BATAS_HALAMAN_KALENDER,
  });
  const dirujuk = r.jumlah_peristiwa > 0;
  return (
    <>
      <SheetHeader>
        <SheetTitle>{namaRegulasi(r)}</SheetTitle>
        <SheetDescription>{r.tentang}</SheetDescription>
      </SheetHeader>
      <SheetBody>
        <SeksiBernama label="Rincian peraturan" title="Rincian">
          <MetaGrid>
            <MetaItem label="Status">
              {META_STATUS_REGULASI[r.status].label}
            </MetaItem>
            <MetaItem label="Diubah/diganti oleh">
              {pengganti ? namaRegulasi(pengganti) : "–"}
            </MetaItem>
            <MetaItem label="Ditetapkan">
              {r.tanggal_penetapan
                ? tanggalBisnis(r.tanggal_penetapan)
                : "Belum diisi"}
            </MetaItem>
            <MetaItem label="Berlaku sejak">
              {r.tanggal_berlaku
                ? tanggalBisnis(r.tanggal_berlaku)
                : "Belum diisi"}
            </MetaItem>
            <MetaItem label="Sumber" wide>
              {r.url_sumber ? (
                <TautanLuar url={r.url_sumber}>{r.url_sumber}</TautanLuar>
              ) : (
                "Belum diisi"
              )}
            </MetaItem>
            {r.catatan && (
              <MetaItem label="Catatan" wide>
                <span className="font-normal">{r.catatan}</span>
              </MetaItem>
            )}
          </MetaGrid>
        </SeksiBernama>
        <SeksiBernama label="Peristiwa pemakai" title="Dipakai peristiwa">
          {pemakai.error ? (
            <p role="alert" className="text-[13px] text-destructive">
              Gagal dimuat: {pesanGalatKalender(pemakai.error)}
            </p>
          ) : !pemakai.data ? (
            <p role="status" className="text-[13px] text-muted-foreground">
              Memuat peristiwa…
            </p>
          ) : pemakai.data.data.length === 0 ? (
            <p className="text-[13px] text-muted-foreground">
              Belum dipakai peristiwa mana pun.
            </p>
          ) : (
            <ul className="flex flex-col gap-1.5">
              {pemakai.data.data.map((p) => (
                <li key={p.id}>
                  <button
                    type="button"
                    onClick={() => {
                      onTutup();
                      onBuka(p.id);
                    }}
                    className="flex w-full flex-wrap items-center gap-x-2 gap-y-0.5 rounded-md p-1.5 text-left text-[13px] outline-none hover:bg-secondary focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    <span className="font-medium">{p.nama}</span>
                    <span className="num text-xs text-muted-foreground">
                      {teksRentang(p.tanggal_mulai, p.tanggal_selesai)}
                    </span>
                    <StatusKalenderBadge status={p.status} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </SeksiBernama>
      </SheetBody>
      {kelola && (
        <SheetFooter className="flex-col sm:flex-col">
          <div className="flex flex-wrap gap-2">
            <SpringButton variant="outline" size="sm" onClick={onUbah}>
              <Pencil /> Ubah
            </SpringButton>
            <SpringButton
              variant="ghost"
              size="sm"
              disabled={dirujuk}
              onClick={() => setKonfirmasi(true)}
            >
              <Trash2 /> Hapus
            </SpringButton>
          </div>
          {dirujuk && (
            <p className="text-xs text-muted-foreground">
              Tidak dapat dihapus karena masih dipakai peristiwa.
            </p>
          )}
          <KonfirmasiDialog
            open={konfirmasi}
            onClose={() => setKonfirmasi(false)}
            judul="Hapus dasar hukum ini?"
            isi={namaRegulasi(r)}
            sibuk={hapus.isPending}
            onYa={() => hapus.mutate(r.id, { onSuccess: onTutup })}
          />
        </SheetFooter>
      )}
    </>
  );
}
