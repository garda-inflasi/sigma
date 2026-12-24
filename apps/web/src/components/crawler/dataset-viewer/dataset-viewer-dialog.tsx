"use client";

import {
  Braces,
  Copy,
  Database,
  ShieldAlert,
  ShieldCheck,
  Table2,
} from "lucide-react";
import { useCallback, useState, type ReactNode } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import { PanelGalat } from "@/components/garda/panel-galat";
import { StatusBadge } from "@/components/garda/status-badge";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import type {
  RunDatasetCrawler,
  SaringPratinjau,
} from "@/lib/api/crawler-dataset";
import { formatAngka, formatTanggal } from "@/lib/format";
import { WaktuRelatif } from "@/components/waktu/waktu-relatif";
import { cn } from "@/lib/utils";
import { useDaftarDataset, usePratinjauDataset } from "./hooks";
import { PanelJson, salinTeks } from "./panel-json";
import { TabelPratinjau } from "./tabel-pratinjau";
import {
  formatUkuranByte,
  formatWaktuWib,
  pendekSha,
  pilihGrup,
  statusRun,
  type TargetDataset,
} from "./util";

export type { TargetDataset } from "./util";

function Chip({
  label,
  children,
  className,
}: {
  label: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "min-w-0 rounded-lg border border-border bg-card px-2.5 py-1.5",
        className,
      )}
    >
      <dt className="text-[10px] font-medium tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="mt-0.5 flex min-w-0 items-center gap-1 font-mono text-xs text-foreground">
        {children}
      </dd>
    </div>
  );
}

function TombolSalin({ teks, label }: { teks: string; label: string }) {
  return (
    <button
      type="button"
      onClick={() => void salinTeks(teks, label)}
      aria-label={`Salin ${label}`}
      title={`Salin ${label}`}
      className="grid size-5 shrink-0 place-items-center rounded text-muted-foreground outline-none hover:bg-secondary hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
    >
      <Copy className="size-3" aria-hidden />
    </button>
  );
}

function Pilih({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5 text-[11px] text-muted-foreground">
      <span aria-hidden>{label}</span>
      {children}
    </div>
  );
}

const teksPeriode = (r: RunDatasetCrawler) => {
  if (!r.periode_sampai) return "";
  const sampai = formatTanggal(r.periode_sampai);
  return r.periode_dari
    ? `Data ${formatTanggal(r.periode_dari)} – ${sampai} · `
    : `Data s.d. ${sampai} · `;
};

/** Label run diawali periode datanya: potongan backfill 2024 ditarik pada hari yang sama dengan data 2026. */
const labelRun = (r: RunDatasetCrawler) =>
  `${teksPeriode(r)}ditarik ${formatWaktuWib(r.selesai ?? r.mulai)} · ${statusRun(r.status).label} · ${formatAngka(r.jumlah_baru)} baris${
    r.arsip_tersedia ? "" : " · arsip tidak tersedia"
  }`;

/**
 * Modal layar penuh untuk melihat isi mentah Parquet Zone 1 hasil crawl: pilih sumber, dataset, dan run, lalu lihat
 * sebagai tabel (saringan, urutan, paginasi server, ekspor CSV) atau JSON (pohon yang bisa dilipat, salin, unduh).
 * `awal` menentukan dataset dan run yang dibuka; tanpa `awal`, dataset dengan run terbaru yang dibuka.
 */
export function DatasetViewerDialog({
  open,
  onOpenChange,
  awal,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  awal?: TargetDataset | null;
}) {
  const kunci = `${awal?.sumber ?? ""}|${awal?.dataset ?? ""}|${awal?.runId ?? ""}`;
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="h-[92vh] max-h-[92vh] w-[96vw] max-w-[96vw] gap-3 overflow-hidden p-4 sm:max-h-[92vh] sm:max-w-[96vw] sm:p-5">
        {open && <IsiViewer key={kunci} awal={awal ?? {}} />}
      </DialogContent>
    </Dialog>
  );
}

function IsiViewer({ awal }: { awal: TargetDataset }) {
  const [pilihan, setPilihan] = useState<TargetDataset>(awal);
  const [mode, setMode] = useState<"tabel" | "json">("tabel");
  const [saring, setSaring] = useState<SaringPratinjau>({});
  const [page, setPage] = useState(1);
  const [limit, setLimit] = useState(100);
  const [tahun, setTahun] = useState<number>();

  const katalog = useDaftarDataset({ limit: 1 });
  const grupSemua = katalog.data?.grup ?? [];
  const grup = pilihGrup(grupSemua, pilihan);
  const riwayat = useDaftarDataset(
    { sumber: grup?.sumber, dataset: grup?.dataset, tahun, limit: 100 },
    !!grup,
  );
  // Tahun terpilih membuka periode terbarunya; tanpa tahun, hasil crawl terakhir.
  const runId =
    pilihan.runId ??
    (tahun ? riwayat.data?.runs[0]?.run_id : grup?.run_terbaru.run_id) ??
    null;
  const cakupan = riwayat.data?.cakupan ?? [];
  const pratinjau = usePratinjauDataset(runId, saring, page, limit);

  const daftarSumber = [...new Set(grupSemua.map((g) => g.sumber))].sort();
  const daftarDataset = grupSemua.filter((g) => g.sumber === grup?.sumber);
  const daftarRun =
    riwayat.data?.runs ?? (grup && !tahun ? [grup.run_terbaru] : []);
  const run =
    daftarRun.find((r) => r.run_id === runId) ??
    (grup?.run_terbaru.run_id === runId ? grup?.run_terbaru : undefined);
  const meta =
    pratinjau.data?.meta.run_id === runId ? pratinjau.data?.meta : undefined;

  const pindah = (p: TargetDataset) => {
    if (p.dataset !== grup?.dataset || p.sumber !== grup?.sumber)
      setTahun(undefined);
    setPilihan(p);
    setPage(1);
  };
  const ubahSaring = useCallback((s: SaringPratinjau) => {
    setSaring(s);
    setPage(1);
  }, []);

  const memuat = runId ? pratinjau.isLoading : katalog.isLoading;
  const sumber = meta?.sumber ?? run?.sumber ?? grup?.sumber ?? pilihan.sumber;
  const dataset =
    meta?.dataset ?? run?.dataset ?? grup?.dataset ?? pilihan.dataset;
  const status = statusRun(meta?.status ?? run?.status ?? "");
  const selesai = meta?.selesai ?? run?.selesai ?? null;
  const sha = meta?.payload_sha256 || run?.payload_sha256 || "";

  return (
    <>
      <DialogHeader className="pr-10">
        <DialogTitle className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
          <Database className="size-4 text-primary" aria-hidden />
          Dataset crawler
          {sumber && dataset && (
            <span className="font-mono text-sm font-normal text-muted-foreground">
              {sumber} / {dataset}
            </span>
          )}
        </DialogTitle>
        <DialogDescription>
          Isi mentah Parquet Zone 1 (ZSTD) dari object storage, dibaca per
          halaman. Identitas petugas dan rahasia pada atribut disamarkan.
        </DialogDescription>
      </DialogHeader>

      {katalog.isError && !katalog.data ? (
        <PanelGalat
          judul="Daftar dataset gagal dimuat"
          error={katalog.error}
          onCoba={() => katalog.refetch()}
        />
      ) : katalog.data && grupSemua.length === 0 && !pilihan.runId ? (
        <EmptyState
          icon={Database}
          title="Belum ada run yang menyimpan Parquet"
          description="Jalankan crawler lebih dulu. Run yang dilewati, duplikat, atau gagal tidak menyimpan berkas."
        />
      ) : (
        <>
          <div className="flex shrink-0 flex-wrap items-end gap-2">
            <Pilih label="Sumber">
              <Select
                value={grup?.sumber ?? ""}
                onValueChange={(v) => pindah({ sumber: v })}
                disabled={daftarSumber.length === 0}
              >
                <SelectTrigger
                  aria-label="Pilih sumber"
                  className="h-8 w-44 text-xs"
                >
                  <SelectValue placeholder="Pilih sumber…" />
                </SelectTrigger>
                <SelectContent>
                  {daftarSumber.map((s) => (
                    <SelectItem key={s} value={s}>
                      {s}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Pilih>
            <Pilih label="Dataset">
              <Select
                value={grup?.dataset ?? ""}
                onValueChange={(v) =>
                  pindah({ sumber: grup?.sumber, dataset: v })
                }
                disabled={daftarDataset.length === 0}
              >
                <SelectTrigger
                  aria-label="Pilih dataset"
                  className="h-8 w-80 max-w-full text-xs"
                >
                  <SelectValue placeholder="Pilih dataset…" />
                </SelectTrigger>
                <SelectContent>
                  {daftarDataset.map((g) => (
                    <SelectItem key={g.dataset} value={g.dataset}>
                      {g.dataset} ({formatAngka(g.jumlah_run)} run)
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Pilih>
            <Pilih label="Run (riwayat)">
              <Select
                value={runId ?? ""}
                onValueChange={(v) =>
                  pindah({
                    sumber: grup?.sumber,
                    dataset: grup?.dataset,
                    runId: v,
                  })
                }
                disabled={daftarRun.length === 0}
              >
                <SelectTrigger
                  aria-label="Pilih run"
                  className="h-8 w-[26rem] max-w-full text-xs"
                >
                  <SelectValue placeholder="Pilih run…" />
                </SelectTrigger>
                <SelectContent>
                  {daftarRun.map((r) => (
                    <SelectItem
                      key={r.run_id}
                      value={r.run_id}
                      textValue={r.run_id}
                    >
                      {labelRun(r)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Pilih>
          </div>

          {cakupan.length > 0 && (
            <div
              role="group"
              aria-label="Tahun data tersimpan"
              className="flex shrink-0 flex-wrap items-center gap-1.5 text-xs"
            >
              <span className="text-muted-foreground">Data tersimpan:</span>
              {[undefined, ...cakupan].map((c) => (
                <button
                  key={c?.tahun ?? "terbaru"}
                  type="button"
                  aria-pressed={tahun === c?.tahun}
                  onClick={() => {
                    setTahun(c?.tahun);
                    pindah({ sumber: grup?.sumber, dataset: grup?.dataset });
                  }}
                  className={cn(
                    "rounded-md border border-border px-2 py-1 outline-none hover:bg-secondary focus-visible:ring-2 focus-visible:ring-ring/50",
                    tahun === c?.tahun && "border-primary bg-primary/10",
                  )}
                >
                  {c ? (
                    <>
                      <span className="num font-semibold">{c.tahun}</span>{" "}
                      <span className="num text-muted-foreground">
                        {formatAngka(c.jumlah_baris)} baris
                      </span>
                    </>
                  ) : (
                    "Crawl terakhir"
                  )}
                </button>
              ))}
            </div>
          )}

          <dl
            aria-label="Metadata penarikan"
            className="flex shrink-0 flex-wrap gap-1.5"
          >
            <Chip label="Status">
              <StatusBadge tone={status.tone}>{status.label}</StatusBadge>
            </Chip>
            <Chip label="Sumber">{sumber ?? "—"}</Chip>
            <Chip label="Dataset" className="max-w-72">
              <span className="truncate" title={dataset}>
                {dataset ?? "—"}
              </span>
            </Chip>
            <Chip label="Waktu ditarik (WIB)">
              {meta?.selesai_wib ?? formatWaktuWib(selesai)}
              {selesai && (
                <span className="font-sans text-muted-foreground">
                  · <WaktuRelatif waktu={selesai} />
                </span>
              )}
            </Chip>
            <Chip label="crawl_date">
              {meta?.crawl_date ?? run?.crawl_date ?? "—"}
            </Chip>
            <Chip label="last_available_date">
              {meta?.last_available_date ?? run?.last_available_date ?? "—"}
            </Chip>
            <Chip label="run_id" className="max-w-[26rem]">
              <span className="truncate" title={runId ?? undefined}>
                {runId ?? "—"}
              </span>
              {runId && <TombolSalin teks={runId} label="run_id" />}
            </Chip>
            <Chip label="Jumlah baris">
              {meta ? formatAngka(meta.jumlah_baris) : "…"}
            </Chip>
            <Chip label="Ukuran Parquet">
              {meta ? formatUkuranByte(meta.ukuran_byte) : "…"}
            </Chip>
            <Chip label="payload_sha256">
              <span title={sha || undefined}>{pendekSha(sha)}</span>
              {sha && <TombolSalin teks={sha} label="SHA-256" />}
              {meta?.sha256_cocok === true && (
                <ShieldCheck
                  className="size-3.5 text-emerald-600"
                  aria-label="SHA-256 berkas cocok"
                />
              )}
              {meta?.sha256_cocok === false && (
                <ShieldAlert
                  className="size-3.5 text-rose-600"
                  aria-label="SHA-256 berkas tidak cocok dengan catatan crawl"
                />
              )}
            </Chip>
          </dl>

          <Tabs
            value={mode}
            onValueChange={(v) => setMode(v === "json" ? "json" : "tabel")}
            className="min-h-0 flex-1 gap-2"
          >
            <TabsList className="shrink-0">
              <TabsTrigger value="tabel" className="px-3 text-xs">
                <Table2 aria-hidden />
                Tabel
              </TabsTrigger>
              <TabsTrigger value="json" className="px-3 text-xs">
                <Braces aria-hidden />
                JSON
              </TabsTrigger>
            </TabsList>
            <TabsContent value="tabel" className="flex min-h-0 flex-col">
              <TabelPratinjau
                runId={runId}
                data={pratinjau.data}
                isLoading={memuat}
                isFetching={pratinjau.isFetching}
                error={pratinjau.error}
                onCoba={() => pratinjau.refetch()}
                saring={saring}
                onSaring={ubahSaring}
                page={page}
                onPage={setPage}
                limit={limit}
                onLimit={(l) => {
                  setLimit(l);
                  setPage(1);
                }}
              />
            </TabsContent>
            <TabsContent value="json" className="flex min-h-0 flex-col">
              <PanelJson
                data={pratinjau.data}
                isLoading={memuat}
                error={pratinjau.error}
                onCoba={() => pratinjau.refetch()}
              />
            </TabsContent>
          </Tabs>
        </>
      )}
    </>
  );
}
