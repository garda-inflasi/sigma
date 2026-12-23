"use client";

import { motion } from "motion/react";
import {
  ArrowRightLeft,
  CheckCircle2,
  Download,
  MessageSquareWarning,
} from "lucide-react";
import { useRouter } from "next/navigation";
import { useMemo, type ReactNode } from "react";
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
import { toast } from "sonner";
import { GlassTooltip } from "@/components/charts/glass-tooltip";
import {
  LegendaPenanda,
  elemenPenanda,
  usePenandaKalender,
} from "@/components/kalender/penanda-grafik";
import { PanelPas } from "@/components/garda/halaman-pas";
import { Istilah } from "@/components/garda/istilah";
import { MetaGrid, MetaItem } from "@/components/garda/inspector";
import { SpringButton } from "@/components/garda/spring-button";
import { StatusBadge } from "@/components/garda/status-badge";
import {
  teksPersen,
  teksRupiah,
  type ProyeksiXaiLengkap,
} from "@/lib/api/prediksi";
import { useCan } from "@/lib/auth/session-context";
import type { ProyeksiXai } from "@/lib/data/types";
import { garda } from "@/lib/design/tokens";
import { formatPersen, formatRupiah, formatTanggal } from "@/lib/format";
import { seriGrafikGabungan } from "@/lib/ml/forecast";
import { ease } from "@/lib/motion/presets";
import { useUnduhProyeksi } from "@/lib/query/hooks";
import { cn } from "@/lib/utils";
import {
  DaftarKartuKendala,
  GrafikGabungan,
  labelKabupaten,
  LencanaCutoff,
  LencanaModelTerbaik,
} from "./konteks-proyeksi";

/** Kalimat arah harga; tanpa harga terakhir hanya nilai proyeksinya yang disebut. */
export function ArahProyeksi({
  nama,
  pct,
  akhir,
}: {
  nama: string;
  pct: number | null;
  akhir: number | undefined;
}) {
  if (pct === null)
    return (
      <>
        {nama} diproyeksi{" "}
        <span className="num">{teksRupiah(akhir ?? null)}</span>
      </>
    );
  if (pct === 0) return <>{nama} diproyeksi tetap</>;
  return (
    <>
      {nama} diproyeksi {pct > 0 ? "naik" : "turun"}{" "}
      <span
        className={cn(
          "num",
          pct > 0
            ? "text-defisit-ink dark:text-rose-300"
            : "text-surplus-ink dark:text-blue-300",
        )}
      >
        {formatPersen(Math.abs(pct))}
      </span>
    </>
  );
}

/** Rentang keyakinan terhadap harga kini, atau alasan rentang itu tidak bisa dihitung. */
export function RentangProyeksi({
  interval,
  hargaKini,
}: Pick<ProyeksiXai, "interval" | "hargaKini">) {
  if (hargaKini === null)
    return (
      <>
        Harga terakhir belum tercatat, jadi perubahannya belum dapat dihitung.
      </>
    );
  return (
    <>
      {interval && (
        <>
          Rentang keyakinan 80%:{" "}
          <span className="num">
            {formatPersen(interval[0], { signed: true })}
          </span>{" "}
          hingga{" "}
          <span className="num">
            {formatPersen(interval[1], { signed: true })}
          </span>
          ,{" "}
        </>
      )}
      {interval ? "dari" : "Dari"} harga kini{" "}
      <span className="num">{formatRupiah(hargaKini)}</span>/kg
    </>
  );
}

/**
 * Seri grafik gabungan bila server mengirim seri sumber atau jalur proyeksi (API baru); null untuk API lama, yang tetap
 * memakai grafik `seri` apa adanya.
 */
function seriKonteks(data: ProyeksiXaiLengkap) {
  const k = data.konteks;
  if (
    !k ||
    (k.seriCrawler.length === 0 &&
      k.seriLapangan.length === 0 &&
      k.jalurProyeksi.length === 0)
  )
    return null;
  const lama = data.seri.filter(
    (s) => s.proyeksi !== undefined && s.aktual === undefined,
  );
  return seriGrafikGabungan({
    aktual: data.seri
      .filter((s) => s.aktual !== undefined)
      .map((s) => ({ tanggal: s.tanggal, nilai: s.aktual ?? null })),
    crawler: k.seriCrawler,
    lapangan: k.seriLapangan,
    proyeksi:
      k.jalurProyeksi.length > 0
        ? k.jalurProyeksi
        : lama.map((s) => ({
            tanggal: s.tanggal,
            nilai: s.proyeksi ?? null,
            bawah: s.rentang?.[0] ?? null,
            atas: s.rentang?.[1] ?? null,
          })),
    jangkar:
      k.cutoffData && data.hargaKini !== null
        ? { tanggal: k.cutoffData, nilai: data.hargaKini }
        : null,
  });
}

/** Grafik proyeksi utama dengan pita ketidakpastian dan aksi tindak lanjut (human-in-the-loop). */
export function PanelProyeksi({
  data,
  wilayah,
  memuatUlang,
  aksiModel,
  catatan,
}: {
  data: ProyeksiXaiLengkap;
  /** Nama kabupaten/kota terpilih; bawaan dari jawaban server. */
  wilayah?: string;
  memuatUlang?: boolean;
  /** Tombol pengelola model; hanya diisi untuk peran `model.kelola`. */
  aksiModel?: ReactNode;
  catatan?: string | null;
}) {
  const pct = data.perubahanPct;
  const naik = (pct ?? 0) >= 0;
  const k = data.konteks;
  const gabungan = useMemo(() => seriKonteks(data), [data]);
  const akhir =
    k?.jalurProyeksi.at(-1)?.nilai ??
    data.seri.findLast((s) => s.proyeksi !== undefined)?.proyeksi;
  const warna = naik ? garda.status.defisit.base : garda.status.surplus.base;
  const namaWilayah =
    wilayah ?? labelKabupaten(data.kabupatenKode, data.kabupatenNama);
  // Titik proyeksi berjarak mingguan: sumbu waktu menjaga 14 hari ke depan tampil sesuai skalanya.
  const seri = useMemo(
    () =>
      data.seri.map((s) => ({
        ...s,
        ts: new Date(`${s.tanggal}T00:00:00`).getTime(),
      })),
    [data.seri],
  );
  const penanda = usePenandaKalender(
    (gabungan ?? data.seri).map((s) => s.tanggal),
    data.kabupatenKode,
  );
  const hariIni = seri.find(
    (s) => s.proyeksi !== undefined && s.aktual !== undefined,
  )?.ts;

  return (
    <PanelPas
      judul={`Proyeksi harga ${data.nama}`}
      deskripsi={`${namaWilayah}, ${data.horizonHari} hari ke depan`}
      aksi={aksiModel}
      penuh
      isiClassName="flex flex-col gap-2 lg:overflow-hidden"
    >
      {k && (
        <div className="flex shrink-0 flex-wrap items-start gap-x-3 gap-y-1.5">
          <LencanaCutoff
            cutoffData={k.cutoffData}
            umurDataHari={k.umurDataHari}
            dataBasi={k.dataBasi}
            peringatan={k.peringatan}
          />
          <LencanaModelTerbaik
            model={k.modelTerpilih}
            cadangan={{
              nama: data.model.nama,
              versi: data.model.versi,
              mape: data.model.mape,
            }}
          />
        </div>
      )}
      <div className="shrink-0">
        <p className="font-display text-display-sm leading-snug font-semibold text-navy-900 dark:text-white">
          <ArahProyeksi nama={data.nama} pct={pct} akhir={akhir} /> dalam{" "}
          {data.horizonHari} hari
        </p>
        <p className="mt-0.5 text-[13px] text-muted-foreground">
          <RentangProyeksi
            interval={data.interval}
            hargaKini={data.hargaKini}
          />
        </p>
      </div>

      {gabungan ? (
        <GrafikGabungan
          seri={gabungan}
          cutoffData={k?.cutoffData ?? null}
          naik={naik}
          penanda={penanda}
          className={cn(
            "h-64 transition-opacity lg:h-auto lg:min-h-0 lg:flex-1",
            memuatUlang && "opacity-70",
          )}
        />
      ) : (
        <div
          className={cn(
            "h-64 min-w-0 transition-opacity lg:h-auto lg:min-h-0 lg:flex-1",
            memuatUlang && "opacity-70",
          )}
        >
          <ResponsiveContainer width="100%" height="100%">
            <ComposedChart
              data={seri}
              margin={{ top: 8, right: 8, bottom: 0, left: 0 }}
            >
              <defs>
                <linearGradient
                  id="g-band-prediksi"
                  x1="0"
                  y1="0"
                  x2="0"
                  y2="1"
                >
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
                  formatTanggal(new Date(v), "d MMM")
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
                    valueFormat={(v) => formatRupiah(v)}
                    labelFormat={(l) =>
                      formatTanggal(new Date(Number(l)), "EEEE, d MMM")
                    }
                  />
                }
              />
              {elemenPenanda(penanda, (t) =>
                new Date(`${t}T00:00:00`).getTime(),
              )}
              {hariIni !== undefined && (
                <ReferenceLine
                  x={hariIni}
                  stroke={garda.navy[300]}
                  strokeDasharray="3 3"
                  label={{
                    value: "Hari ini",
                    position: "insideTopLeft",
                    fontSize: 10,
                    fill: "var(--muted-foreground)",
                  }}
                />
              )}
              <Area
                dataKey="rentang"
                name="Rentang"
                stroke="none"
                fill="url(#g-band-prediksi)"
                isAnimationActive={false}
              />
              <Line
                dataKey="aktual"
                name="Aktual"
                stroke="var(--foreground)"
                strokeWidth={2}
                dot={false}
                isAnimationActive={false}
              />
              <Line
                dataKey="proyeksi"
                name="Proyeksi"
                stroke={warna}
                strokeWidth={2}
                strokeDasharray="5 4"
                dot={false}
                isAnimationActive={false}
              />
            </ComposedChart>
          </ResponsiveContainer>
        </div>
      )}
      {!gabungan && <LegendaPenanda penanda={penanda} />}

      {catatan && (
        <p
          title={catatan}
          className="shrink-0 text-xs text-muted-foreground lg:truncate"
        >
          {catatan}
        </p>
      )}
      <AksiTindakLanjut
        nama={data.nama}
        komoditasKode={data.komoditasKode}
        kabupatenKode={data.kabupatenKode}
      />
    </PanelPas>
  );
}

/**
 * Tindak lanjut proyeksi (human-in-the-loop): teruskan ke intervensi, setujui, unduh CSV, minta kajian. `unduh`
 * dimatikan bila ekspor CSV (data PostgreSQL) tidak mewakili angka yang sedang tampil.
 */
export function AksiTindakLanjut({
  nama,
  komoditasKode,
  kabupatenKode,
  unduh: bolehUnduh = true,
}: {
  nama: string;
  komoditasKode: string;
  /** Kab/kota yang sedang tampil; ekspor CSV mengikutinya. */
  kabupatenKode?: string;
  unduh?: boolean;
}) {
  const router = useRouter();
  const bisaKelola = useCan("intervensi.kelola");
  const bisaSetujui = useCan("intervensi.setujui");
  const bisaUnduh = useCan("prediksi.lihat") && bolehUnduh;
  const unduh = useUnduhProyeksi();
  return (
    <div className="flex shrink-0 flex-wrap gap-2 border-t border-border pt-2.5">
      {bisaKelola && (
        <SpringButton
          size="sm"
          variant="primary"
          onClick={() => {
            toast.success("Kartu intervensi dibuat", {
              description: `${nama} masuk ke tahap EWS terpicu.`,
            });
            router.push("/intervensi?siklus=tekanan");
          }}
        >
          <ArrowRightLeft /> Teruskan ke intervensi
        </SpringButton>
      )}
      {bisaSetujui && (
        <SpringButton
          size="sm"
          variant="data"
          onClick={() =>
            toast.success("Rekomendasi disetujui", {
              description: "Keputusan tercatat di audit trail.",
            })
          }
        >
          <CheckCircle2 /> Setujui rekomendasi
        </SpringButton>
      )}
      {bisaUnduh && (
        <SpringButton
          size="sm"
          variant="soft"
          disabled={unduh.isPending}
          onClick={() =>
            unduh.mutate({ kode: komoditasKode, kabupaten: kabupatenKode })
          }
        >
          <Download /> Unduh CSV
        </SpringButton>
      )}
      <SpringButton
        size="sm"
        variant="soft"
        onClick={() =>
          toast("Permintaan kajian dikirim ke Unit Data & Statistik")
        }
      >
        <MessageSquareWarning /> Minta kajian ulang
      </SpringButton>
    </div>
  );
}

/** Penjelasan model dalam bahasa sederhana: ringkasan, faktor pendorong, saran, dan identitas model. */
export function PanelPenjelasan({ data }: { data: ProyeksiXaiLengkap }) {
  const maks = Math.max(...data.faktor.map((f) => Math.abs(f.kontribusi)), 0.1);
  const kartu = data.konteks?.kartuKendala;
  return (
    <PanelPas
      judul="Mengapa harga bergerak?"
      deskripsi="Faktor utama proyeksi ini"
      aksi={data.demo && <StatusBadge tone="waspada">Data demo</StatusBadge>}
    >
      <div className="space-y-4">
        <p className="text-[13px] leading-relaxed">{data.narasi}</p>

        {kartu && <DaftarKartuKendala kartu={kartu} />}

        {!kartu && data.faktor.length === 0 && (
          <p className="text-[13px] text-muted-foreground">
            Model ini tidak menghasilkan rincian faktor.
          </p>
        )}
        {!kartu && (
          <ul aria-label="Faktor proyeksi" className="space-y-3">
            {data.faktor.map((f, i) => {
              const naik = f.kontribusi >= 0;
              return (
                <li key={f.nama}>
                  <div className="flex items-baseline justify-between gap-2 text-[13px]">
                    <span
                      className="min-w-0 truncate font-medium"
                      title={f.nama}
                    >
                      {f.nama}
                    </span>
                    <span
                      className={cn(
                        "num shrink-0 text-xs font-semibold",
                        naik
                          ? "text-defisit-ink dark:text-rose-300"
                          : "text-surplus-ink dark:text-blue-300",
                      )}
                    >
                      {naik ? "+" : "−"}
                      {Math.abs(f.kontribusi).toFixed(1).replace(".", ",")} poin
                    </span>
                  </div>
                  <div className="relative mt-1 h-1.5 rounded-full bg-mist-100 dark:bg-white/5">
                    <div className="absolute inset-y-0 left-1/2 w-px bg-navy-900/15 dark:bg-white/20" />
                    <motion.div
                      key={`${data.komoditasKode}-${f.nama}`}
                      className={cn(
                        "absolute inset-y-0 rounded-full",
                        naik ? "left-1/2 bg-defisit" : "right-1/2 bg-surplus",
                      )}
                      initial={{ width: 0 }}
                      animate={{
                        width: `${(Math.abs(f.kontribusi) / maks) * 50}%`,
                      }}
                      transition={{
                        duration: 0.8,
                        ease: ease.garda,
                        delay: i * 0.07,
                      }}
                    />
                  </div>
                  <p className="mt-1 text-xs leading-snug text-muted-foreground">
                    {naik ? "Mendorong harga naik. " : "Menahan harga. "}
                    {f.detail}
                  </p>
                </li>
              );
            })}
          </ul>
        )}

        {data.rekomendasi.length > 0 && (
          <div>
            <p className="text-[13px] font-medium">Saran langkah</p>
            <ul className="mt-1.5 space-y-1 text-[13px]">
              {data.rekomendasi.map((r) => (
                <li key={r} className="flex gap-2">
                  <CheckCircle2 className="mt-0.5 size-3.5 shrink-0 text-data-600" />
                  {r}
                </li>
              ))}
            </ul>
          </div>
        )}

        <div className="border-t border-border pt-3">
          <MetaGrid>
            <MetaItem label="Model">{data.model.nama}</MetaItem>
            <MetaItem label="Versi">
              <span className="num">{data.model.versi}</span>
            </MetaItem>
            <MetaItem label="Rata-rata meleset">
              <Istilah kunci="mape">
                <span className="num">{teksPersen(data.model.mape)}</span>
              </Istilah>
            </MetaItem>
            <MetaItem label="Dilatih ulang">
              {formatTanggal(data.model.dilatih)}
            </MetaItem>
          </MetaGrid>
        </div>
      </div>
    </PanelPas>
  );
}
