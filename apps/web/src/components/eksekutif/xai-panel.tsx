"use client";

import { motion } from "motion/react";
import { ArrowRightLeft, BrainCircuit, CheckCircle2, Download, MessageSquareWarning } from "lucide-react";
import { useRouter } from "next/navigation";
import { Area, CartesianGrid, ComposedChart, Line, ReferenceLine, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import { toast } from "sonner";
import { GlassTooltip } from "@/components/charts/glass-tooltip";
import { PanelTitle } from "@/components/garda/page-header";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Segmented } from "@/components/garda/segmented";
import { PanelSkeleton, Shimmer } from "@/components/garda/shimmer";
import { SpringButton } from "@/components/garda/spring-button";
import { StatusBadge } from "@/components/garda/status-badge";
import { ArahProyeksi, RentangProyeksi } from "@/components/prediksi/panel-proyeksi";
import { teksPersen } from "@/lib/api/prediksi";
import { useCan } from "@/lib/auth/session-context";
import { KOMODITAS } from "@/lib/data/reference";
import { garda } from "@/lib/design/tokens";
import { formatRupiah, formatTanggal } from "@/lib/format";
import { ease } from "@/lib/motion/presets";
import { useUnduhProyeksi, useXai } from "@/lib/query/hooks";
import { cn } from "@/lib/utils";

const komoditasPilot = KOMODITAS.filter((k) => k.pilot);

/**
 * Panel Explainable AI: proyeksi + pita ketidakpastian, kontribusi faktor,
 * narasi, kartu model, dan aksi human-in-the-loop.
 */
export function XaiPanel({ kode, onKodeChange, className }: { kode: string; onKodeChange: (k: string) => void; className?: string }) {
  const { data, isFetching, isError, error, refetch } = useXai(kode);
  const router = useRouter();
  const bisaKelola = useCan("intervensi.kelola");
  const bisaSetujui = useCan("intervensi.setujui");
  const bisaUnduh = useCan("prediksi.lihat");
  const unduh = useUnduhProyeksi();

  if (!data && isError)
    return <PanelGalat judul="Proyeksi harga gagal dimuat." error={error} onCoba={() => void refetch()} className={className} />;
  if (!data) return <PanelSkeleton className={className} />;
  const naik = (data.perubahanPct ?? 0) >= 0;
  const akhir = data.seri.findLast((s) => s.proyeksi !== undefined)?.proyeksi;
  const maxK = Math.max(...data.faktor.map((f) => Math.abs(f.kontribusi)), 0.1);
  const hariIni = data.seri.find((s) => s.proyeksi !== undefined && s.aktual !== undefined)?.tanggal;

  return (
    <section className={cn("glass flex min-w-0 flex-col rounded-lg p-3.5 lg:min-h-0", className)}>
      <PanelTitle
        title="Proyeksi harga & penjelasan model"
        description="Mengapa model memperkirakan pergerakan ini"
        actions={
          <Segmented
            layoutId="xai-komoditas"
            size="sm"
            value={kode}
            onChange={onKodeChange}
            options={komoditasPilot.map((k) => ({ value: k.kode, label: k.nama.replace(" keriting", "") }))}
          />
        }
      />

      <div className={cn("mt-3 grid grid-cols-1 gap-3 transition-opacity lg:min-h-0 lg:flex-1 lg:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)] lg:grid-rows-[minmax(0,1fr)_auto]", isFetching && "opacity-70")}>
        <div className="flex min-w-0 flex-col lg:min-h-0">
          <p className="font-display text-display-sm leading-snug font-semibold text-navy-900 dark:text-white">
            <ArahProyeksi nama={data.nama} pct={data.perubahanPct} akhir={akhir} /> dalam {data.horizonHari} hari
          </p>
          <p className="mt-1 text-sm text-muted-foreground">
            <RentangProyeksi interval={data.interval} hargaKini={data.hargaKini} />
          </p>
          <div className="mt-2 h-56 lg:h-auto lg:min-h-0 lg:flex-1">
            <ResponsiveContainer width="100%" height="100%">
              <ComposedChart data={data.seri} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
                <defs>
                  <linearGradient id="g-band" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0%" stopColor={naik ? garda.status.defisit.base : garda.status.surplus.base} stopOpacity={0.22} />
                    <stop offset="100%" stopColor={naik ? garda.status.defisit.base : garda.status.surplus.base} stopOpacity={0.06} />
                  </linearGradient>
                </defs>
                <CartesianGrid vertical={false} stroke="var(--border)" />
                <XAxis dataKey="tanggal" tickFormatter={(v) => formatTanggal(v, "d MMM")} tick={{ fontSize: 11, fill: "var(--muted-foreground)" }} axisLine={false} tickLine={false} minTickGap={30} />
                <YAxis tickFormatter={(v) => `${Math.round(v / 1000)}rb`} tick={{ fontSize: 11, fill: "var(--muted-foreground)", fontFamily: "var(--font-mono)" }} axisLine={false} tickLine={false} width={44} domain={["auto", "auto"]} />
                <Tooltip content={<GlassTooltip valueFormat={(v) => formatRupiah(v)} />} />
                {hariIni && <ReferenceLine x={hariIni} stroke={garda.navy[300]} strokeDasharray="3 3" label={{ value: "Hari ini", position: "insideTopLeft", fontSize: 10, fill: garda.navy[500] }} />}
                <Area dataKey="rentang" name="Rentang" stroke="none" fill="url(#g-band)" animationDuration={1200} />
                <Line dataKey="aktual" name="Aktual" stroke={garda.navy[700]} strokeWidth={2} dot={false} animationDuration={1100} />
                <Line dataKey="proyeksi" name="Proyeksi" stroke={naik ? garda.status.defisit.base : garda.status.surplus.base} strokeWidth={2} strokeDasharray="5 4" dot={false} animationBegin={900} animationDuration={900} />
              </ComposedChart>
            </ResponsiveContainer>
          </div>
        </div>

        <div className="flex min-w-0 flex-col lg:min-h-0">
          <p className="shrink-0 text-sm font-medium">Kontribusi faktor (poin persen)</p>
          <ul className="scrollbar-thin mt-2 space-y-2.5 pr-1 lg:min-h-0 lg:flex-1 lg:overflow-y-auto">
            {data.faktor.map((f, i) => {
              const pos = f.kontribusi >= 0;
              return (
                <li key={f.nama}>
                  <div className="flex items-baseline justify-between gap-2 text-sm">
                    <span className="truncate">{f.nama}</span>
                    <span className={cn("num text-xs font-semibold", pos ? "text-defisit-ink dark:text-rose-300" : "text-surplus-ink dark:text-blue-300")}>{pos ? "+" : "−"}{Math.abs(f.kontribusi).toFixed(1).replace(".", ",")}</span>
                  </div>
                  <div className="relative mt-1.5 h-2 rounded-full bg-mist-100 dark:bg-white/5">
                    <div className="absolute inset-y-0 left-1/2 w-px bg-navy-900/15 dark:bg-white/20" />
                    <motion.div
                      key={`${data.komoditasKode}-${f.nama}`}
                      className={cn("absolute inset-y-0 rounded-full", pos ? "left-1/2 bg-defisit" : "right-1/2 bg-surplus")}
                      initial={{ width: 0 }}
                      animate={{ width: `${(Math.abs(f.kontribusi) / maxK) * 50}%` }}
                      transition={{ duration: 0.8, ease: ease.garda, delay: i * 0.07 }}
                    />
                  </div>
                  <p className="mt-1 text-xs text-muted-foreground">{f.detail}</p>
                </li>
              );
            })}
          </ul>
        </div>

        <div className="scrollbar-thin min-w-0 rounded-lg bg-data-50/70 p-3 lg:max-h-56 lg:overflow-y-auto dark:bg-data-500/10">
          <p className="flex items-center gap-2 text-sm font-medium text-data-800 dark:text-data-200"><BrainCircuit className="size-4" /> Ringkasan model{data.demo && <StatusBadge tone="waspada" className="ml-1">Data demo</StatusBadge>}</p>
          <p className="mt-1 text-[13px] leading-snug text-data-900/80 dark:text-data-100/80">{data.narasi}</p>
          <ul className="mt-2 space-y-0.5 text-[13px]">
            {data.rekomendasi.map((r) => <li key={r} className="flex gap-2"><CheckCircle2 className="mt-0.5 size-4 shrink-0 text-data-600" /> {r}</li>)}
          </ul>
        </div>
        <div className="flex min-w-0 flex-col justify-between gap-3 rounded-lg border border-border p-3">
          <dl className="grid grid-cols-2 gap-x-3 gap-y-1.5 text-sm">
            <div><dt className="text-xs text-muted-foreground">Model</dt><dd className="mt-0.5 font-medium">{data.model.nama}</dd></div>
            <div><dt className="text-xs text-muted-foreground">Versi</dt><dd className="num mt-0.5">{data.model.versi}</dd></div>
            <div><dt className="text-xs text-muted-foreground">MAPE 30 hari</dt><dd className="num mt-0.5">{teksPersen(data.model.mape)}</dd></div>
            <div><dt className="text-xs text-muted-foreground">Dilatih ulang</dt><dd className="mt-0.5">{formatTanggal(data.model.dilatih)}</dd></div>
          </dl>
          <div className="flex flex-wrap gap-2">
            {bisaKelola && (
              <SpringButton size="sm" variant="primary" onClick={() => { toast.success("Kartu intervensi dibuat", { description: `${data.nama} masuk ke tahap EWS terpicu.` }); router.push("/intervensi?siklus=tekanan"); }}>
                <ArrowRightLeft /> Teruskan ke intervensi
              </SpringButton>
            )}
            {bisaSetujui && (
              <SpringButton size="sm" variant="data" onClick={() => toast.success("Rekomendasi disetujui", { description: "Keputusan tercatat di audit trail." })}>
                <CheckCircle2 /> Setujui rekomendasi
              </SpringButton>
            )}
            {bisaUnduh && (
              <SpringButton size="sm" variant="soft" disabled={unduh.isPending} onClick={() => unduh.mutate(data.komoditasKode)}>
                <Download /> Unduh CSV
              </SpringButton>
            )}
            <SpringButton size="sm" variant="soft" onClick={() => toast("Permintaan kajian dikirim ke Unit Data & Statistik")}>
              <MessageSquareWarning /> Minta kajian ulang
            </SpringButton>
          </div>
        </div>
      </div>
    </section>
  );
}

export function XaiPanelSkeleton() {
  return <Shimmer className="h-[640px] w-full rounded-xl" />;
}
