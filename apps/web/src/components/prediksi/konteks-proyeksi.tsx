"use client";

import { motion, useReducedMotion } from "motion/react";
import {
  AlertTriangle,
  Info,
  CalendarClock,
  ChevronDown,
  Cpu,
  Minus,
  TrendingDown,
  TrendingUp,
} from "lucide-react";
import { useId, useMemo, useState } from "react";
import {
  Area,
  CartesianGrid,
  ComposedChart,
  Line,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { GlassTooltip } from "@/components/charts/glass-tooltip";
import {
  LegendaPenanda,
  elemenPenanda,
  type HasilPenanda,
} from "@/components/kalender/penanda-grafik";
import { useHariIniWib } from "@/lib/hooks/use-waktu";
import { StatusBadge } from "@/components/garda/status-badge";
import {
  AMBANG_BASI_HARI,
  type ArahKendala,
  type KartuKendala,
  type ModelTerpilih,
  type PeringatanProyeksi,
} from "@/lib/api/prediksi";
import { kabupatenByKode } from "@/lib/data/reference";
import { garda, type Tone } from "@/lib/design/tokens";
import { formatAngka, formatPersen, formatRupiah } from "@/lib/format";
import { hariIniWib, type TitikGrafikGabungan } from "@/lib/ml/forecast";
import { namaModel, tanggalBisnis } from "@/lib/ml/label";
import { ease } from "@/lib/motion/presets";
import { cn } from "@/lib/utils";

const HARI_MS = 86_400_000;
const ts = (tanggal: string) => Date.parse(`${tanggal.slice(0, 10)}T00:00:00Z`);

/** Umur data dalam hari terhadap hari ini (WIB); server boleh sudah menghitungnya. */
export function umurHari(
  cutoff: string | null,
  dariServer: number | null | undefined,
  hariIni: string = hariIniWib(),
): number | null {
  if (typeof dariServer === "number") return Math.max(0, dariServer);
  if (!cutoff) return null;
  return Math.max(0, Math.round((ts(hariIni) - ts(cutoff)) / HARI_MS));
}

const teksUmur = (umur: number) =>
  umur === 0 ? "hari ini" : `${formatAngka(umur)} hari lalu`;

// ── Cutoff & model terbaik ───────────────────────────────────────────

/**
 * Lencana "Cutoff Data Terkini": hari observasi riil terakhir yang dipakai proyeksi dan umurnya. Data yang lebih tua
 * dari ambang basi berwarna kuning (merah bila lebih dari 30 hari) dan menyebut peringatan DATA_BASI dari server.
 */
export function LencanaCutoff({
  cutoffData,
  umurDataHari,
  dataBasi,
  peringatan,
  className,
}: {
  cutoffData: string | null;
  umurDataHari?: number | null;
  dataBasi?: boolean;
  peringatan?: readonly PeringatanProyeksi[];
  className?: string;
}) {
  const umur = umurHari(cutoffData, umurDataHari, useHariIniWib());
  const basi = dataBasi === true || (umur !== null && umur > AMBANG_BASI_HARI);
  const tone: Tone = !cutoffData
    ? "netral"
    : !basi
      ? "normal"
      : (umur ?? 0) > 30
        ? "defisit"
        : "waspada";
  const pesanBasi = peringatan?.find((p) => p.kode === "DATA_BASI")?.pesan;
  return (
    <div
      className={cn("min-w-0", className)}
      aria-label="Cutoff Data Terkini"
      role="group"
    >
      <StatusBadge
        tone={tone}
        className="h-auto min-h-[22px] py-0.5 whitespace-normal"
      >
        <CalendarClock className="size-3.5 shrink-0" aria-hidden />
        <span>
          Cutoff Data Terkini:{" "}
          <span className="num font-semibold">
            {cutoffData ? tanggalBisnis(cutoffData) : "tidak diketahui"}
          </span>
          {umur !== null && <span> · {teksUmur(umur)}</span>}
        </span>
      </StatusBadge>
      {basi && (
        <p
          className={cn(
            "mt-1 text-xs leading-snug",
            tone === "defisit"
              ? "text-defisit-ink dark:text-rose-300"
              : "text-waspada-ink dark:text-amber-300",
          )}
        >
          {pesanBasi ??
            `Data terakhir lebih dari ${AMBANG_BASI_HARI} hari lalu; proyeksi mungkin tidak mencerminkan harga terkini.`}
        </p>
      )}
    </div>
  );
}

/** Model pengganti bila server belum mengirim `model_terpilih` (API lama). */
export interface ModelCadangan {
  nama: string;
  versi: string | null;
  mape: number | null;
}

const persen = (v: number | null) => (v === null ? "–" : formatPersen(v));

/**
 * Lencana "Model Terbaik Aktif": nama, versi, MAPE, dan proporsi sampel crawler vs lapangan. Tombolnya membuka
 * daftar penantang beserta MAPE uji mundurnya; pemenang ditandai.
 */
export function LencanaModelTerbaik({
  model,
  cadangan,
  className,
}: {
  model: ModelTerpilih | null | undefined;
  cadangan?: ModelCadangan;
  className?: string;
}) {
  const [buka, setBuka] = useState(false);
  const idDaftar = useId();
  const nama = model ? namaModel(model.nama) : cadangan?.nama;
  if (!nama) return null;
  // Gabungan model dipakai justru karena belum ada model yang terbukti terbaik.
  const label =
    model?.family === "gabungan_model"
      ? "Model Dipakai"
      : "Model Terbaik Aktif";
  const versi = model?.versi ?? cadangan?.versi ?? null;
  const mape = model ? model.mapePct : (cadangan?.mape ?? null);
  const proporsi = model?.proporsiSumber ?? null;
  const total = proporsi ? proporsi.crawler + proporsi.lapangan : 0;
  const pctCrawler =
    proporsi && total > 0 ? Math.round((proporsi.crawler / total) * 100) : null;
  const kandidat = [...(model?.kandidat ?? [])].sort(
    (a, b) =>
      Number(b.menang) - Number(a.menang) ||
      (a.mapePct ?? Infinity) - (b.mapePct ?? Infinity),
  );
  const ringkasPenantang = kandidat
    .map((k) => `${namaModel(k.nama)} ${persen(k.mapePct)}`)
    .join(", ");
  return (
    <div
      className={cn("min-w-0", className)}
      role="group"
      aria-label={label}
    >
      <div className="flex flex-wrap items-center gap-1.5">
        <StatusBadge
          tone="data"
          className="h-auto min-h-[22px] py-0.5 whitespace-normal"
        >
          <Cpu className="size-3.5 shrink-0" aria-hidden />
          <span>
            {label}: <span className="font-semibold">{nama}</span>
            {versi && <span className="num"> · {versi}</span>}
            <span className="num"> · MAPE {persen(mape)}</span>
          </span>
        </StatusBadge>
        {kandidat.length > 0 && (
          <button
            type="button"
            aria-expanded={buka}
            aria-controls={idDaftar}
            title={`Penantang: ${ringkasPenantang}`}
            onClick={() => setBuka((b) => !b)}
            className="inline-flex items-center gap-0.5 rounded-md px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-secondary hover:text-foreground"
          >
            Penantang ({kandidat.length})
            <ChevronDown
              aria-hidden
              className={cn(
                "size-3.5 transition-transform",
                buka && "rotate-180",
              )}
            />
          </button>
        )}
      </div>
      {pctCrawler !== null && (
        <div className="mt-1.5 max-w-xs">
          <div className="flex justify-between text-[11px] text-muted-foreground">
            <span>Crawler {pctCrawler}%</span>
            <span>Lapangan {100 - pctCrawler}%</span>
          </div>
          <div
            className="mt-0.5 flex h-1.5 overflow-hidden rounded-full bg-mist-100 dark:bg-white/5"
            role="img"
            aria-label={`Proporsi sampel: crawler ${pctCrawler}%, lapangan ${100 - pctCrawler}%`}
          >
            <span className="bg-data-600" style={{ width: `${pctCrawler}%` }} />
            <span
              className="bg-waspada"
              style={{ width: `${100 - pctCrawler}%` }}
            />
          </div>
        </div>
      )}
      {buka && kandidat.length > 0 && (
        <ul
          id={idDaftar}
          aria-label="Penantang model"
          className="mt-1.5 max-w-sm space-y-0.5 rounded-md border border-border p-2 text-xs"
        >
          {kandidat.map((k) => (
            <li
              key={`${k.family}-${k.nama}`}
              className="flex items-center justify-between gap-2"
            >
              <span className="min-w-0 truncate">
                {namaModel(k.nama)}
                {k.nFold !== null && (
                  <span className="text-muted-foreground">
                    {" "}
                    · {k.nFold} lipatan
                  </span>
                )}
              </span>
              <span className="flex shrink-0 items-center gap-1.5">
                <span className="num">MAPE {persen(k.mapePct)}</span>
                {k.menang && (
                  <StatusBadge tone="normal" dot={false}>
                    Pemenang
                  </StatusBadge>
                )}
              </span>
            </li>
          ))}
          {model?.metodeSeleksi && (
            <li className="pt-1 text-[11px] text-muted-foreground">
              Seleksi: {model.metodeSeleksi}
            </li>
          )}
        </ul>
      )}
    </div>
  );
}

// ── Peringatan ───────────────────────────────────────────────────────

const PERINGATAN_PENTING = new Set([
  "DATA_BASI",
  "DATA_DEMO",
  "FALLBACK_BASELINE",
]);

/** Peringatan kualitas proyeksi dari server (DATA_BASI, DATA_DEMO, FALLBACK_BASELINE, …); tidak tampil bila kosong. */
export function BannerPeringatan({
  peringatan,
  className,
}: {
  peringatan: readonly PeringatanProyeksi[] | undefined;
  className?: string;
}) {
  if (!peringatan?.length) return null;
  const urut = [...peringatan].sort(
    (a, b) =>
      Number(PERINGATAN_PENTING.has(b.kode)) -
      Number(PERINGATAN_PENTING.has(a.kode)),
  );
  const penting = urut.some((p) => PERINGATAN_PENTING.has(p.kode));
  return (
    <div
      role="alert"
      aria-label="Peringatan proyeksi"
      className={cn(
        "shrink-0 rounded-lg border px-3 py-1.5 text-xs",
        penting
          ? "border-waspada/30 bg-waspada-soft/60 text-waspada-ink dark:bg-waspada/10 dark:text-amber-300"
          : "border-border bg-secondary/60 text-muted-foreground",
        className,
      )}
    >
      <ul className="space-y-0.5">
        {urut.map((p) => (
          <li key={p.kode} className="flex gap-1.5" data-kode={p.kode}>
            {PERINGATAN_PENTING.has(p.kode) ? (
              <AlertTriangle
                className="mt-0.5 size-3.5 shrink-0"
                aria-hidden
              />
            ) : (
              <Info className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            )}
            <span>{p.pesan}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

// ── Kartu kendala ────────────────────────────────────────────────────

const LABEL_KELOMPOK: Record<string, string> = {
  CUACA: "Cuaca",
  NERACA: "Neraca pasokan",
  LOGISTIK: "Logistik",
  TETANGGA: "Daerah tetangga",
  LAPANGAN: "Data lapangan",
  TREN: "Tren harga",
  KALENDER: "Kalender",
  MAKRO: "Makro",
};

const ARAH: Record<
  ArahKendala,
  {
    label: string;
    tone: Tone;
    Ikon: typeof TrendingUp;
    teks: string;
    bar: string;
  }
> = {
  NAIK: {
    label: "Mendorong naik",
    tone: "defisit",
    Ikon: TrendingUp,
    teks: "text-defisit-ink dark:text-rose-300",
    bar: "bg-defisit",
  },
  TURUN: {
    label: "Menahan / menurunkan",
    tone: "surplus",
    Ikon: TrendingDown,
    teks: "text-surplus-ink dark:text-blue-300",
    bar: "bg-surplus",
  },
  NETRAL: {
    label: "Netral",
    tone: "netral",
    Ikon: Minus,
    teks: "text-muted-foreground",
    bar: "bg-navy-400",
  },
};

const TONE_BUKTI: Record<string, Tone> = {
  BMKG: "data",
  OPEN_METEO: "data",
  "SURPLUS-DEFISIT": "waspada",
  LOGISTIK: "netral",
  TETANGGA: "surplus",
  LAPANGAN: "normal",
};

const LABEL_BUKTI: Record<string, string> = {
  OPEN_METEO: "Open-Meteo",
};

/** Nilai bukti sebagai teks biasa (React meng-escape-nya; tidak ada HTML mentah). */
function teksBukti(v: unknown): string {
  if (v === null || v === undefined) return "–";
  if (typeof v === "number")
    return Number.isInteger(v) ? formatAngka(v) : formatAngka(v, 2);
  if (typeof v === "boolean") return v ? "Ya" : "Tidak";
  if (typeof v === "string") return v;
  if (Array.isArray(v) && v.every((x) => typeof x !== "object" || x === null))
    return v.map(teksBukti).join(", ");
  const s = JSON.stringify(v);
  return s.length > 240 ? `${s.slice(0, 240)}…` : s;
}

const rupiahBertanda = (v: number) =>
  `${v > 0 ? "+" : v < 0 ? "−" : ""}${formatRupiah(Math.abs(Math.round(v)))}`;

function KartuSatu({ k, i }: { k: KartuKendala; i: number }) {
  const [buka, setBuka] = useState(false);
  const idBukti = useId();
  const reduksi = useReducedMotion();
  const a = ARAH[k.arah];
  const bukti = Object.entries(k.bukti);
  return (
    <li
      className="rounded-lg border border-border p-2.5"
      data-arah={k.arah}
      aria-label={`${k.judul}: ${a.label}`}
    >
      <div className="flex items-start gap-2">
        <span
          className={cn(
            "mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-md",
            k.arah === "NAIK"
              ? "bg-defisit-soft dark:bg-defisit/15"
              : k.arah === "TURUN"
                ? "bg-surplus-soft dark:bg-surplus/15"
                : "bg-secondary",
          )}
        >
          <a.Ikon className={cn("size-3.5", a.teks)} aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline justify-between gap-2">
            <p
              className="min-w-0 truncate text-[13px] font-medium"
              title={k.judul}
            >
              {k.judul}
            </p>
            <span className={cn("num shrink-0 text-xs font-semibold", a.teks)}>
              {k.kontribusiPct === null
                ? "–"
                : formatPersen(k.kontribusiPct, { signed: true })}
            </span>
          </div>
          <p className="flex flex-wrap items-center justify-between gap-x-2 text-[11px] text-muted-foreground">
            <span>
              {LABEL_KELOMPOK[k.kelompok] ?? k.kelompok} · {a.label}
            </span>
            {k.kontribusiRp !== null && (
              <span className="num">{rupiahBertanda(k.kontribusiRp)}</span>
            )}
          </p>
        </div>
      </div>
      <div
        className="mt-1.5 h-1 rounded-full bg-mist-100 dark:bg-white/5"
        role="meter"
        aria-label="Skor bukti"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(k.skor * 100)}
      >
        <motion.div
          className={cn("h-full rounded-full", a.bar)}
          initial={reduksi ? false : { width: 0 }}
          animate={{ width: `${Math.round(k.skor * 100)}%` }}
          transition={
            reduksi
              ? { duration: 0 }
              : { duration: 0.6, ease: ease.garda, delay: i * 0.05 }
          }
        />
      </div>
      {k.ringkasan && (
        <p className="mt-1.5 text-xs leading-snug text-muted-foreground">
          {k.ringkasan}
        </p>
      )}
      {(k.sumberBukti.length > 0 || bukti.length > 0) && (
        <div className="mt-1.5 flex flex-wrap items-center gap-1">
          {k.sumberBukti.map((b) => (
            <StatusBadge
              key={b}
              tone={TONE_BUKTI[b.toUpperCase()] ?? "netral"}
              dot={false}
              className="h-5 px-1.5 text-[11px]"
            >
              {LABEL_BUKTI[b.toUpperCase()] ?? b}
            </StatusBadge>
          ))}
          {bukti.length > 0 && (
            <button
              type="button"
              aria-expanded={buka}
              aria-controls={idBukti}
              onClick={() => setBuka((x) => !x)}
              className="ml-auto inline-flex items-center gap-0.5 rounded px-1 text-[11px] text-muted-foreground hover:text-foreground"
            >
              {buka ? "Sembunyikan bukti" : "Lihat bukti"}
              <ChevronDown
                aria-hidden
                className={cn(
                  "size-3 transition-transform",
                  buka && "rotate-180",
                )}
              />
            </button>
          )}
        </div>
      )}
      {buka && bukti.length > 0 && (
        <dl
          id={idBukti}
          className="mt-1.5 grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-0.5 rounded-md bg-secondary/60 p-2 text-[11px]"
        >
          {bukti.map(([kunci, nilai]) => (
            <div key={kunci} className="contents">
              <dt className="text-muted-foreground">
                {kunci.replaceAll("_", " ")}
              </dt>
              <dd className="num min-w-0 break-words">{teksBukti(nilai)}</dd>
            </div>
          ))}
        </dl>
      )}
    </li>
  );
}

/** "Kartu Kendala & Penyebab Naik/Turun Harga": satu kartu per kelompok bukti, urut kontribusi terbesar. */
export function DaftarKartuKendala({
  kartu,
  className,
}: {
  kartu: readonly KartuKendala[];
  className?: string;
}) {
  return (
    <section
      aria-label="Kartu Kendala & Penyebab Naik/Turun Harga"
      className={cn("min-w-0", className)}
    >
      <p className="text-[13px] font-medium">
        Kartu Kendala &amp; Penyebab Naik/Turun Harga
      </p>
      {kartu.length === 0 ? (
        <p className="mt-1 text-xs text-muted-foreground">
          Belum ada kendala atau penyebab yang terukur untuk proyeksi ini.
        </p>
      ) : (
        <ul aria-label="Kartu kendala" className="mt-1.5 space-y-2">
          {kartu.map((k, i) => (
            <KartuSatu key={`${k.kelompok}-${k.judul}`} k={k} i={i} />
          ))}
        </ul>
      )}
    </section>
  );
}

// ── Grafik gabungan ──────────────────────────────────────────────────

const WARNA_LAPANGAN = garda.status.waspada.base;
const WARNA_CRAWLER = garda.navy[700];

/**
 * Grafik proyeksi dengan lapisan: Data Crawler (garis), Data Harga Lapangan (Tim) (titik), Proyeksi (garis putus) dan
 * pitanya, garis lama "Harga asli" bila belum ada seri sumber, serta penanda cutoff dan hari ini. Legenda HTML di
 * bawahnya menyebut lapisan yang benar-benar berisi data.
 */
export function GrafikGabungan({
  seri,
  cutoffData,
  naik,
  satuan = "",
  labelProyeksi = "Proyeksi",
  penanda,
  className,
}: {
  seri: TitikGrafikGabungan[];
  cutoffData: string | null;
  naik: boolean;
  satuan?: string;
  labelProyeksi?: string;
  /** Peristiwa Kalender Aceh pada rentang grafik. */
  penanda?: HasilPenanda;
  className?: string;
}) {
  const id = useId().replace(/:/g, "");
  const warna = naik ? garda.status.defisit.base : garda.status.surplus.base;
  const ada = useMemo(
    () => ({
      crawler: seri.some((s) => s.crawler !== undefined),
      lapangan: seri.filter((s) => s.lapangan !== undefined).length,
      aktual: seri.some((s) => s.aktual !== undefined),
      proyeksi: seri.some((s) => s.proyeksi !== undefined),
      rentang: seri.some(
        (s) => s.rentang !== undefined && s.rentang[0] !== s.rentang[1],
      ),
    }),
    [seri],
  );
  const cutoff = cutoffData ? ts(cutoffData) : undefined;
  const hariIni = ts(useHariIniWib());
  return (
    <div className={cn("flex min-w-0 flex-col gap-1", className)}>
      <div className="min-h-0 min-w-0 flex-1">
        <ResponsiveContainer width="100%" height="100%">
          <ComposedChart
            data={seri}
            margin={{ top: 8, right: 8, bottom: 0, left: 0 }}
          >
            <defs>
              <linearGradient id={`g-band-${id}`} x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor={warna} stopOpacity={0.22} />
                <stop offset="100%" stopColor={warna} stopOpacity={0.06} />
              </linearGradient>
            </defs>
            <CartesianGrid vertical={false} stroke="var(--border)" />
            <XAxis
              dataKey="ts"
              type="number"
              scale="time"
              domain={["dataMin", "dataMax"]}
              tickFormatter={(v: number) =>
                tanggalBisnis(new Date(v).toISOString()).replace(/ \d{4}$/, "")
              }
              tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
              axisLine={false}
              tickLine={false}
              minTickGap={30}
            />
            <YAxis
              tickFormatter={(v) => `${Math.round(v / 1000)}rb`}
              tick={{
                fontSize: 11,
                fill: "var(--muted-foreground)",
                fontFamily: "var(--font-mono)",
              }}
              axisLine={false}
              tickLine={false}
              width={44}
              domain={["auto", "auto"]}
            />
            <Tooltip
              content={
                <GlassTooltip
                  valueFormat={(v) => `${formatRupiah(v)}${satuan}`}
                  labelFormat={(l) =>
                    tanggalBisnis(new Date(Number(l)).toISOString())
                  }
                />
              }
            />
            {elemenPenanda(penanda, ts)}
            {cutoff !== undefined && (
              <ReferenceLine
                x={cutoff}
                stroke={garda.navy[400]}
                strokeDasharray="3 3"
                label={{
                  value:
                    cutoff === hariIni ? "Cutoff · hari ini" : "Cutoff data",
                  position: "insideTopLeft",
                  fontSize: 10,
                  fill: "var(--muted-foreground)",
                }}
              />
            )}
            {cutoff !== hariIni && (
              <ReferenceLine
                x={hariIni}
                stroke={garda.navy[300]}
                strokeDasharray="1 3"
                label={{
                  value: "Hari ini",
                  position: "insideTopRight",
                  fontSize: 10,
                  fill: "var(--muted-foreground)",
                }}
              />
            )}
            <Area
              dataKey="rentang"
              name="Rentang proyeksi"
              stroke="none"
              fill={`url(#g-band-${id})`}
              isAnimationActive={false}
            />
            {ada.aktual && (
              <Line
                dataKey="aktual"
                name="Harga asli"
                stroke="var(--foreground)"
                strokeWidth={2}
                dot={false}
                connectNulls
                isAnimationActive={false}
              />
            )}
            {ada.crawler && (
              <Line
                dataKey="crawler"
                name="Data Crawler"
                stroke={WARNA_CRAWLER}
                strokeWidth={2}
                dot={false}
                connectNulls
                isAnimationActive={false}
              />
            )}
            {ada.lapangan > 0 && (
              <Line
                dataKey="lapangan"
                name="Data Harga Lapangan (Tim)"
                stroke="transparent"
                strokeWidth={0}
                dot={{ r: 3.5, strokeWidth: 0, fill: WARNA_LAPANGAN }}
                activeDot={{ r: 5, fill: WARNA_LAPANGAN }}
                legendType="circle"
                isAnimationActive={false}
              />
            )}
            <Line
              dataKey="proyeksi"
              name={labelProyeksi}
              stroke={warna}
              strokeWidth={2}
              strokeDasharray="5 4"
              dot={false}
              connectNulls
              isAnimationActive={false}
            />
          </ComposedChart>
        </ResponsiveContainer>
      </div>
      <ul
        aria-label="Legenda grafik"
        className="flex shrink-0 flex-wrap gap-x-3 gap-y-0.5 text-[11px] text-muted-foreground"
      >
        {ada.aktual && (
          <li className="flex items-center gap-1">
            <span aria-hidden className="h-0.5 w-3 rounded bg-foreground" />
            Harga asli
          </li>
        )}
        {ada.crawler && (
          <li className="flex items-center gap-1">
            <span
              aria-hidden
              className="h-0.5 w-3 rounded"
              style={{ background: WARNA_CRAWLER }}
            />
            Data Crawler
          </li>
        )}
        {ada.lapangan > 0 && (
          <li className="flex items-center gap-1">
            <span
              aria-hidden
              className="size-2 rounded-full"
              style={{ background: WARNA_LAPANGAN }}
            />
            Data Harga Lapangan (Tim) · {formatAngka(ada.lapangan)} hari
          </li>
        )}
        {ada.proyeksi && (
          <li className="flex items-center gap-1">
            <span
              aria-hidden
              className="h-0 w-3 border-t-2 border-dashed"
              style={{ borderColor: warna }}
            />
            {labelProyeksi}
            {ada.rentang && " + rentang"}
          </li>
        )}
        {cutoff !== undefined && (
          <li className="flex items-center gap-1">
            <span
              aria-hidden
              className="h-3 w-0 border-l border-dashed border-navy-400"
            />
            Cutoff {tanggalBisnis(cutoffData)}
          </li>
        )}
      </ul>
      <LegendaPenanda penanda={penanda} />
    </div>
  );
}

// ── Wilayah ──────────────────────────────────────────────────────────

/** "Kota Banda Aceh" / "Kabupaten Simeulue" dari referensi 23 kab/kota; nama API (huruf kapital) bila tidak dikenal. */
export function labelKabupaten(
  kode: string | null | undefined,
  namaApi?: string | null,
): string {
  const k = kode ? kabupatenByKode[kode] : undefined;
  if (k) return `${k.jenis} ${k.nama}`;
  if (namaApi)
    return namaApi
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean)
      .map((w) => w[0].toUpperCase() + w.slice(1))
      .join(" ");
  return kode ? `Wilayah ${kode}` : "Wilayah tidak diketahui";
}
