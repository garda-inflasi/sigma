"use client";

import { PanelTitle } from "@/components/garda/page-header";
import { StatusBadge } from "@/components/garda/status-badge";
import type { ApbdRingkas, PerkiraanBeras } from "@/lib/data/types";
import { formatAngka, formatPersen, formatTanggal } from "@/lib/format";
import { namaWilayahMl } from "@/lib/ml/label";

/**
 * Beras: produksi (BPS) dibanding konsumsi rumah tangga (Susenas). Bukan neraca resmi dan tidak menyebut
 * surplus, karena kebutuhan rumah makan, industri, benih, dan susut tidak ikut terhitung.
 */
export function PerkiraanBerasPanel({ data }: { data: PerkiraanBeras }) {
  const maks = Math.max(data.produksiBerasTon, data.konsumsiRumahTanggaTon);
  const baris = [
    { label: "Produksi beras", nilai: data.produksiBerasTon, warna: "bg-surplus" },
    { label: "Konsumsi rumah tangga", nilai: data.konsumsiRumahTanggaTon, warna: "bg-navy-600 dark:bg-data-400" },
  ];
  return (
    <section aria-label="Perkiraan beras" className="glass flex w-full flex-col gap-3 rounded-lg p-3.5">
      <PanelTitle
        title={`Beras Aceh ${data.tahun}`}
        description="Produksi dibanding konsumsi rumah tangga, dihitung dari angka BPS"
        actions={<StatusBadge tone="data">Perkiraan</StatusBadge>}
      />
      <p className="text-sm">
        Produksi sekitar{" "}
        <span className="num font-semibold">{formatAngka(data.rasio, 1)} kali</span> konsumsi rumah tangga.
      </p>
      <dl className="space-y-2.5">
        {baris.map((b) => (
          <div key={b.label}>
            <div className="flex items-baseline justify-between gap-3 text-sm">
              <dt>{b.label}</dt>
              <dd className="num font-semibold">{formatAngka(b.nilai)} ton</dd>
            </div>
            <div aria-hidden className="mt-1 h-2 overflow-hidden rounded-full bg-secondary">
              <div className={`h-full rounded-full ${b.warna}`} style={{ width: `${(b.nilai / maks) * 100}%` }} />
            </div>
          </div>
        ))}
      </dl>
      <p className="text-xs leading-relaxed text-muted-foreground">
        Ini bukan angka surplus: kebutuhan rumah makan, industri, benih, dan susut belum dihitung. Produksi padi{" "}
        {formatAngka(data.produksiGkgTon)} ton gabah kering giling × {formatAngka(data.faktorBeras, 4)} (rasio BPS Aceh
        2025). Konsumsi {formatAngka(data.konsumsiKgPerKapitaMinggu, 3)} kg per orang per minggu × penduduk{" "}
        {data.tahunPenduduk} ({formatAngka(data.penduduk)} jiwa).
      </p>
    </section>
  );
}

const pct = (v: number | null) => (v === null ? "–" : formatPersen(v, { digits: 1 }));

/** Ruang fiskal dan serapan belanja APBD dari DJPK, yang juga dipakai model sebagai data latih. */
export function ApbdPanel({ data }: { data: ApbdRingkas }) {
  const kab = [...data.perKabupaten].sort(
    (a, b) => (a.serapanBelanjaPct ?? Infinity) - (b.serapanBelanjaPct ?? Infinity),
  );
  return (
    <section
      aria-label="APBD"
      className="glass flex w-full flex-col gap-3 rounded-lg p-3.5 lg:max-h-full lg:min-h-0"
    >
      <PanelTitle title={`APBD ${data.tahun}`} description="Ruang fiskal dan serapan belanja, dari DJPK Kemenkeu" />
      <dl className="grid shrink-0 grid-cols-2 gap-2 text-sm">
        <div className="rounded-lg bg-secondary p-3">
          <dt className="text-xs text-muted-foreground">Ruang fiskal provinsi</dt>
          <dd className="num mt-1 text-xl font-semibold">{pct(data.ruangFiskalPct)}</dd>
          <dd className="text-[11px] text-muted-foreground">dari anggaran pendapatan</dd>
        </div>
        <div className="rounded-lg bg-secondary p-3">
          <dt className="text-xs text-muted-foreground">Serapan belanja provinsi</dt>
          <dd className="num mt-1 text-xl font-semibold">{pct(data.serapanBelanjaPct)}</dd>
          <dd className="text-[11px] text-muted-foreground">
            {data.serapanSejak ? `belum berubah sejak ${formatTanggal(data.serapanSejak, "MMMM yyyy")}` : "dari anggaran belanja"}
          </dd>
        </div>
      </dl>
      {kab.length > 0 && (
        <div className="scrollbar-thin max-h-[50dvh] overflow-y-auto lg:max-h-none lg:min-h-0">
          <table className="w-full text-[13px]">
            <caption className="sr-only">APBD per kab/kota, serapan terendah di atas</caption>
            <thead className="sticky top-0 bg-card text-left text-xs text-muted-foreground">
              <tr>
                <th className="py-1.5 font-medium">Kab/kota</th>
                <th className="py-1.5 text-right font-medium">Ruang fiskal</th>
                <th className="py-1.5 pr-1 text-right font-medium">Serapan</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {kab.map((k) => (
                <tr key={k.kode}>
                  <td className="py-1.5">{namaWilayahMl(k.kode)}</td>
                  <td className="num py-1.5 text-right">{pct(k.ruangFiskalPct)}</td>
                  <td className="num py-1.5 pr-1 text-right">{pct(k.serapanBelanjaPct)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
