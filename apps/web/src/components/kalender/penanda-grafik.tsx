"use client";

import { useMemo } from "react";
import { ReferenceArea, ReferenceLine } from "recharts";
import { BATAS_HALAMAN_KALENDER, type Peristiwa } from "@/lib/api/kalender";
import { useCan } from "@/lib/auth/session-context";
import { potongRentang, selisihHari } from "@/lib/kalender/kisi";
import { metaKategori, teksRentang } from "@/lib/kalender/tampilan";
import { useDaftarKalender } from "@/lib/query/kalender-hooks";
import { cn } from "@/lib/utils";

export interface PenandaKalender {
  id: string;
  /** Nomor di grafik, dijelaskan di legenda. */
  nomor: number;
  nama: string;
  kategori: Peristiwa["kategori"];
  dari: string;
  sampai: string;
  teks: string;
  perkiraan: boolean;
}

export interface HasilPenanda {
  items: PenandaKalender[];
  gagal: boolean;
}

export function susunPenanda(
  daftar: readonly Peristiwa[],
  dari: string,
  sampai: string,
): PenandaKalender[] {
  return daftar
    .filter((p) => p.status === "DISETUJUI")
    .flatMap((p) => {
      const r = potongRentang(p, dari, sampai);
      return r ? [{ p, r }] : [];
    })
    .sort((a, b) => a.r.dari.localeCompare(b.r.dari))
    .map(({ p, r }, i) => ({
      id: p.id,
      nomor: i + 1,
      nama: p.nama,
      kategori: p.kategori,
      ...r,
      teks: teksRentang(p.tanggal_mulai, p.tanggal_selesai),
      perkiraan: p.kepastian === "PERKIRAAN",
    }));
}

/**
 * Peristiwa disetujui pada rentang grafik untuk satu kabupaten. Tanpa izin `kalender.lihat` tidak ada permintaan;
 * kegagalan hanya menghilangkan penanda, grafik harga tetap tampil.
 */
export function usePenandaKalender(
  tanggal: readonly string[],
  kabupaten: string | undefined,
): HasilPenanda {
  const boleh = useCan("kalender.lihat");
  let dari = "";
  let sampai = "";
  for (const t of tanggal) {
    const h = t.slice(0, 10);
    if (!dari || h < dari) dari = h;
    if (h > sampai) sampai = h;
  }
  const { data, isError } = useDaftarKalender(
    {
      dari,
      sampai,
      status: "DISETUJUI",
      kabupaten,
      limit: BATAS_HALAMAN_KALENDER,
    },
    { enabled: boleh && !!dari && !!kabupaten },
  );
  return useMemo(
    () => ({
      items: data ? susunPenanda(data.data, dari, sampai) : [],
      gagal: isError,
    }),
    [data, isError, dari, sampai],
  );
}

/** Elemen Recharts penanda; `keTs` mengikuti zona waktu sumbu grafik pemakainya. */
export function elemenPenanda(
  penanda: HasilPenanda | undefined,
  keTs: (tanggal: string) => number,
) {
  return (penanda?.items ?? []).map((p) => {
    const label = {
      value: String(p.nomor),
      position: "insideBottom" as const,
      fontSize: 10,
      fill: "var(--muted-foreground)",
    };
    const umum = {
      stroke: "currentColor",
      strokeDasharray: p.perkiraan ? "2 3" : undefined,
      className: metaKategori(p.kategori).tinta,
      label,
    };
    return selisihHari(p.dari, p.sampai) === 0 ? (
      <ReferenceLine key={p.id} x={keTs(p.dari)} {...umum} />
    ) : (
      <ReferenceArea
        key={p.id}
        x1={keTs(p.dari)}
        x2={keTs(p.sampai)}
        fill="currentColor"
        fillOpacity={0.08}
        strokeOpacity={0.4}
        {...umum}
      />
    );
  });
}

export function LegendaPenanda({ penanda }: { penanda?: HasilPenanda }) {
  if (penanda?.gagal)
    return (
      <p className="shrink-0 text-[11px] text-muted-foreground">
        Penanda Kalender Aceh tidak dapat dimuat.
      </p>
    );
  if (!penanda?.items.length) return null;
  return (
    <ul
      aria-label="Peristiwa kalender di grafik"
      // Bergulir mendatar agar tinggi grafik tetap; bisa digulir dengan papan ketik.
      tabIndex={0}
      className="no-scrollbar flex shrink-0 gap-x-3 overflow-x-auto rounded text-[11px] whitespace-nowrap text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      {penanda.items.map((p) => (
        <li key={p.id} className="flex items-center gap-1">
          <span className="num font-semibold text-foreground">{p.nomor}</span>
          <span
            aria-hidden
            className={cn("size-2 rounded-full", metaKategori(p.kategori).isi)}
          />
          {p.nama} ({p.teks}
          {p.perkiraan && ", perkiraan"})
        </li>
      ))}
    </ul>
  );
}
