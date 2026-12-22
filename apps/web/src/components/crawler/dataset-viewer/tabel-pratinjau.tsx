"use client";

import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  ChevronLeft,
  ChevronRight,
  Download,
  Loader2,
  RotateCcw,
  Search,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { EmptyState } from "@/components/garda/empty-state";
import { PanelGalat, pesanGalatMuat } from "@/components/garda/panel-galat";
import { TableSkeleton } from "@/components/garda/shimmer";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { kelasKontrol } from "@/components/ui/kontrol";
import {
  BATAS_EKSPOR_PRATINJAU,
  kumpulkanBarisEkspor,
  type PratinjauDataset,
  type SaringPratinjau,
} from "@/lib/api/crawler-dataset";
import { exportCsv } from "@/lib/csv";
import { formatAngka } from "@/lib/format";
import { cn } from "@/lib/utils";
import {
  kolomEkspor,
  namaBerkas,
  teksSel,
  urutkanBaris,
  type ArahUrut,
} from "./util";

/** Jeda ketik sebelum pencarian dan saringan dikirim ke server. */
const JEDA_KETIK_MS = 350;
export const PILIHAN_LIMIT = [50, 100, 200] as const;

const KOLOM_SARING = [
  "q",
  "kabupaten",
  "komoditas",
  "indikator",
  "periode_dari",
  "periode_sampai",
] as const;

/** Saringan tanpa isian kosong, supaya kunci cache sama untuk saringan yang sama maknanya. */
export function bersihkanSaring(s: SaringPratinjau): SaringPratinjau {
  const hasil: SaringPratinjau = {};
  for (const k of KOLOM_SARING) {
    const t = s[k]?.trim();
    if (t) hasil[k] = t;
  }
  return hasil;
}

const sama = (a: SaringPratinjau, b: SaringPratinjau) =>
  KOLOM_SARING.every((k) => (a[k] ?? "").trim() === (b[k] ?? "").trim());

function Isian({
  label,
  className,
  children,
}: {
  label: string;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <label
      className={cn(
        "flex flex-col gap-0.5 text-[11px] text-muted-foreground",
        className,
      )}
    >
      {label}
      {children}
    </label>
  );
}

export function TabelPratinjau({
  runId,
  data,
  isLoading,
  isFetching,
  error,
  onCoba,
  saring,
  onSaring,
  page,
  onPage,
  limit,
  onLimit,
}: {
  runId: string | null;
  data: PratinjauDataset | undefined;
  isLoading: boolean;
  isFetching: boolean;
  error: unknown;
  onCoba: () => void;
  saring: SaringPratinjau;
  onSaring: (s: SaringPratinjau) => void;
  page: number;
  onPage: (p: number) => void;
  limit: number;
  onLimit: (l: number) => void;
}) {
  const [draf, setDraf] = useState<SaringPratinjau>(saring);
  const [urut, setUrut] = useState<{ kolom: string; arah: ArahUrut } | null>(
    null,
  );
  const [mengekspor, setMengekspor] = useState(false);

  // Saringan dikirim sesudah pengguna berhenti mengetik; Enter mengirimnya seketika.
  useEffect(() => {
    if (sama(draf, saring)) return;
    const t = window.setTimeout(
      () => onSaring(bersihkanSaring(draf)),
      JEDA_KETIK_MS,
    );
    return () => window.clearTimeout(t);
  }, [draf, saring, onSaring]);

  const ubah =
    (k: keyof SaringPratinjau) => (e: React.ChangeEvent<HTMLInputElement>) =>
      setDraf((d) => ({ ...d, [k]: e.target.value }));

  const kolom = useMemo(() => data?.columns ?? [], [data]);
  const offset = data ? (data.halaman.page - 1) * data.halaman.limit : 0;
  const baris = useMemo(() => {
    const rows = data?.rows ?? [];
    const nomor = new Map(rows.map((r, i) => [r, i]));
    return urutkanBaris(rows, urut?.kolom ?? null, urut?.arah ?? "naik").map(
      (isi) => ({
        no: nomor.get(isi) ?? 0,
        isi,
      }),
    );
  }, [data, urut]);

  const ganti = (k: string) =>
    setUrut((u) =>
      u?.kolom !== k
        ? { kolom: k, arah: "naik" }
        : u.arah === "naik"
          ? { kolom: k, arah: "turun" }
          : null,
    );

  const adaSaringan = Object.keys(bersihkanSaring(draf)).length > 0;

  async function ekspor() {
    if (!runId || !data) return;
    setMengekspor(true);
    try {
      const hasil = await kumpulkanBarisEkspor(runId, saring);
      exportCsv(
        hasil.baris,
        kolomEkspor(hasil.kolom),
        namaBerkas(
          "dataset",
          data.meta.sumber,
          data.meta.dataset,
          data.meta.run_id,
        ),
      );
      if (hasil.terpotong) {
        toast.warning(
          `Hanya ${formatAngka(hasil.baris.length)} dari ${formatAngka(hasil.total)} baris yang diekspor (batas ${formatAngka(BATAS_EKSPOR_PRATINJAU)}). Persempit saringan untuk sisanya.`,
        );
      } else {
        toast.success(
          `${formatAngka(hasil.baris.length)} baris diekspor ke CSV.`,
        );
      }
    } catch (e) {
      toast.error(`Ekspor CSV gagal. ${pesanGalatMuat(e)}`);
    } finally {
      setMengekspor(false);
    }
  }

  const h = data?.halaman;
  const dari = h && h.total_cocok > 0 && data.rows.length > 0 ? offset + 1 : 0;
  const sampai = h
    ? Math.min(h.total_cocok, offset + (data?.rows.length ?? 0))
    : 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2.5">
      <div
        role="search"
        aria-label="Saring isi dataset"
        className="flex shrink-0 flex-wrap items-end gap-2"
        onKeyDown={(e) => {
          // Enter pada isian mana pun mengirim saringan tanpa menunggu jeda ketik.
          if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
            e.preventDefault();
            onSaring(bersihkanSaring(draf));
          }
        }}
      >
        <Isian label="Cari di semua kolom" className="min-w-56 flex-1">
          <span className="relative">
            <Search
              aria-hidden
              className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground"
            />
            <Input
              type="search"
              value={draf.q ?? ""}
              onChange={ubah("q")}
              placeholder="mis. beras, 1171, pasar…"
              maxLength={100}
              className="h-8 pl-8 text-xs"
            />
          </span>
        </Isian>
        <Isian label="kabupaten_kode" className="w-32">
          <Input
            value={draf.kabupaten ?? ""}
            onChange={ubah("kabupaten")}
            placeholder="1171"
            maxLength={16}
            className="h-8 font-mono text-xs"
          />
        </Isian>
        <Isian label="komoditas_kode" className="w-32">
          <Input
            value={draf.komoditas ?? ""}
            onChange={ubah("komoditas")}
            placeholder="BRS"
            maxLength={64}
            className="h-8 font-mono text-xs"
          />
        </Isian>
        <Isian label="indikator" className="w-44">
          <Input
            value={draf.indikator ?? ""}
            onChange={ubah("indikator")}
            placeholder="harga"
            maxLength={120}
            className="h-8 font-mono text-xs"
          />
        </Isian>
        <Isian label="Periode dari" className="w-36">
          <Input
            type="date"
            value={draf.periode_dari ?? ""}
            onChange={ubah("periode_dari")}
            className="h-8 text-xs"
          />
        </Isian>
        <Isian label="Periode sampai" className="w-36">
          <Input
            type="date"
            value={draf.periode_sampai ?? ""}
            onChange={ubah("periode_sampai")}
            className="h-8 text-xs"
          />
        </Isian>
        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="h-8 px-2 text-xs"
            disabled={!adaSaringan}
            onClick={() => {
              setDraf({});
              onSaring({});
            }}
          >
            <RotateCcw className="mr-1 size-3.5" />
            Reset saringan
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-8 px-2.5 text-xs"
            disabled={!data || mengekspor || data.halaman.total_cocok === 0}
            onClick={ekspor}
            title={`Ekspor semua baris yang cocok dengan saringan (maksimal ${formatAngka(BATAS_EKSPOR_PRATINJAU)} baris)`}
          >
            {mengekspor ? (
              <Loader2 className="mr-1 size-3.5 animate-spin" />
            ) : (
              <Download className="mr-1 size-3.5" />
            )}
            Ekspor CSV
          </Button>
        </div>
      </div>

      <div
        role="region"
        aria-label="Tabel isi dataset"
        aria-busy={isFetching}
        tabIndex={0}
        className={cn(
          "scrollbar-thin relative min-h-0 flex-1 overflow-auto rounded-lg border border-border bg-card outline-none focus-visible:ring-2 focus-visible:ring-ring/40",
          isFetching &&
            !isLoading &&
            "opacity-70 transition-opacity motion-reduce:transition-none",
        )}
      >
        {isLoading ? (
          <TableSkeleton rows={10} cols={6} />
        ) : error && !data ? (
          <PanelGalat
            judul="Isi dataset gagal dimuat"
            error={error}
            onCoba={onCoba}
            className="m-3"
          />
        ) : !data || data.rows.length === 0 ? (
          <EmptyState
            title={
              adaSaringan
                ? "Tidak ada baris yang cocok"
                : "Belum ada baris untuk ditampilkan"
            }
            description={
              adaSaringan
                ? "Ubah atau reset saringan untuk melihat baris lain."
                : undefined
            }
          />
        ) : (
          <table className="w-max min-w-full border-separate border-spacing-0 text-xs">
            <thead className="sticky top-0 z-10 bg-secondary">
              <tr>
                <th
                  scope="col"
                  className="sticky left-0 z-20 border-b border-border bg-secondary px-2.5 py-2 text-right font-medium text-muted-foreground"
                >
                  #
                </th>
                {kolom.map((k) => {
                  const aktif = urut?.kolom === k.nama ? urut.arah : null;
                  const Ikon =
                    aktif === "naik"
                      ? ArrowUp
                      : aktif === "turun"
                        ? ArrowDown
                        : ArrowUpDown;
                  return (
                    <th
                      key={k.nama}
                      scope="col"
                      aria-sort={
                        aktif === "naik"
                          ? "ascending"
                          : aktif === "turun"
                            ? "descending"
                            : "none"
                      }
                      className={cn(
                        "border-b border-border px-2.5 py-1.5 text-left font-medium whitespace-nowrap text-muted-foreground",
                        k.tipe === "angka" && "text-right",
                      )}
                    >
                      <button
                        type="button"
                        onClick={() => ganti(k.nama)}
                        className="inline-flex items-center gap-1 rounded-sm font-mono outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
                        title={`Urutkan halaman ini menurut ${k.nama}`}
                      >
                        {k.nama}
                        <Ikon
                          aria-hidden
                          className={cn("size-3", !aktif && "opacity-40")}
                        />
                      </button>
                    </th>
                  );
                })}
              </tr>
            </thead>
            <tbody>
              {baris.map(({ no, isi }) => (
                <tr key={no} className="hover:bg-secondary/60">
                  <td className="sticky left-0 border-b border-border/60 bg-card px-2.5 py-1.5 text-right font-mono text-muted-foreground tabular-nums">
                    {formatAngka(offset + no + 1)}
                  </td>
                  {kolom.map((k) => {
                    const teks = teksSel(isi[k.nama]);
                    return (
                      <td
                        key={k.nama}
                        title={teks.length > 40 ? teks : undefined}
                        className={cn(
                          "max-w-[28rem] truncate border-b border-border/60 px-2.5 py-1.5 font-mono whitespace-nowrap",
                          k.tipe === "angka" && "text-right tabular-nums",
                          (isi[k.nama] === null || isi[k.nama] === undefined) &&
                            "text-muted-foreground",
                        )}
                      >
                        {teks}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
        <p aria-live="polite">
          {h ? (
            <>
              <span className="font-medium text-foreground tabular-nums">
                {formatAngka(dari)}–{formatAngka(sampai)}
              </span>{" "}
              dari{" "}
              <span className="tabular-nums">{formatAngka(h.total_cocok)}</span>{" "}
              baris cocok · berkas berisi{" "}
              <span className="tabular-nums">{formatAngka(h.total_baris)}</span>{" "}
              baris
            </>
          ) : (
            "Memuat jumlah baris…"
          )}
          <span className="ml-2 text-[11px]">
            Urutan kolom hanya berlaku untuk halaman yang tampil.
          </span>
        </p>
        <div className="flex items-center gap-2">
          <label className="flex items-center gap-1.5">
            Baris per halaman
            <select
              value={limit}
              onChange={(e) => onLimit(Number(e.target.value))}
              className={cn(kelasKontrol, "h-7 px-1.5 text-xs")}
            >
              {PILIHAN_LIMIT.map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
            </select>
          </label>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-7 px-2 text-xs"
            disabled={page <= 1 || !h}
            onClick={() => onPage(page - 1)}
            aria-label="Halaman sebelumnya"
          >
            <ChevronLeft className="size-3.5" />
          </Button>
          <span className="tabular-nums">
            Halaman {formatAngka(page)} dari{" "}
            {formatAngka(h?.jumlah_halaman ?? 1)}
          </span>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-7 px-2 text-xs"
            disabled={!h || page >= h.jumlah_halaman}
            onClick={() => onPage(page + 1)}
            aria-label="Halaman berikutnya"
          >
            <ChevronRight className="size-3.5" />
          </Button>
        </div>
      </div>
    </div>
  );
}
