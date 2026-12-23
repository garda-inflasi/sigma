"use client";

import { ClipboardCheck } from "lucide-react";
import { EmptyState } from "@/components/garda/empty-state";
import { IsiPas, PanelPas } from "@/components/garda/halaman-pas";
import { PanelGalat } from "@/components/garda/panel-galat";
import { ListSkeleton } from "@/components/garda/shimmer";
import { StatusBadge } from "@/components/garda/status-badge";
import { Button } from "@/components/ui/button";
import {
  BATAS_HALAMAN_KALENDER,
  pesanGalatKalender,
  type FilterKalender,
  type Peristiwa,
} from "@/lib/api/kalender";
import { bedaPeristiwa } from "@/lib/kalender/aksi";
import { waktuWib } from "@/lib/ml/label";
import {
  useDaftarKalender,
  useDetailKalender,
  useHakKalender,
} from "@/lib/query/kalender-hooks";
import { LabelKategori, LencanaPerkiraan } from "./bagian";
import { BedaTabel } from "./beda-tabel";
import { TombolKeputusan } from "./peristiwa-aksi";

/** Kueri antrean; dipakai juga untuk lencana jumlah di tab. */
export const FILTER_ANTREAN: FilterKalender = {
  status: "DIAJUKAN",
  limit: BATAS_HALAMAN_KALENDER,
};

export function TabPersetujuan({ onBuka }: { onBuka: (id: string) => void }) {
  const { setujui } = useHakKalender();
  const { data, error, isLoading, refetch } = useDaftarKalender(FILTER_ANTREAN);
  if (error && !data)
    return (
      <PanelGalat
        judul="Antrean persetujuan gagal dimuat"
        error={error}
        onCoba={() => void refetch()}
      />
    );
  if (isLoading || !data)
    return (
      <PanelPas>
        <ListSkeleton />
      </PanelPas>
    );
  return (
    <IsiPas>
      <PanelPas
        judul="Menunggu persetujuan"
        deskripsi={
          setujui
            ? "Periksa isinya, lalu setujui atau tolak."
            : "Anda dapat melihat antrean; keputusan dibuat pemegang izin persetujuan."
        }
      >
        {data.data.length === 0 ? (
          <EmptyState
            icon={ClipboardCheck}
            title="Tidak ada usulan"
            description="Semua usulan sudah diputuskan."
          />
        ) : (
          <ul aria-label="Antrean persetujuan" className="flex flex-col gap-3">
            {data.data.map((p) => (
              <li key={p.id}>
                <Usulan p={p} onBuka={onBuka} />
              </li>
            ))}
          </ul>
        )}
      </PanelPas>
    </IsiPas>
  );
}

function Usulan({
  p,
  onBuka,
}: {
  p: Peristiwa;
  onBuka: (id: string) => void;
}) {
  const revisi = p.menggantikan_id !== null;
  // Daftar tidak membawa `sebelumnya`; hanya revisi yang perlu mengambil detailnya.
  const detail = useDetailKalender(revisi ? p.id : null);
  const sebelumnya = detail.data?.sebelumnya ?? null;
  const siap = !revisi || !!sebelumnya;
  return (
    <article
      aria-label={`Usulan ${p.nama}`}
      className="flex min-w-0 flex-col gap-3 rounded-lg border border-border p-3"
    >
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="text-sm font-semibold">{p.nama}</h3>
        <StatusBadge tone="data" dot={false}>
          {revisi ? "Revisi" : "Peristiwa baru"}
        </StatusBadge>
        <LabelKategori kategori={p.kategori} />
        {p.kepastian === "PERKIRAAN" && <LencanaPerkiraan />}
        <Button
          variant="ghost"
          size="sm"
          className="ml-auto"
          onClick={() => onBuka(p.id)}
        >
          Detail
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        Diajukan oleh{" "}
        <span className="font-medium text-foreground">
          {p.diajukan_oleh?.nama ?? "pengguna tak dikenal"}
        </span>{" "}
        · {waktuWib(p.diajukan_pada)}
      </p>
      {siap ? (
        <BedaTabel
          baris={bedaPeristiwa(sebelumnya, detail.data ?? p)}
          baru={!revisi}
        />
      ) : detail.error ? (
        <p role="alert" className="text-[13px] text-destructive">
          Perbandingan gagal dimuat: {pesanGalatKalender(detail.error)}{" "}
          <button
            type="button"
            className="underline underline-offset-4"
            onClick={() => void detail.refetch()}
          >
            Coba lagi
          </button>
        </p>
      ) : (
        <p role="status" className="text-[13px] text-muted-foreground">
          {detail.data
            ? "Isi sebelumnya tidak tersedia, jadi belum dapat dibandingkan."
            : "Memuat perbandingan…"}
        </p>
      )}
      <TombolKeputusan p={detail.data ?? p} siap={siap} />
    </article>
  );
}
