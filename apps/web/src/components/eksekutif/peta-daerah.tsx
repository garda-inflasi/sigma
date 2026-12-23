"use client";

import { Grid3x3, Map as IkonPeta } from "lucide-react";
import { motion, useReducedMotionConfig } from "motion/react";
import { useEffect, useMemo, useState } from "react";
import { CountUp } from "@/components/motion/count-up";
import { Segmented } from "@/components/garda/segmented";
import { RegionMap } from "@/components/map/region-map";
import type { AliranPemerataan, DaerahEksekutif } from "@/lib/data/types";
import { formatAngka } from "@/lib/format";
import { heatCell } from "@/lib/motion/presets";
import { META_PREDIKSI, type StatusWilayah } from "@/lib/peta/aceh";
import { garisAliran } from "@/lib/peta/garis-rute";
import {
  META_NERACA,
  formatPersenBertanda,
  labelDaerah,
  markerDaerah,
  skalaMode,
  tekananTinggi,
  warnaDaerah,
  type ModeWarna,
  type PrediksiDaerah,
} from "@/lib/peta/pemerataan";
import { cn } from "@/lib/utils";

type Tampilan = "peta" | "matriks";

const LABEL_MODE: Record<ModeWarna, string> = {
  prediksi: "Prediksi harga",
  inflasi: "Inflasi m-t-m",
  risiko: "Skor risiko",
};

/**
 * Peta OpenStreetMap (komponen yang sama dengan /peta) atau matriks 23 kab/kota. Cincin menandai surplus (utuh) dan
 * defisit (putus-putus); kab/kota bertekanan tinggi berdenyut. Memilih daerah membuka rinciannya di panel sebelah.
 */
export function PetaDaerah({
  daerah,
  pilih,
  onPilih,
  aliran = [],
  prediksi,
  horizon,
  daftarHorizon = [],
  onHorizon,
  className,
}: {
  daerah: DaerahEksekutif[];
  pilih?: string;
  onPilih: (kode: string) => void;
  /** Aliran yang digambar: hanya yang menyentuh daerah terpilih. */
  aliran?: AliranPemerataan[];
  /** Prediksi model untuk `horizon`; kosong bila siklus ini tidak menerbitkannya. */
  prediksi?: PrediksiDaerah;
  horizon?: number;
  daftarHorizon?: number[];
  onHorizon?: (h: number) => void;
  className?: string;
}) {
  const kurangiGerak = useReducedMotionConfig() ?? false;
  const adaNeraca = daerah.some((d) => d.statusNeraca !== "TANPA_DATA");
  const [pilihanMode, setMode] = useState<ModeWarna>();
  // Tanpa neraca, yang paling informatif adalah hasil model: kebanyakan kab/kota tidak punya inflasi resmi.
  const mode: ModeWarna =
    pilihanMode === "prediksi" && !prediksi
      ? "inflasi"
      : (pilihanMode ?? (prediksi && !adaNeraca ? "prediksi" : "inflasi"));
  const [tampilan, setTampilan] = useState<Tampilan>("peta");

  // Layar sempit: matriks lebih terbaca daripada peta kecil. Diputuskan sesudah mount agar hidrasi tetap sama.
  useEffect(() => {
    if (window.matchMedia?.("(max-width: 639px)").matches)
      setTampilan("matriks");
  }, []);

  const markers = useMemo(() => {
    const semua = markerDaerah(daerah, mode, prediksi);
    if (!kurangiGerak) return semua;
    return semua.map((m) => ({
      ...m,
      tampilan: m.tampilan && { ...m.tampilan, denyut: false },
    }));
  }, [daerah, mode, prediksi, kurangiGerak]);
  // Hanya aliran yang menyentuh daerah terpilih; tanpa jalur jalan, digambar lurus antar pusat daerah.
  const garis = useMemo(() => {
    const pusat = new Map(
      daerah.map((d) => [d.kode, [d.lng, d.lat] as [number, number]]),
    );
    const milik = aliran
      .filter((a) => pilih && (a.asalKode === pilih || a.tujuanKode === pilih))
      .map((a) => {
        const asal = pusat.get(a.asalKode);
        const tujuan = pusat.get(a.tujuanKode);
        return a.koordinat.length >= 2 || !asal || !tujuan
          ? a
          : { ...a, koordinat: [asal, tujuan] };
      });
    return { ...garisAliran(milik), bingkai: false };
  }, [aliran, pilih, daerah]);

  const ringkas = useMemo(() => {
    const n = { SURPLUS: 0, SEIMBANG: 0, DEFISIT: 0, TANPA_DATA: 0 };
    const status = (s: StatusWilayah) =>
      daerah.filter((d) => prediksi?.get(d.kode)?.status === s).length;
    let jumlah = 0;
    let total = 0;
    for (const d of daerah) {
      n[d.statusNeraca]++;
      if (d.inflasiMtmPct !== null) {
        jumlah++;
        total += d.inflasiMtmPct;
      }
    }
    return {
      ...n,
      rataMtm: jumlah ? total / jumlah : null,
      tinggi: daerah.filter(tekananTinggi).length,
      proksi: daerah.filter((d) => d.metode === "PROKSI_HARGA_PANGAN").length,
      naikTajam: status("defisit"),
      naik: status("waspada"),
    };
  }, [daerah, prediksi]);

  const skala = skalaMode(mode);
  const labelLegenda = `Legenda ${LABEL_MODE[mode].toLowerCase()}`;

  return (
    <section
      aria-labelledby="judul-peta-daerah"
      className={cn(
        "glass flex min-w-0 flex-col gap-3 rounded-lg p-3.5",
        className,
      )}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1 basis-56">
          <h2
            id="judul-peta-daerah"
            className="text-display-sm font-semibold text-navy-900 dark:text-white"
          >
            Inflasi & neraca 23 kab/kota Aceh
          </h2>
          <p className="mt-0.5 text-xs text-muted-foreground">
            {mode === "prediksi"
              ? `Warna = perubahan harga terbesar yang diprediksi model, ${horizon} hari ke depan. `
              : mode === "inflasi"
                ? `Warna = inflasi bulanan (m-t-m). ${ringkas.proksi > 0 ? `${ringkas.proksi} kab/kota belum punya angka BPS dan memakai proksi harga pangan. ` : ""}`
                : "Warna = skor risiko. "}
            {adaNeraca
              ? "Cincin = status neraca. "
              : "Neraca pasokan belum diisi, jadi surplus dan defisit belum tampil. "}
            Pilih daerah untuk melihat penyebab dan rekomendasi.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <Segmented
            layoutId="mode-warna-daerah"
            size="sm"
            value={mode}
            onChange={setMode}
            options={(prediksi
              ? (["prediksi", "inflasi", "risiko"] as const)
              : (["inflasi", "risiko"] as const)
            ).map((m) => ({ value: m, label: LABEL_MODE[m] }))}
          />
          {mode === "prediksi" && horizon && onHorizon && (
            <Segmented
              layoutId="horizon-daerah"
              size="sm"
              value={String(horizon)}
              onChange={(h) => onHorizon(Number(h))}
              options={daftarHorizon.map((h) => ({
                value: String(h),
                label: `${h} hari`,
              }))}
            />
          )}
          <Segmented
            layoutId="tampilan-daerah"
            size="sm"
            value={tampilan}
            onChange={setTampilan}
            options={[
              {
                value: "peta",
                label: (
                  <>
                    <IkonPeta className="size-3.5" aria-hidden /> Peta
                  </>
                ),
              },
              {
                value: "matriks",
                label: (
                  <>
                    <Grid3x3 className="size-3.5" aria-hidden /> Matriks
                  </>
                ),
              },
            ]}
          />
        </div>
      </div>

      <dl className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
        {prediksi && (mode === "prediksi" || !adaNeraca) ? (
          <>
            <Angka
              label={`Prediksi naik tajam ${horizon} hari`}
              nilai={ringkas.naikTajam}
              warna={META_PREDIKSI.defisit.warna}
            />
            <Angka
              label={`Prediksi naik ${horizon} hari`}
              nilai={ringkas.naik}
              warna={META_PREDIKSI.waspada.warna}
            />
          </>
        ) : adaNeraca ? (
          <>
            <Angka
              label="Defisit"
              nilai={ringkas.DEFISIT}
              warna={META_NERACA.DEFISIT.warna}
            />
            <Angka
              label="Surplus"
              nilai={ringkas.SURPLUS}
              warna={META_NERACA.SURPLUS.warna}
            />
          </>
        ) : null}
        <Angka label="Tekanan tinggi saat ini" nilai={ringkas.tinggi} warna="#ef4444" />
        <div className="rounded-md border border-border bg-card/60 px-2.5 py-1.5">
          <dt className="text-muted-foreground">Rata-rata m-t-m saat ini</dt>
          <dd className="text-sm font-semibold">
            {ringkas.rataMtm === null ? (
              "–"
            ) : (
              <CountUp
                value={ringkas.rataMtm}
                onView={false}
                format={(n) => formatPersenBertanda(n)}
              />
            )}
          </dd>
        </div>
      </dl>

      {tampilan === "peta" ? (
        <RegionMap
          markers={markers}
          legenda={{ label: labelLegenda, items: skala }}
          garisUkur={garis}
          selected={pilih}
          onSelect={onPilih}
          fokusPilihan={false}
          className="h-[58dvh] min-h-80 lg:h-[62dvh]"
        />
      ) : (
        <MatriksDaerah
          daerah={daerah}
          mode={mode}
          prediksi={prediksi}
          pilih={pilih}
          onPilih={onPilih}
        />
      )}

      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-[11px] text-muted-foreground">
        {tampilan === "matriks" && (
          <ul
            aria-label={labelLegenda}
            className="flex flex-wrap gap-x-2.5 gap-y-1"
          >
            {skala.map((l) => (
              <li key={l.label} className="inline-flex items-center gap-1">
                <span
                  aria-hidden
                  className="size-2.5 rounded-sm"
                  style={{ backgroundColor: l.warna }}
                />
                {l.label}
              </li>
            ))}
          </ul>
        )}
        <ul
          aria-label="Legenda neraca"
          className="flex flex-wrap gap-x-2.5 gap-y-1"
        >
          {adaNeraca && (
            <>
              <li className="inline-flex items-center gap-1">
                <svg aria-hidden width="12" height="12" viewBox="0 0 12 12">
                  <circle
                    cx="6"
                    cy="6"
                    r="4.5"
                    fill="none"
                    stroke={META_NERACA.SURPLUS.warna}
                    strokeWidth="1.8"
                  />
                </svg>
                Surplus
              </li>
              <li className="inline-flex items-center gap-1">
                <svg aria-hidden width="12" height="12" viewBox="0 0 12 12">
                  <circle
                    cx="6"
                    cy="6"
                    r="4.5"
                    fill="none"
                    stroke={META_NERACA.DEFISIT.warna}
                    strokeWidth="1.8"
                    strokeDasharray="2.5 2"
                  />
                </svg>
                Defisit
              </li>
            </>
          )}
          {!kurangiGerak && tampilan === "peta" && (
            <li className="inline-flex items-center gap-1">
              <span aria-hidden className="size-2 rounded-full bg-defisit" />{" "}
              Berdenyut = tekanan tinggi
            </li>
          )}
        </ul>
      </div>
    </section>
  );
}

function Angka({
  label,
  nilai,
  warna,
}: {
  label: string;
  nilai: number;
  warna: string;
}) {
  return (
    <div className="rounded-md border border-border bg-card/60 px-2.5 py-1.5">
      <dt className="inline-flex items-center gap-1 text-muted-foreground">
        <span
          aria-hidden
          className="size-1.5 rounded-full"
          style={{ backgroundColor: warna }}
        />
        {label}
      </dt>
      <dd className="text-sm font-semibold">
        <CountUp
          value={nilai}
          onView={false}
          format={(n) => `${Math.round(n)} kab/kota`}
        />
      </dd>
    </div>
  );
}

/** Matriks 23 petak: cadangan untuk layar sempit atau bila batas wilayah gagal dimuat. Urut dari skor risiko. */
function MatriksDaerah({
  daerah,
  mode,
  prediksi,
  pilih,
  onPilih,
}: {
  daerah: DaerahEksekutif[];
  mode: ModeWarna;
  prediksi?: PrediksiDaerah;
  pilih?: string;
  onPilih: (kode: string) => void;
}) {
  const urut = useMemo(
    () => [...daerah].sort((a, b) => b.skorRisiko - a.skorRisiko),
    [daerah],
  );
  return (
    <motion.ul
      aria-label="Matriks 23 kabupaten/kota"
      initial="hidden"
      animate="show"
      className="grid grid-cols-2 gap-1.5 sm:grid-cols-4 xl:grid-cols-6"
    >
      {urut.map((d, i) => (
        <motion.li
          key={d.kode}
          variants={heatCell}
          custom={Math.floor(i / 4) + (i % 4)}
        >
          <button
            type="button"
            aria-label={labelDaerah(d, prediksi)}
            aria-pressed={pilih === d.kode}
            onClick={() => onPilih(d.kode)}
            style={{
              backgroundColor: warnaDaerah(d, mode, prediksi),
              transition:
                "background-color 700ms cubic-bezier(0.22, 1, 0.36, 1)",
            }}
            className={cn(
              "relative flex h-full w-full flex-col items-start gap-0.5 rounded-md border-2 px-2 py-1.5 text-left text-navy-900 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
              d.statusNeraca === "DEFISIT"
                ? "border-dashed border-defisit"
                : d.statusNeraca === "SURPLUS"
                  ? "border-surplus"
                  : "border-transparent",
              pilih === d.kode && "ring-2 ring-foreground",
            )}
          >
            <span className="w-full truncate text-[11px] font-semibold">
              {d.nama}
            </span>
            <span className="num text-sm font-bold">
              {mode === "prediksi"
                ? formatPersenBertanda(prediksi?.get(d.kode)?.perubahanPct, 1)
                : formatPersenBertanda(d.inflasiMtmPct)}
            </span>
            <span className="text-[10px] opacity-80">
              {mode === "prediksi"
                ? (prediksi?.get(d.kode)?.komoditas ?? "Tetap")
                : META_NERACA[d.statusNeraca].label}{" "}
              · risiko{" "}
              {formatAngka(d.skorRisiko)}
            </span>
          </button>
        </motion.li>
      ))}
    </motion.ul>
  );
}
