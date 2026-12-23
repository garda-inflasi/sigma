"use client";

import { useQuery } from "@tanstack/react-query";
import { Grid3x3, Map as IkonPeta } from "lucide-react";
import { motion, useReducedMotionConfig } from "motion/react";
import {
  memo,
  useEffect,
  useId,
  useMemo,
  useState,
  type KeyboardEvent,
} from "react";
import { CountUp } from "@/components/motion/count-up";
import { Segmented } from "@/components/garda/segmented";
import type { PrediksiWilayahMl } from "@/lib/api/ml";
import type { AliranPemerataan, DaerahEksekutif } from "@/lib/data/types";
import { formatAngka } from "@/lib/format";
import { heatCell } from "@/lib/motion/presets";
import {
  META_PREDIKSI,
  URL_GEOJSON_ACEH,
  type StatusWilayah,
} from "@/lib/peta/aceh";
import {
  META_NERACA,
  SKALA_INFLASI,
  SKALA_RISIKO,
  formatPersenBertanda,
    tekananTinggi,
  teksNeraca,
  warnaDaerah,
  type ModeWarna,
  type PrediksiDaerah,
} from "@/lib/peta/pemerataan";
import {
  proyeksiKeSvg,
  type PetaSvg,
  type WilayahSvg,
} from "@/lib/peta/proyeksi-svg";
import { cn } from "@/lib/utils";

type Tampilan = "peta" | "matriks";

/**
 * Animasi CSS peta: denyut kab/kota bertekanan tinggi (transform + opacity) dan aliran putus-putus yang bergerak
 * (stroke-dashoffset). Keduanya tidak dirender sama sekali saat gerak dikurangi; media query hanya pengaman.
 */
const CSS_PETA = `
@keyframes garda-denyut-svg { from { transform: scale(1); opacity: .75; } to { transform: scale(3.2); opacity: 0; } }
@keyframes garda-aliran-svg { to { stroke-dashoffset: -14; } }
.garda-denyut-svg { transform-box: fill-box; transform-origin: center; animation: garda-denyut-svg 1.8s cubic-bezier(.22,1,.36,1) infinite; will-change: transform, opacity; }
.garda-aliran-svg { animation: garda-aliran-svg .9s linear infinite; }
@media (prefers-reduced-motion: reduce) { .garda-denyut-svg, .garda-aliran-svg { animation: none; } }
`;

/** GeoJSON batas kab/kota diproyeksikan sekali lalu disimpan di cache (geometri statis). */
export function useGeometriSvgAceh() {
  return useQuery<PetaSvg>({
    queryKey: ["peta", "svg-aceh"],
    queryFn: async ({ signal }) => {
      const res = await fetch(URL_GEOJSON_ACEH, { signal });
      if (!res.ok)
        throw new Error(`Batas wilayah tidak dapat dimuat (${res.status}).`);
      return proyeksiKeSvg((await res.json()) as GeoJSON.FeatureCollection);
    },
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });
}

/** Perubahan harga terbesar yang diprediksi, mis. "+23,1% cabai merah keriting". */
function teksPrediksi(p: PrediksiWilayahMl | undefined): string {
  if (!p) return "belum ada prediksi";
  return p.komoditas
    ? `${formatPersenBertanda(p.perubahanPct, 1)} ${p.komoditas.toLowerCase()}`
    : "harga diperkirakan tetap";
}

const labelDaerah = (d: DaerahEksekutif, prediksi?: PrediksiDaerah) =>
  `${d.nama}: ${prediksi ? `prediksi ${teksPrediksi(prediksi.get(d.kode))}, ` : ""}inflasi m-t-m ${formatPersenBertanda(d.inflasiMtmPct)}, ${teksNeraca(d)}, skor risiko ${formatAngka(d.skorRisiko)}`;

const LABEL_MODE: Record<ModeWarna, string> = {
  prediksi: "Prediksi harga",
  inflasi: "Inflasi m-t-m",
  risiko: "Skor risiko",
};
const STATUS_PREDIKSI: StatusWilayah[] = [
  "surplus",
  "normal",
  "waspada",
  "defisit",
  "tanpa_data",
];

function tekanTombol(e: KeyboardEvent, aksi: () => void) {
  if (e.key === "Enter" || e.key === " ") {
    e.preventDefault();
    aksi();
  }
}

/**
 * Peta/matriks animasi inflasi & neraca 23 kab/kota. Warna berpindah halus (transisi CSS `fill`), cincin
 * menandai surplus (utuh) / defisit (putus-putus), dan kab/kota bertekanan tinggi berdenyut. Klik, Enter, atau
 * Spasi memilih daerah; arahkan kursor untuk melihat namanya.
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
  const geo = useGeometriSvgAceh();
  const adaNeraca = daerah.some((d) => d.statusNeraca !== "TANPA_DATA");
  const [pilihanMode, setMode] = useState<ModeWarna>();
  // Tanpa neraca, yang paling informatif adalah hasil model: kebanyakan kab/kota tidak punya inflasi resmi.
  const mode: ModeWarna =
    pilihanMode === "prediksi" && !prediksi
      ? "inflasi"
      : (pilihanMode ?? (prediksi && !adaNeraca ? "prediksi" : "inflasi"));
  const [tampilan, setTampilan] = useState<Tampilan>("peta");
  const [sorot, setSorot] = useState<string>();

  // Layar sempit: matriks lebih terbaca daripada peta kecil. Diputuskan sesudah mount agar hidrasi tetap sama.
  useEffect(() => {
    if (window.matchMedia?.("(max-width: 639px)").matches)
      setTampilan("matriks");
  }, []);

  const petaTersedia = !!geo.data && geo.data.wilayah.length > 0;
  const tampil: Tampilan = petaTersedia ? tampilan : "matriks";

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

  const skala =
    mode === "prediksi"
      ? STATUS_PREDIKSI.map((s) => META_PREDIKSI[s])
      : mode === "inflasi"
        ? SKALA_INFLASI
        : SKALA_RISIKO;

  return (
    <section
      aria-labelledby="judul-peta-daerah"
      className={cn(
        "glass flex min-w-0 flex-col gap-3 rounded-lg p-3.5",
        className,
      )}
    >
      <style>{CSS_PETA}</style>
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
          {petaTersedia && (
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
          )}
        </div>
      </div>

      <dl className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
        {prediksi && (mode === "prediksi" || !adaNeraca) ? (
          <>
            <Angka
              label={`Naik tajam ${horizon} hari`}
              nilai={ringkas.naikTajam}
              warna={META_PREDIKSI.defisit.warna}
            />
            <Angka
              label={`Naik ${horizon} hari`}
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
        <Angka label="Tekanan tinggi" nilai={ringkas.tinggi} warna="#ef4444" />
        <div className="rounded-md border border-border bg-card/60 px-2.5 py-1.5">
          <dt className="text-muted-foreground">Rata-rata m-t-m</dt>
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

      {tampil === "peta" && geo.data ? (
        <PetaSvgDaerah
          peta={geo.data}
          daerah={daerah}
          mode={mode}
          prediksi={prediksi}
          pilih={pilih}
          sorot={sorot}
          onSorot={setSorot}
          onPilih={onPilih}
          aliran={aliran}
          kurangiGerak={kurangiGerak}
        />
      ) : (
        <>
          {geo.isError && (
            <p role="status" className="text-xs text-muted-foreground">
              Batas wilayah tidak dapat dimuat; ditampilkan sebagai matriks.
            </p>
          )}
          {geo.isPending && tampilan === "peta" ? (
            <div
              className="aspect-[16/10] w-full animate-pulse rounded-md bg-secondary"
              aria-hidden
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
        </>
      )}

      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-[11px] text-muted-foreground">
        <ul
          aria-label={`Legenda ${LABEL_MODE[mode].toLowerCase()}`}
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
          {!kurangiGerak && (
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

const DaerahPath = memo(function DaerahPath({
  w,
  d,
  warna,
  label,
  terpilih,
  indeks,
  onPilih,
  onSorot,
}: {
  w: WilayahSvg;
  d: DaerahEksekutif;
  warna: string;
  label: string;
  terpilih: boolean;
  indeks: number;
  onPilih: (kode: string) => void;
  onSorot: (kode: string | undefined) => void;
}) {
  return (
    <motion.path
      d={w.d}
      role="button"
      tabIndex={0}
      aria-label={label}
      aria-pressed={terpilih}
      data-kode={w.kode}
      fill={warna}
      fillRule="evenodd"
      stroke="var(--card)"
      strokeWidth={0.8}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      transition={{ duration: 0.35, delay: Math.min(indeks, 22) * 0.025 }}
      // Warna berubah halus saat data/mode berganti; hanya `fill` yang ditransisikan.
      style={{ transition: "fill 700ms cubic-bezier(0.22, 1, 0.36, 1)" }}
      className="cursor-pointer outline-none focus-visible:stroke-[var(--foreground)] focus-visible:[stroke-width:2]"
      onClick={() => onPilih(w.kode)}
      onKeyDown={(e) => tekanTombol(e, () => onPilih(w.kode))}
      onMouseEnter={() => onSorot(w.kode)}
      onMouseLeave={() => onSorot(undefined)}
      onFocus={() => onSorot(w.kode)}
      onBlur={() => onSorot(undefined)}
    >
      <title>{d.nama}</title>
    </motion.path>
  );
});

function PetaSvgDaerah({
  peta,
  daerah,
  mode,
  prediksi,
  pilih,
  sorot,
  onSorot,
  onPilih,
  aliran,
  kurangiGerak,
}: {
  peta: PetaSvg;
  daerah: DaerahEksekutif[];
  mode: ModeWarna;
  prediksi?: PrediksiDaerah;
  pilih?: string;
  sorot?: string;
  onSorot: (kode: string | undefined) => void;
  onPilih: (kode: string) => void;
  aliran: AliranPemerataan[];
  kurangiGerak: boolean;
}) {
  const idPanah = useId().replace(/:/g, "");
  const perKode = useMemo(
    () => new Map(daerah.map((d) => [d.kode, d])),
    [daerah],
  );
  const geomPerKode = useMemo(
    () => new Map(peta.wilayah.map((w) => [w.kode, w])),
    [peta],
  );
  const maksTon = useMemo(
    () => Math.max(1, ...daerah.map((d) => Math.abs(d.surplusDefisitTon))),
    [daerah],
  );

  // Aliran yang menyentuh daerah terpilih, digambar sebagai busur antar titik berat.
  const busur = useMemo(() => {
    if (!pilih) return [];
    const maks = Math.max(1, ...aliran.map((a) => a.volumeTon));
    return aliran
      .filter((a) => a.asalKode === pilih || a.tujuanKode === pilih)
      .flatMap((a) => {
        const asal = geomPerKode.get(a.asalKode);
        const tujuan = geomPerKode.get(a.tujuanKode);
        if (!asal || !tujuan) return [];
        const dx = tujuan.cx - asal.cx;
        const dy = tujuan.cy - asal.cy;
        const kx = (asal.cx + tujuan.cx) / 2 - dy * 0.18;
        const ky = (asal.cy + tujuan.cy) / 2 + dx * 0.18;
        return [
          {
            kunci: `${a.asalKode}-${a.tujuanKode}-${a.komoditasKode}`,
            d: `M${asal.cx} ${asal.cy}Q${Math.round(kx * 10) / 10} ${Math.round(ky * 10) / 10} ${tujuan.cx} ${tujuan.cy}`,
            tebal: 1.5 + 3.5 * Math.sqrt(a.volumeTon / maks),
          },
        ];
      });
  }, [aliran, pilih, geomPerKode]);

  const label = sorot ?? pilih;
  const geomLabel = label ? geomPerKode.get(label) : undefined;
  const geomPilih = pilih ? geomPerKode.get(pilih) : undefined;

  return (
    <svg
      viewBox={`0 0 ${peta.lebar} ${peta.tinggi}`}
      role="group"
      aria-label="Peta inflasi dan neraca 23 kabupaten/kota Aceh"
      className="h-auto max-h-[60dvh] w-full select-none"
    >
      <defs>
        <marker
          id={idPanah}
          viewBox="0 0 10 10"
          refX="8"
          refY="5"
          markerWidth="5"
          markerHeight="5"
          orient="auto-start-reverse"
        >
          <path d="M0 0L10 5L0 10z" fill="#7c3aed" />
        </marker>
      </defs>
      <g>
        {peta.wilayah.map((w, i) => {
          const d = perKode.get(w.kode);
          if (!d)
            return (
              <path
                key={w.kode}
                d={w.d}
                fill="#e2e8f0"
                fillRule="evenodd"
                stroke="var(--card)"
                strokeWidth={0.8}
                aria-hidden
              />
            );
          return (
            <DaerahPath
              key={w.kode}
              w={w}
              d={d}
              warna={warnaDaerah(d, mode, prediksi)}
              label={labelDaerah(d, prediksi)}
              terpilih={pilih === w.kode}
              indeks={i}
              onPilih={onPilih}
              onSorot={onSorot}
            />
          );
        })}
      </g>
      {geomPilih && (
        <path
          d={geomPilih.d}
          fill="none"
          fillRule="evenodd"
          stroke="var(--foreground)"
          strokeWidth={2.2}
          pointerEvents="none"
          aria-hidden
        />
      )}
      <g aria-hidden pointerEvents="none">
        {peta.wilayah.map((w) => {
          const d = perKode.get(w.kode);
          if (
            !d ||
            d.statusNeraca === "SEIMBANG" ||
            d.statusNeraca === "TANPA_DATA"
          )
            return null;
          const r = 4 + 9 * Math.sqrt(Math.abs(d.surplusDefisitTon) / maksTon);
          return (
            <circle
              key={w.kode}
              cx={w.cx}
              cy={w.cy}
              r={Math.round(r * 10) / 10}
              fill="none"
              stroke={META_NERACA[d.statusNeraca].warna}
              strokeWidth={2}
              strokeDasharray={
                d.statusNeraca === "DEFISIT" ? "3 2.5" : undefined
              }
              data-cincin={d.statusNeraca}
            />
          );
        })}
      </g>
      {!kurangiGerak && (
        <g aria-hidden pointerEvents="none" data-lapisan="denyut">
          {peta.wilayah.map((w) => {
            const d = perKode.get(w.kode);
            if (!d || !tekananTinggi(d)) return null;
            return (
              <circle
                key={w.kode}
                className="garda-denyut-svg"
                cx={w.cx}
                cy={w.cy}
                r={5}
                fill="none"
                stroke="#ef4444"
                strokeWidth={2}
              />
            );
          })}
        </g>
      )}
      <g aria-hidden pointerEvents="none" data-lapisan="aliran">
        {busur.map((b) => (
          <path
            key={b.kunci}
            d={b.d}
            fill="none"
            stroke="#7c3aed"
            strokeWidth={Math.round(b.tebal * 10) / 10}
            strokeDasharray="8 6"
            strokeLinecap="round"
            markerEnd={`url(#${idPanah})`}
            className={kurangiGerak ? undefined : "garda-aliran-svg"}
          />
        ))}
      </g>
      {geomLabel && (
        <text
          x={geomLabel.cx}
          y={geomLabel.cy - 12}
          textAnchor="middle"
          className="fill-foreground text-[15px] font-semibold"
          style={{
            paintOrder: "stroke",
            stroke: "var(--card)",
            strokeWidth: 4,
            strokeLinejoin: "round",
          }}
          pointerEvents="none"
          aria-hidden
        >
          {perKode.get(geomLabel.kode)?.nama ?? geomLabel.nama}
        </text>
      )}
    </svg>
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
