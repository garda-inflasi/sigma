"use client";

import { useMemo, useState } from "react";
import { DataTable, type GroupBy } from "@/components/data-table/data-table";
import {
  HalamanPas,
  IsiPas,
  RingkasanKeputusan,
  type ItemRingkas,
} from "@/components/garda/halaman-pas";
import { Istilah } from "@/components/garda/istilah";
import { PageHeader } from "@/components/garda/page-header";
import { STATUS_ENTRI } from "@/components/garda/status-badge";
import { FilterSelect } from "@/components/master/filter-select";
import { Button } from "@/components/ui/button";
import type { EntriHarga, StatusEntri } from "@/lib/data/types";
import { GLOSARIUM } from "@/lib/glosarium";
import { formatAngka } from "@/lib/format";
import { useTabHalaman } from "@/lib/hooks/use-tab-halaman";
import { HARGA_PAGE_LIMIT, type HargaParams } from "@/lib/api/harga";
import { useEntriHarga, useRingkasanHarga } from "@/lib/query/hooks";
import { qk } from "@/lib/query/keys";
import { DetailEntriDialog } from "./detail-entri-dialog";
import {
  FACET_STATUS_ENTRI,
  useHargaBulkActions,
  useHargaColumns,
} from "./harga-table";

const PILIHAN_STATUS = [
  "semua",
  ...(Object.keys(STATUS_ENTRI) as StatusEntri[]),
] as const;
const getId = (r: EntriHarga) => r.id;

/** Urutan tampil grup status: yang butuh tindakan lebih dulu. */
const URUTAN_GRUP: StatusEntri[] = [
  "DIAJUKAN",
  "DIVALIDASI",
  "DRAF",
  "DITOLAK",
  "KONFLIK",
  "DIPUBLIKASI",
];
const GRUP_STATUS: GroupBy<EntriHarga> = {
  key: (r) => r.status,
  order: URUTAN_GRUP,
  label: (k) => STATUS_ENTRI[k]?.label ?? k,
  tone: (k) => STATUS_ENTRI[k]?.tone,
};

/**
 * Grup tabel dibentuk per halaman, jadi baris harus sudah terurut sebelum dipaginasi agar yang butuh tindakan
 * berada di halaman pertama. Di dalam status: deviasi terbesar, lalu terbaru.
 */
const urutPrioritas = (rows: EntriHarga[]) =>
  [...rows].sort(
    (a, b) =>
      URUTAN_GRUP.indexOf(a.status) - URUTAN_GRUP.indexOf(b.status) ||
      Math.abs(b.deviasiPct) - Math.abs(a.deviasiPct) ||
      Date.parse(b.dicatatPada) - Date.parse(a.dicatatPada),
  );

export function HargaPage() {
  const [pilihan, setPilihan] = useTabHalaman<StatusEntri | "semua">(
    PILIHAN_STATUS,
    "semua",
    "status",
  );
  const status = pilihan === "semua" ? undefined : pilihan;
  const query = useMemo<HargaParams>(
    () => (status ? { status } : {}),
    [status],
  );
  const { data, isLoading, error, refetch } = useEntriHarga(query);
  const baris = useMemo(() => data && urutPrioritas(data), [data]);
  const { data: ringkasan } = useRingkasanHarga();
  const columns = useHargaColumns();
  const actions = useHargaBulkActions(qk.harga.list(query));
  const [detail, setDetail] = useState<EntriHarga | null>(null);

  const selStatus = (
    s: StatusEntri,
    label: string,
    jumlah: number | undefined,
    keterangan: string,
    arti: string,
  ): ItemRingkas => ({
    label,
    nilai: jumlah === undefined ? "–" : `${formatAngka(jumlah)} entri`,
    keterangan,
    tone: STATUS_ENTRI[s].tone,
    arti,
    aktif: status === s,
    onClick: () => setPilihan(status === s ? "semua" : s),
  });
  const itemRingkasan: ItemRingkas[] = [
    selStatus(
      "DIAJUKAN",
      "Menunggu validasi",
      ringkasan?.diajukan,
      "Perlu diperiksa koordinator",
      "Entri 7 hari terakhir yang belum divalidasi. Klik untuk menampilkan semua entri berstatus ini.",
    ),
    selStatus(
      "DIVALIDASI",
      "Siap dipublikasi",
      ringkasan?.divalidasi,
      "Sudah divalidasi",
      "Entri 7 hari terakhir yang sudah divalidasi dan menunggu publikasi. Klik untuk menyaring.",
    ),
    selStatus(
      "DITOLAK",
      "Ditolak",
      ringkasan?.ditolak,
      "Dikembalikan ke petugas",
      "Entri 7 hari terakhir yang ditolak untuk survei ulang. Klik untuk menyaring.",
    ),
    selStatus(
      "DIPUBLIKASI",
      "Dipublikasikan",
      ringkasan?.dipublikasi,
      "Sudah terbit",
      "Entri 7 hari terakhir yang sudah dipublikasikan. Klik untuk menyaring.",
    ),
    {
      label: "Deviasi di atas 25%",
      nilai:
        ringkasan === undefined
          ? "–"
          : `${formatAngka(ringkasan.anomali)} entri`,
      keterangan: "Jauh dari median pasar",
      tone: "defisit",
      arti: GLOSARIUM.deviasi,
    },
  ];

  return (
    <HalamanPas>
      <PageHeader
        title="Validasi harga"
        description="Centang entri untuk memvalidasi, menolak, atau memublikasikan sekaligus; klik baris untuk melihat buktinya."
      />
      <RingkasanKeputusan
        items={itemRingkasan}
        label="Ringkasan validasi harga, 7 hari terakhir"
      />
      <IsiPas>
        <p className="shrink-0 text-xs text-muted-foreground">
          <Istilah kunci="deviasi">Deviasi</Istilah>: selisih harga terhadap
          median 7 hari di pasar yang sama.{" "}
          <span className="font-medium text-waspada-ink">
            Di atas 10% perlu dicermati
          </span>
          ,{" "}
          <span className="font-medium text-defisit-ink">
            di atas 25% periksa lebih dulu
          </span>
          . Ringkasan: 7 hari terakhir.
          {baris && baris.length >= HARGA_PAGE_LIMIT
            ? ` Tabel memuat ${formatAngka(HARGA_PAGE_LIMIT)} entri terbaru; pilih status untuk melihat yang lain.`
            : null}
        </p>
        <DataTable
          key={status ?? "semua"}
          isiPenuh
          data={baris}
          isLoading={isLoading}
          error={error}
          onCoba={() => void refetch()}
          columns={columns}
          getRowId={getId}
          entityLabel="entri"
          bulkActions={actions}
          hiddenColumns={["petugasNama"]}
          filterBar={
            <FilterSelect
              label="Status"
              value={status}
              onChange={(v) => setPilihan((v as StatusEntri) ?? "semua")}
              options={FACET_STATUS_ENTRI.options}
            />
          }
          searchPlaceholder="Cari komoditas, pasar, wilayah, atau petugas"
          rowTone={(r) =>
            Math.abs(r.deviasiPct) > 25
              ? "defisit"
              : Math.abs(r.deviasiPct) > 10
                ? "waspada"
                : undefined
          }
          groupBy={GRUP_STATUS}
          onRowClick={setDetail}
          empty={
            status
              ? {
                  title: `Tidak ada entri berstatus ${STATUS_ENTRI[status].label.toLowerCase()}`,
                  description:
                    "Ubah kata kunci, atau tampilkan semua status untuk melihat entri lain.",
                  action: (
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => setPilihan("semua")}
                    >
                      Tampilkan semua status
                    </Button>
                  ),
                }
              : data?.length === 0
                ? {
                    title: "Belum ada entri harga",
                    description:
                      "Entri muncul di sini setelah petugas mengirim harga dari aplikasi lapangan.",
                  }
                : undefined
          }
        />
      </IsiPas>
      <DetailEntriDialog entri={detail} onTutup={() => setDetail(null)} />
    </HalamanPas>
  );
}
