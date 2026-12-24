"use client";

import { hrefHalaman } from "@/lib/rute/halaman";
import { ChevronDown, Info, ListTree } from "lucide-react";
import Link from "next/link";
import { useId, useState } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Shimmer } from "@/components/garda/shimmer";
import {
  PerubahanChip,
  StatusJadwalBadge,
} from "@/components/indikator/jadwal-ui";
import { Sparkline } from "@/components/motion/sparkline";
import {
  formatNilaiIndikator,
  keteranganAgregat,
  labelPeriode,
  labelRilisBerikutnya,
  namaWilayah,
  teksNilaiIndikator,
  type IndikatorEksekutif,
  type KelompokMakro,
  type NilaiWilayahMakro,
} from "@/lib/api/indikator";
import { useCan } from "@/lib/auth/session-context";
import { kabupatenByKode } from "@/lib/data/reference";
import { garda } from "@/lib/design/tokens";
import { formatAngka } from "@/lib/format";
import { waktuWib } from "@/lib/ml/label";
import { useMakroEksekutif } from "@/lib/query/indikator-hooks";
import { cn } from "@/lib/utils";

/** Tautan detail indikator di katalog (`?id=` di-encode karena id memuat `:`). */
export const hrefIndikator = (id: string) =>
  hrefHalaman("/data/indikator", { id });

const namaWilayahUtama = (kode: string) =>
  kode === "11" ? "Aceh" : (kabupatenByKode[kode]?.nama ?? namaWilayah(kode));

/**
 * Tab "Makro" Ringkasan Dewan Pengarah: seluruh indikator BPS WebAPI per kelompok, lengkap dengan nilai terakhir,
 * perubahan, pembanding Indonesia, tren, status jadwal data, dan peringkat kab/kota.
 */
export function TabMakro() {
  const { data, isLoading, error, refetch } = useMakroEksekutif();
  const lihatKatalog = useCan("sumber.lihat");

  if (!data && isLoading) {
    return (
      <div
        role="status"
        aria-label="Memuat indikator makro"
        className="grid gap-2.5 sm:grid-cols-2 xl:grid-cols-3"
      >
        {Array.from({ length: 6 }, (_, i) => (
          <Shimmer key={i} className="h-48 w-full rounded-lg" />
        ))}
      </div>
    );
  }
  if (!data) {
    return (
      <PanelGalat
        judul="Indikator makro gagal dimuat"
        error={error}
        onCoba={() => void refetch()}
      />
    );
  }
  if (data.kelompok.length === 0) {
    return (
      <EmptyState
        className="glass rounded-lg"
        title="Belum ada indikator makro BPS"
        description="Indikator muncul setelah crawler BPS WebAPI menyimpan data. Status tiap dataset ada di jadwal & validitas data."
        action={
          lihatKatalog ? (
            <Link
              href="/data/indikator/jadwal"
              className="text-[13px] font-medium text-data-700 underline-offset-4 hover:underline dark:text-data-300"
            >
              Buka jadwal & validitas data
            </Link>
          ) : undefined
        }
      />
    );
  }

  const semua = data.kelompok.flatMap((k) => k.indikator);
  const wajib = semua.filter((i) => i.jadwal.wajib_tarik).length;

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
        <p>
          <span className="num font-medium text-foreground">
            {formatAngka(semua.length)}
          </span>{" "}
          indikator BPS dalam{" "}
          <span className="num font-medium text-foreground">
            {formatAngka(data.kelompok.length)}
          </span>{" "}
          kelompok
          {data.dihitung_pada
            ? ` · dihitung ${waktuWib(data.dihitung_pada)}`
            : ""}
          {wajib > 0 && (
            <>
              {" · "}
              <span className="font-medium text-defisit-ink dark:text-rose-300">
                {formatAngka(wajib)} wajib tarik ulang
              </span>
            </>
          )}
        </p>
        {lihatKatalog && (
          <Link
            href="/data/indikator"
            className="inline-flex items-center gap-1 font-medium text-data-700 underline-offset-4 hover:underline dark:text-data-300"
          >
            <ListTree className="size-3.5" aria-hidden /> Katalog indikator
          </Link>
        )}
      </div>

      {data.catatan.length > 0 && (
        <aside
          aria-label="Catatan indikator makro"
          className="flex gap-2 rounded-md border border-border bg-secondary/40 px-3 py-2 text-xs text-muted-foreground"
        >
          <Info className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          <ul className="space-y-0.5">
            {data.catatan.map((c) => (
              <li key={c}>{c}</li>
            ))}
          </ul>
        </aside>
      )}

      {data.kelompok.map((k) => (
        <SeksiKelompok key={k.kategori} k={k} lihatKatalog={lihatKatalog} />
      ))}
    </div>
  );
}

function SeksiKelompok({
  k,
  lihatKatalog,
}: {
  k: KelompokMakro;
  lihatKatalog: boolean;
}) {
  const idJudul = useId();
  return (
    <section aria-labelledby={idJudul} className="space-y-2">
      <div className="flex items-baseline justify-between gap-2">
        <h2
          id={idJudul}
          className="text-display-sm font-semibold text-navy-900 dark:text-white"
        >
          {k.judul}
        </h2>
        <span className="text-xs text-muted-foreground">
          {formatAngka(k.indikator.length)} indikator
        </span>
      </div>
      <ul
        aria-label={`Indikator ${k.judul}`}
        className="grid gap-2.5 sm:grid-cols-2 xl:grid-cols-3"
      >
        {k.indikator.map((i) => (
          <li key={i.id} className="min-w-0">
            <KartuIndikatorMakro i={i} lihatKatalog={lihatKatalog} />
          </li>
        ))}
      </ul>
    </section>
  );
}

export function KartuIndikatorMakro({
  i,
  lihatKatalog,
}: {
  i: IndikatorEksekutif;
  lihatKatalog: boolean;
}) {
  const idJudul = useId();
  const idTabel = useId();
  const [buka, setBuka] = useState(false);
  const f = i.nilai !== null ? formatNilaiIndikator(i.nilai, i.satuan) : null;
  const agregat = keteranganAgregat(i.agregat);
  const awal = i.tren[0];
  const akhir = i.tren[i.tren.length - 1];
  return (
    <article
      aria-labelledby={idJudul}
      className="glass flex h-full flex-col gap-2 rounded-lg p-3.5"
    >
      <div className="flex items-start justify-between gap-2">
        <h3
          id={idJudul}
          className="min-w-0 text-[13px] leading-snug font-semibold text-foreground"
        >
          {i.nama}
        </h3>
        <StatusJadwalBadge status={i.jadwal.status} className="shrink-0" />
      </div>

      <div className="flex items-end justify-between gap-3">
        <div className="min-w-0">
          <p className="num text-display-md leading-tight font-semibold text-foreground">
            {f ? f.angka : "–"}
            {f?.satuan === "%" && "%"}
            {agregat && (
              <sup className="ml-0.5 text-xs text-muted-foreground" aria-hidden>
                *
              </sup>
            )}
            {f && f.satuan && f.satuan !== "%" && (
              <span className="ml-1 text-xs font-normal text-muted-foreground">
                {f.satuan}
              </span>
            )}
          </p>
          <p className="text-xs text-muted-foreground">
            {namaWilayahUtama(i.wilayah_kode)} ·{" "}
            {labelPeriode(i.periode, i.frekuensi)}
          </p>
        </div>
        {i.tren.length >= 2 && (
          <div className="shrink-0">
            <Sparkline
              data={i.tren.map((t) => t.nilai)}
              width={96}
              height={32}
              color={garda.data[600]}
            />
            <span className="sr-only">
              {`Tren ${i.tren.length} periode: ${teksNilaiIndikator(awal.nilai, i.satuan)} (${labelPeriode(awal.periode, i.frekuensi)}) ke ${teksNilaiIndikator(akhir.nilai, i.satuan)} (${labelPeriode(akhir.periode, i.frekuensi)}).`}
            </span>
          </div>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
        <PerubahanChip perubahan={i.perubahan} jenis={i.jenis_perubahan} />
        {i.nilai_sebelumnya !== null && (
          <span>vs {teksNilaiIndikator(i.nilai_sebelumnya, i.satuan)} periode sebelumnya</span>
        )}
      </div>

      {i.pembanding && (
        <p className="text-xs text-muted-foreground">
          {i.pembanding.nama}:{" "}
          <span className="num font-medium text-foreground">
            {teksNilaiIndikator(i.pembanding.nilai, i.satuan)}
          </span>
          {i.pembanding.periode && i.pembanding.periode !== i.periode
            ? ` (${labelPeriode(i.pembanding.periode, i.frekuensi)})`
            : ""}
        </p>
      )}

      <p className="text-[11px] text-muted-foreground">
        Rilis berikutnya {labelRilisBerikutnya(i.jadwal)}
        {i.jadwal.periode_berikutnya
          ? ` (periode ${labelPeriode(i.jadwal.periode_berikutnya, i.frekuensi)})`
          : ""}
      </p>
      {i.jadwal.wajib_tarik && i.jadwal.rekomendasi && (
        <p className="text-[11px] text-defisit-ink dark:text-rose-300">
          {i.jadwal.rekomendasi}
        </p>
      )}
      {agregat && (
        <p className="text-[11px] text-muted-foreground">* {agregat}</p>
      )}

      <div className="mt-auto flex flex-wrap items-center justify-between gap-2 border-t border-border pt-2 text-xs">
        {i.per_wilayah.length > 0 ? (
          <button
            type="button"
            aria-expanded={buka}
            aria-controls={idTabel}
            onClick={() => setBuka((b) => !b)}
            className="inline-flex items-center gap-1 font-medium text-foreground hover:underline"
          >
            <ChevronDown
              className={cn(
                "size-3.5 transition-transform",
                buka && "rotate-180",
              )}
              aria-hidden
            />
            {buka
              ? "Tutup peringkat"
              : `Peringkat ${formatAngka(i.per_wilayah.length)} kab/kota`}
          </button>
        ) : (
          <span className="text-muted-foreground">Hanya tingkat provinsi</span>
        )}
        {lihatKatalog && (
          <Link
            href={hrefIndikator(i.id)}
            className="font-medium text-data-700 underline-offset-4 hover:underline dark:text-data-300"
          >
            Detail <span className="sr-only">{i.nama}</span>
          </Link>
        )}
      </div>
      {buka && (
        <div id={idTabel}>
          <TabelPerWilayah
            nama={i.nama}
            rows={i.per_wilayah}
            satuan={i.satuan}
            frekuensi={i.frekuensi}
          />
        </div>
      )}
    </article>
  );
}

function TabelPerWilayah({
  nama,
  rows,
  satuan,
  frekuensi,
}: {
  nama: string;
  rows: NilaiWilayahMakro[];
  satuan: string;
  frekuensi: string;
}) {
  const periodeSeragam = rows.every((r) => r.periode === rows[0]?.periode);
  return (
    <div className="scrollbar-thin max-h-72 overflow-auto rounded-md border border-border">
      <table
        aria-label={`Peringkat kab/kota ${nama}`}
        className="w-full border-collapse text-xs"
      >
        <thead className="sticky top-0 bg-card">
          <tr className="text-muted-foreground">
            <th
              scope="col"
              className="w-8 border-b border-border px-2 py-1.5 text-right font-medium"
            >
              #
            </th>
            <th
              scope="col"
              className="border-b border-border px-2 py-1.5 text-left font-medium"
            >
              Kab/kota
            </th>
            {!periodeSeragam && (
              <th
                scope="col"
                className="border-b border-border px-2 py-1.5 text-left font-medium"
              >
                Periode
              </th>
            )}
            <th
              scope="col"
              className="border-b border-border px-2 py-1.5 text-right font-medium"
            >
              Nilai
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r, idx) => (
            <tr key={r.wilayah_kode} className="hover:bg-secondary/50">
              <td className="num border-b border-border px-2 py-1 text-right text-muted-foreground">
                {idx + 1}
              </td>
              <th
                scope="row"
                className="border-b border-border px-2 py-1 text-left font-normal text-foreground"
              >
                {r.wilayah_nama}
              </th>
              {!periodeSeragam && (
                <td className="border-b border-border px-2 py-1 whitespace-nowrap text-muted-foreground">
                  {labelPeriode(r.periode, frekuensi)}
                </td>
              )}
              <td className="num border-b border-border px-2 py-1 text-right whitespace-nowrap">
                {teksNilaiIndikator(r.nilai, satuan)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {periodeSeragam && rows[0] && (
        <p className="px-2 py-1 text-[11px] text-muted-foreground">
          Periode {labelPeriode(rows[0].periode, frekuensi)}
        </p>
      )}
    </div>
  );
}
