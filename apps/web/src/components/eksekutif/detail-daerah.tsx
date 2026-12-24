"use client";

import { ArrowDownLeft, ArrowUpRight, Ship, Truck } from "lucide-react";
import { StatusBadge } from "@/components/garda/status-badge";
import type { PerubahanHargaWilayah } from "@/lib/api/ml";
import type { AliranPemerataan } from "@/lib/data/types";
import { formatAngka, formatRupiah } from "@/lib/format";
import {
  LABEL_METODE,
  META_KATEGORI,
  META_LANGKAH,
  META_NERACA,
  formatPersenBertanda,
  formatPp,
  peranTetangga,
  teksNeraca,
  type DetailDaerah,
} from "@/lib/peta/pemerataan";
import { cn } from "@/lib/utils";

const jam = (j: number) => `${formatAngka(j, 1)} jam`;

/**
 * Rincian satu kab/kota: penyebab, tetangga dan perannya, aliran masuk/keluar, langkah rekomendasi, dan estimasi
 * dampaknya. Tetangga dan paket langkah berasal dari analisis spasial (izin `spasial.lihat`).
 */
export function DetailDaerahPanel({
  detail,
  perubahan,
  bolehSpasial,
  memuatSpasial,
  galatSpasial = false,
  onPilih,
  className,
}: {
  detail: DetailDaerah | null;
  perubahan?: PerubahanHargaWilayah;
  bolehSpasial: boolean;
  memuatSpasial: boolean;
  galatSpasial?: boolean;
  onPilih: (kode: string) => void;
  className?: string;
}) {
  if (!detail)
    return (
      <section
        aria-label="Rincian daerah"
        className={cn(
          "glass rounded-lg p-3.5 text-sm text-muted-foreground",
          className,
        )}
      >
        Pilih kab/kota di peta atau daftar prioritas untuk melihat penyebab,
        tetangga, dan rekomendasinya.
      </section>
    );

  const { daerah: d } = detail;
  const penyebab =
    detail.wilayah && detail.wilayah.penyebab.length > 0
      ? detail.wilayah.penyebab.map((p) => ({
          teks: p.ringkasan,
          kelompok: p.kelompok,
          bobot: p.bobot,
        }))
      : d.penyebabRingkas.map((t) => ({
          teks: t,
          kelompok: "",
          bobot: null as number | null,
        }));
  const catatanSpasial = !bolehSpasial
    ? "Analisis tetangga butuh izin melihat data spasial."
    : memuatSpasial
      ? "Memuat analisis tetangga…"
      : galatSpasial && !detail.wilayah
        ? "Analisis tetangga gagal dimuat; coba lagi beberapa saat."
        : null;

  return (
    <section
      aria-labelledby="judul-detail-daerah"
      aria-live="polite"
      className={cn(
        "glass flex min-w-0 flex-col gap-3 rounded-lg p-3.5",
        className,
      )}
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h2
            id="judul-detail-daerah"
            className="text-display-sm font-semibold text-navy-900 dark:text-white"
          >
            {d.nama}
          </h2>
          <p className="text-[11px] text-muted-foreground">
            {LABEL_METODE[d.metode]}
          </p>
        </div>
        <div className="flex flex-wrap gap-1">
          <StatusBadge tone={META_NERACA[d.statusNeraca].tone}>
            {META_NERACA[d.statusNeraca].label}
          </StatusBadge>
          <StatusBadge tone={META_KATEGORI[d.kategoriSpasial].tone} dot={false}>
            {META_KATEGORI[d.kategoriSpasial].label}
          </StatusBadge>
        </div>
      </header>

      {perubahan && (
        <p className="rounded-md border border-border bg-card/60 px-2.5 py-1.5 text-[13px]">
          Harga {perubahan.jendela} hari terakhir:{" "}
          {perubahan.komoditas ? (
            <>
              {perubahan.komoditas.toLowerCase()}{" "}
              <span className="num font-semibold">
                {formatPersenBertanda(perubahan.perubahanPct, 1)}
              </span>
              , yang paling menonjol dari {perubahan.jumlahKomoditas} komoditas
            </>
          ) : (
            "semua komoditas tetap"
          )}
        </p>
      )}

      <dl className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-3">
        <Metrik
          label="Inflasi m-t-m"
          nilai={formatPersenBertanda(d.inflasiMtmPct)}
        />
        <Metrik
          label="Inflasi y-o-y"
          nilai={formatPersenBertanda(d.inflasiYoyPct)}
        />
        <Metrik
          label="Andil ke provinsi"
          nilai={
            d.andilProvinsiPct === null
              ? "–"
              : `${formatAngka(d.andilProvinsiPct, 3)} pp`
          }
        />
        <Metrik
          label="Skor risiko"
          nilai={`${formatAngka(d.skorRisiko)}/100`}
        />
        <Metrik label="Neraca" nilai={teksNeraca(d)} />
        <Metrik
          label="Komoditas pemicu"
          nilai={d.komoditasPemicu.join(", ") || "–"}
        />
      </dl>

      <Bagian judul="Penyebab utama">
        {penyebab.length === 0 ? (
          <p className="text-xs text-muted-foreground">
            Belum ada penjelasan penyebab.
          </p>
        ) : (
          <ul aria-label={`Penyebab ${d.nama}`} className="space-y-1">
            {penyebab.map((p) => (
              <li key={p.teks} className="flex items-start gap-2 text-[13px]">
                <span
                  aria-hidden
                  className="mt-1.5 size-1.5 shrink-0 rounded-full bg-defisit"
                />
                <span className="min-w-0 flex-1">
                  {p.teks}
                  {p.kelompok && (
                    <span className="ml-1 text-[11px] text-muted-foreground">
                      ({p.kelompok.toLowerCase()}
                      {p.bobot !== null && `, ${formatAngka(p.bobot * 100)}%`})
                    </span>
                  )}
                </span>
              </li>
            ))}
          </ul>
        )}
      </Bagian>

      <Bagian judul="Tetangga & perannya">
        {catatanSpasial ? (
          <p className="text-xs text-muted-foreground">{catatanSpasial}</p>
        ) : detail.tetangga.length === 0 ? (
          <p className="text-xs text-muted-foreground">
            Belum ada data ketetanggaan.
          </p>
        ) : (
          <ul
            aria-label={`Tetangga ${d.nama}`}
            className="divide-y divide-border rounded-md border border-border"
          >
            {detail.tetangga.map((t) => {
              const peran = peranTetangga(t.statusNeraca);
              return (
                <li key={t.kode}>
                  <button
                    type="button"
                    onClick={() => onPilih(t.kode)}
                    className="flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[13px] hover:bg-secondary/60"
                  >
                    {t.jenis === "LAUT" ? (
                      <Ship
                        className="size-3.5 shrink-0 text-muted-foreground"
                        aria-label="Laut"
                      />
                    ) : (
                      <Truck
                        className="size-3.5 shrink-0 text-muted-foreground"
                        aria-label="Darat"
                      />
                    )}
                    <span className="min-w-0 flex-1 truncate font-medium">
                      {t.nama}
                    </span>
                    <span className="num text-[11px] text-muted-foreground">
                      {jam(t.jamTempuh)}
                    </span>
                    <StatusBadge tone={peran.tone} className="h-5 text-[10px]">
                      {peran.label}
                    </StatusBadge>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </Bagian>

      {(detail.masuk.length > 0 || detail.keluar.length > 0) && (
        <Bagian judul="Aliran pemerataan">
          <ul aria-label={`Aliran ${d.nama}`} className="space-y-1 text-[13px]">
            {detail.masuk.map((a) => (
              <BarisAliran
                key={`m-${a.asalKode}-${a.komoditasKode}`}
                a={a}
                arah="masuk"
              />
            ))}
            {detail.keluar.map((a) => (
              <BarisAliran
                key={`k-${a.tujuanKode}-${a.komoditasKode}`}
                a={a}
                arah="keluar"
              />
            ))}
          </ul>
        </Bagian>
      )}

      <Bagian judul="Langkah rekomendasi">
        {detail.langkah.length > 0 ? (
          <ol aria-label={`Rekomendasi ${d.nama}`} className="space-y-1.5">
            {detail.langkah.map((l, i) => (
              <li key={`${l.jenis}-${i}`} className="flex gap-2 text-[13px]">
                <span className="num mt-0.5 grid size-5 shrink-0 place-items-center rounded-full bg-secondary text-[11px] font-semibold">
                  {i + 1}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block font-medium">
                    {l.judul || META_LANGKAH[l.jenis].label}
                  </span>
                  <span className="block text-xs text-muted-foreground">
                    {[
                      META_LANGKAH[l.jenis].label,
                      l.rincian,
                      l.volumeTon !== null
                        ? `${formatAngka(l.volumeTon, 1)} ton`
                        : "",
                      l.biayaRp !== null
                        ? formatRupiah(l.biayaRp, { compact: true })
                        : "",
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </span>
                </span>
              </li>
            ))}
          </ol>
        ) : detail.aksiPrioritas ? (
          <ol aria-label={`Rekomendasi ${d.nama}`}>
            <li className="text-[13px]">{detail.aksiPrioritas}</li>
          </ol>
        ) : (
          <p className="text-xs text-muted-foreground">
            Tidak ada langkah khusus; pantau rutin.
          </p>
        )}
      </Bagian>

      <Bagian judul="Estimasi dampak">
        {d.statusNeraca === "TANPA_DATA" ? (
          <p className="text-xs text-muted-foreground">
            Belum bisa dihitung karena neraca pasokan belum diisi.
          </p>
        ) : detail.penurunanInflasiPp === null &&
        detail.penurunanHargaPct === null ? (
          <p className="text-xs text-muted-foreground">
            Belum ada estimasi dampak untuk daerah ini.
          </p>
        ) : (
          <dl className="grid grid-cols-2 gap-2 text-xs">
            {detail.penurunanInflasiPp !== null && (
              <Metrik
                label="Inflasi kab/kota (m-t-m)"
                nilai={formatPp(detail.penurunanInflasiPp)}
              />
            )}
            {detail.penurunanHargaPct !== null && (
              <Metrik
                label="Harga komoditas"
                nilai={`−${formatAngka(detail.penurunanHargaPct, 1)}%`}
              />
            )}
          </dl>
        )}
        <p className="mt-1 text-[11px] text-muted-foreground">
          Estimasi model (elastisitas & bobot IHK), bukan angka resmi.
        </p>
      </Bagian>
    </section>
  );
}

function BarisAliran({
  a,
  arah,
}: {
  a: AliranPemerataan;
  arah: "masuk" | "keluar";
}) {
  const Ikon = arah === "masuk" ? ArrowDownLeft : ArrowUpRight;
  return (
    <li className="flex items-start gap-2">
      <Ikon
        className={cn(
          "mt-0.5 size-3.5 shrink-0",
          arah === "masuk" ? "text-surplus-ink" : "text-waspada-ink",
        )}
        aria-label={arah === "masuk" ? "Masuk" : "Keluar"}
      />
      <span className="min-w-0 flex-1">
        {arah === "masuk" ? `Dari ${a.asalNama}` : `Ke ${a.tujuanNama}`}:{" "}
        {formatAngka(a.volumeTon, 1)} ton {a.komoditasNama.toLowerCase()}
        <span className="block text-[11px] text-muted-foreground">
          {formatAngka(a.jarakKm, 1)} km · {jam(a.jamTempuh)} ·{" "}
          {formatRupiah(a.biayaRp, { compact: true })}
          {a.moda !== "DARAT" && " · dengan kapal"}
        </span>
      </span>
    </li>
  );
}

function Bagian({
  judul,
  children,
}: {
  judul: string;
  children: React.ReactNode;
}) {
  return (
    <div className="space-y-1.5">
      <h3 className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
        {judul}
      </h3>
      {children}
    </div>
  );
}

function Metrik({ label, nilai }: { label: string; nilai: string }) {
  return (
    <div className="min-w-0 rounded-md border border-border bg-card/60 px-2.5 py-1.5">
      <dt className="truncate text-muted-foreground">{label}</dt>
      <dd className="num truncate text-sm font-semibold" title={nilai}>
        {nilai}
      </dd>
    </div>
  );
}
