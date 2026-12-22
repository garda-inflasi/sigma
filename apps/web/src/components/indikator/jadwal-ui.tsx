"use client";

import {
  ArrowDownRight,
  ArrowUpRight,
  Loader2,
  Minus,
  RotateCcw,
} from "lucide-react";
import { MetaGrid, MetaItem } from "@/components/garda/inspector";
import { StatusBadge } from "@/components/garda/status-badge";
import { Button } from "@/components/ui/button";
import {
  SUMBER_TANPA_TARIK_MANUAL,
  labelPeriode,
  labelRilisBerikutnya,
  labelSumber,
  labelTanggal,
  teksPerubahan,
  type Jadwal,
  type JenisPerubahan,
} from "@/lib/api/indikator";
import { toneClass } from "@/lib/design/tokens";
import { formatAngka } from "@/lib/format";
import { waktuWib } from "@/lib/ml/label";
import { useBolehTarikUlang, useTarikUlang } from "@/lib/query/indikator-hooks";
import { cn } from "@/lib/utils";
import { metaStatusJadwal, metaStatusTarik } from "./status";

export function StatusJadwalBadge({
  status,
  className,
}: {
  status: string;
  className?: string;
}) {
  const m = metaStatusJadwal(status);
  return (
    <span title={m.arti || undefined} className="inline-flex">
      <StatusBadge tone={m.tone} className={className}>
        {m.label}
      </StatusBadge>
    </span>
  );
}

/**
 * Perubahan terhadap periode sebelumnya. Arah naik/turun tidak diberi warna baik/buruk: untuk sebagian indikator
 * (inflasi, pengangguran) naik itu buruk, untuk yang lain (NTP, PDRB) baik.
 */
export function PerubahanChip({
  perubahan,
  jenis,
  className,
}: {
  perubahan: number | null;
  jenis: JenisPerubahan;
  className?: string;
}) {
  const p = teksPerubahan(perubahan, jenis);
  if (!p) return null;
  const Ikon =
    p.arah === "naik"
      ? ArrowUpRight
      : p.arah === "turun"
        ? ArrowDownRight
        : Minus;
  return (
    <span
      title={p.kalimat}
      className={cn(
        "num inline-flex h-5 items-center gap-0.5 rounded-md bg-secondary px-1.5 text-[11px] font-medium whitespace-nowrap text-foreground",
        className,
      )}
    >
      <Ikon className="size-3 shrink-0" aria-hidden />
      <span aria-hidden>{p.teks}</span>
      <span className="sr-only">{p.kalimat}</span>
    </span>
  );
}

/** Status crawler dari `useCrawlerBerjalan`: sedang berjalan dan sumber yang ditarik (kosong = semua sumber). */
export interface StatusCrawler {
  berjalan: boolean;
  sumber: string[];
}

/**
 * Tombol tarik ulang satu sumber (seluruh datasetnya). Hanya dirender untuk pemegang `sumber.kelola`/`model.kelola`;
 * nonaktif selama crawler berjalan atau permintaan sedang dikirim, dan untuk data lapangan (disinkronkan tiap jam).
 */
export function TombolTarikUlang({
  sumber,
  crawler,
  wajib = false,
  className,
}: {
  sumber: string;
  crawler: StatusCrawler;
  /** Dataset wajib tarik: tombol ditonjolkan. */
  wajib?: boolean;
  className?: string;
}) {
  const boleh = useBolehTarikUlang();
  const tarik = useTarikUlang();
  if (!boleh) return null;
  const lapangan = sumber === SUMBER_TANPA_TARIK_MANUAL;
  const sedangDitarik =
    tarik.isPending || (crawler.berjalan && (crawler.sumber.length === 0 || crawler.sumber.includes(sumber)));
  const judul = lapangan
    ? "Data lapangan disinkronkan otomatis tiap jam"
    : crawler.berjalan
      ? "Crawler sedang berjalan; tunggu sampai selesai"
      : `Tarik ulang seluruh dataset ${labelSumber(sumber)} sekarang`;
  return (
    <Button
      size="sm"
      variant={wajib && !lapangan ? "default" : "outline"}
      className={cn("h-7 px-2.5 text-xs", className)}
      disabled={lapangan || crawler.berjalan || tarik.isPending}
      title={judul}
      aria-label={`Tarik ulang sumber ${sumber}`}
      onClick={(e) => {
        e.stopPropagation();
        tarik.mutate(sumber);
      }}
    >
      {sedangDitarik ? (
        <Loader2 className="size-3 animate-spin" aria-hidden />
      ) : (
        <RotateCcw className="size-3" aria-hidden />
      )}
      {sedangDitarik ? "Menarik…" : "Tarik ulang"}
    </Button>
  );
}

/** Kotak jadwal di detail indikator: status, rekomendasi, kapan terakhir ditarik, berlaku sampai, rilis berikutnya. */
export function KotakJadwal({
  jadwal,
  frekuensi,
  sumber,
  crawler,
}: {
  jadwal: Jadwal;
  frekuensi: string;
  sumber: string;
  crawler: StatusCrawler;
}) {
  const m = metaStatusJadwal(jadwal.status);
  const tarik = metaStatusTarik(jadwal.status_tarik_terakhir);
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <StatusJadwalBadge status={jadwal.status} />
          {jadwal.wajib_tarik && (
            <span className="text-xs font-medium text-defisit-ink dark:text-rose-300">
              Wajib tarik ulang
            </span>
          )}
        </div>
        <TombolTarikUlang
          sumber={sumber}
          crawler={crawler}
          wajib={jadwal.wajib_tarik}
        />
      </div>
      {jadwal.rekomendasi && (
        <p
          className={cn(
            "rounded-md px-3 py-2 text-[13px] leading-snug",
            jadwal.wajib_tarik ? toneClass[m.tone].soft : "bg-secondary/60",
            jadwal.wajib_tarik ? toneClass[m.tone].text : "text-foreground",
          )}
        >
          <span className="font-medium">Rekomendasi: </span>
          {jadwal.rekomendasi}
        </p>
      )}
      <MetaGrid>
        <MetaItem label="Periode terakhir">
          {labelPeriode(jadwal.periode_terakhir, frekuensi)}
        </MetaItem>
        <MetaItem label="Periode berikutnya">
          {labelPeriode(jadwal.periode_berikutnya, frekuensi)}
        </MetaItem>
        <MetaItem label="Tarik terakhir">
          {jadwal.tarik_terakhir
            ? waktuWib(jadwal.tarik_terakhir)
            : "Belum pernah"}
          {jadwal.status_tarik_terakhir && (
            <span
              className={cn(
                "block text-xs font-normal",
                toneClass[tarik.tone].text,
              )}
            >
              {tarik.label}
            </span>
          )}
        </MetaItem>
        <MetaItem label="Tarik berhasil terakhir">
          {jadwal.tarik_berhasil_terakhir
            ? waktuWib(jadwal.tarik_berhasil_terakhir)
            : "Belum ada"}
        </MetaItem>
        <MetaItem label="Berlaku sampai">
          {labelTanggal(jadwal.berlaku_sampai)}
        </MetaItem>
        <MetaItem label="Rilis berikutnya">
          {labelRilisBerikutnya(jadwal)}
        </MetaItem>
        <MetaItem label="Tarik ulang pada">
          {labelTanggal(jadwal.tarik_ulang_pada)}
        </MetaItem>
        <MetaItem label="Batas umur data">
          {jadwal.sla_hari !== null
            ? `${formatAngka(jadwal.sla_hari)} hari`
            : "–"}
        </MetaItem>
        {jadwal.jadwal_rilis && (
          <MetaItem label="Jadwal rilis" wide>
            {jadwal.jadwal_rilis}
          </MetaItem>
        )}
      </MetaGrid>
    </div>
  );
}
