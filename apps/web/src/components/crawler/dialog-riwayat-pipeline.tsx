"use client";

import { keepPreviousData, useQuery } from "@tanstack/react-query";
import {
  BrainCircuit,
  ChevronLeft,
  ChevronRight,
  RotateCcw,
  Search,
} from "lucide-react";
import { useEffect, useState } from "react";
import { StatusBadge } from "@/components/garda/status-badge";
import { Button } from "@/components/ui/button";
import { DateField } from "@/components/ui/date-field";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  FILTER_KOSONG,
  daftarRiwayat,
  type BarisRiwayat,
  type FilterRiwayat,
} from "@/lib/api/riwayat-pipeline";
import type { Tone } from "@/lib/design/tokens";
import { formatAngka, formatPersen, formatTanggal } from "@/lib/format";
import { namaModel } from "@/lib/ml/label";
import { usePipelineJobs } from "@/lib/query/hooks";
import { qk } from "@/lib/query/keys";
import { cn } from "@/lib/utils";

const PER_HALAMAN = 25;
/** Selalu WIB, apa pun zona waktu browser. */
const WAKTU_WIB = new Intl.DateTimeFormat("id-ID", {
  timeZone: "Asia/Jakarta",
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
});
const SEMUA = "SEMUA";

const JENIS: Record<string, string> = {
  LATIH: "Latih ML",
  CRAWL: "Crawl data",
};
const STATUS: Record<string, { tone: Tone; label: string }> = {
  BERHASIL: { tone: "normal", label: "Berhasil" },
  SEBAGIAN: { tone: "waspada", label: "Sebagian" },
  DILEWATI: { tone: "netral", label: "Tanpa data baru" },
  GAGAL: { tone: "defisit", label: "Gagal" },
  BERJALAN: { tone: "data", label: "Berjalan" },
};
const PEMICU: Record<string, string> = {
  JADWAL: "Jadwal",
  CRAWLER: "Data baru crawler",
  MANUAL: "Manual",
  BACKFILL: "Backfill",
  TIDAK_TERCATAT: "Tidak tercatat",
};
const SUMBER = [
  "PIHPS",
  "SP2KP",
  "BPS",
  "BPS_TABLES",
  "DJPK",
  "BMKG",
  "OPEN_METEO",
  "BAPANAS",
  "LAPANGAN",
];

/** Langkah satu pelatihan, sesuai kode worker (docs/arch/PIPELINE-DATA-ML.md §4). */
const POLA: { judul: string; isi: string }[] = [
  {
    judul: "Pemicu",
    isi: "Segera setelah crawler membawa harga konsumen baru. Tiap jam dicek lagi dan dilewati bila harganya belum berubah. Tombol Latih Ulang ML selalu melatih.",
  },
  {
    judul: "Data",
    isi: "Harga SP2KP, PIHPS, dan petugas lapangan; hari besar, cuaca, daerah tetangga, inflasi BPS, dan anggaran DJPK.",
  },
  {
    judul: "Kandidat",
    isi: "8 per deret: harga terakhir, musiman, Holt-Winters, SARIMAX, GBDT, ridge, spasial, dan gabungan model.",
  },
  {
    judul: "Uji mundur",
    isi: "Tiap kandidat menebak harga lampau yang belum dilihatnya, untuk 7, 14, dan 30 hari ke depan.",
  },
  {
    judul: "Pemilihan",
    isi: "Menang bila konsisten minimal 5% lebih akurat dari harga terakhir. Bila tidak ada, dipakai gabungan model.",
  },
  {
    judul: "Terbit",
    isi: "Proyeksi 30 hari dengan rentang bawah dan atas per komoditas dan daerah, lalu tampil di semua halaman.",
  },
];

/** "28,7 dtk" atau "3 mnt 12 dtk". */
export function teksDurasi(ms: number | null): string {
  if (ms === null || ms < 0) return "–";
  const detik = ms / 1000;
  if (detik < 60) return `${formatAngka(detik, 1)} dtk`;
  const bulat = Math.round(detik);
  return `${Math.floor(bulat / 60)} mnt ${bulat % 60} dtk`;
}

/** Model yang dipakai, terbanyak dahulu: "Gabungan model 242". */
export function teksModel(r: BarisRiwayat): string {
  return Object.entries(r.ringkasan.pemenang ?? {})
    .sort((a, b) => b[1] - a[1])
    .map(([k, n]) => `${namaModel(k).replace(/ \(.*\)$/, "")} ${formatAngka(n)}`)
    .join(", ");
}

/** Baris baru satu siklus crawl per sumber, terbanyak dahulu: "SP2KP 465, PIHPS 33". Kosong bila hanya satu sumber. */
export function teksBaruPerSumber(r: BarisRiwayat): string {
  const sumber = Object.entries(r.baris_baru_siklus ?? {});
  if (sumber.length < 2) return "";
  return sumber
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([k, n]) => `${k} ${formatAngka(n)}`)
    .join(", ");
}

function hasilBaris(r: BarisRiwayat): string {
  if (r.jenis === "CRAWL") return `${formatAngka(r.jumlah)} baris baru`;
  return r.jumlah > 0 ? `${formatAngka(r.jumlah)} deret terbit` : "–";
}

/** Pola pelatihan ML dan riwayat semua yang pernah dijalankan (latih dan crawl), terbaru di atas. */
export function DialogRiwayatPipeline({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="h-[calc(100dvh-1rem)] max-h-[calc(100dvh-1rem)] w-[calc(100vw-1rem)] max-w-[calc(100vw-1rem)] gap-3 overflow-y-auto p-4 sm:max-h-[calc(100dvh-1rem)] sm:max-w-[calc(100vw-1rem)] sm:p-5 lg:overflow-hidden">
        <DialogHeader>
          <DialogTitle>Pola dan riwayat pelatihan ML</DialogTitle>
          <DialogDescription>
            Cara model dilatih, dan semua pelatihan serta crawl yang pernah
            dijalankan. Terbaru di atas, waktu WIB.
          </DialogDescription>
        </DialogHeader>
        <IsiRiwayat />
      </DialogContent>
    </Dialog>
  );
}

function IsiRiwayat() {
  const [filter, setFilter] = useState<FilterRiwayat>({
    ...FILTER_KOSONG,
    jenis: "LATIH",
  });
  const [ketik, setKetik] = useState("");
  const [page, setPage] = useState(1);
  const { data: jobs } = usePipelineJobs();
  const berjalan = Boolean(jobs?.pipeline.berjalan || jobs?.crawler.berjalan);

  const ubah = (sebagian: Partial<FilterRiwayat>) => {
    setFilter((f) => ({ ...f, ...sebagian }));
    setPage(1);
  };
  useEffect(() => {
    const id = setTimeout(() => {
      setFilter((f) => (f.cari === ketik ? f : { ...f, cari: ketik }));
      setPage(1);
    }, 300);
    return () => clearTimeout(id);
  }, [ketik]);

  const terbalik = Boolean(
    filter.dari && filter.sampai && filter.dari > filter.sampai,
  );
  const riwayat = useQuery({
    queryKey: qk.crawler.riwayat(filter, page),
    queryFn: () => daftarRiwayat(filter, page, PER_HALAMAN),
    enabled: !terbalik,
    placeholderData: keepPreviousData,
    refetchInterval: berjalan ? 5_000 : 30_000,
  });
  const total = riwayat.data?.total ?? 0;
  const halaman = Math.max(1, Math.ceil(total / PER_HALAMAN));
  const items = riwayat.data?.items ?? [];
  const tersaring =
    ketik !== "" || Object.values(filter).some((v) => v !== "");

  return (
    <>
      <section aria-label="Pola training" className="shrink-0">
        <ol className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-6">
          {POLA.map((p, i) => (
            <li
              key={p.judul}
              className="rounded-lg border border-border bg-secondary/40 p-2.5"
            >
              <p className="text-[13px] font-semibold">
                <span className="num text-muted-foreground">{i + 1}.</span>{" "}
                {p.judul}
              </p>
              <p className="mt-0.5 text-xs leading-snug text-muted-foreground">
                {p.isi}
              </p>
            </li>
          ))}
        </ol>
      </section>

      <div
        role="search"
        aria-label="Saring riwayat"
        className="flex shrink-0 flex-wrap items-center gap-2"
      >
        <div className="relative w-full sm:w-56">
          <Search
            aria-hidden
            className="absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
          />
          <Input
            value={ketik}
            onChange={(e) => setKetik(e.target.value)}
            placeholder="Cari siklus, dataset, pesan"
            aria-label="Cari riwayat"
            className="pl-8"
          />
        </div>
        <Pilih
          label="Jenis"
          semua="Semua jenis"
          nilai={filter.jenis}
          opsi={Object.entries(JENIS)}
          onUbah={(jenis) => ubah({ jenis })}
        />
        <Pilih
          label="Status"
          semua="Semua status"
          nilai={filter.status}
          opsi={Object.entries(STATUS).map(([k, v]) => [k, v.label])}
          onUbah={(status) => ubah({ status })}
        />
        <Pilih
          label="Pemicu"
          semua="Semua pemicu"
          nilai={filter.pemicu}
          opsi={Object.entries(PEMICU)}
          onUbah={(pemicu) => ubah({ pemicu })}
        />
        <Pilih
          label="Sumber"
          semua="Semua sumber"
          nilai={filter.sumber}
          opsi={SUMBER.map((s) => [s, s])}
          onUbah={(sumber) => ubah({ sumber })}
        />
        <DateField
          value={filter.dari}
          onValueChange={(dari) => ubah({ dari })}
          aria-label="Dari tanggal"
          className="w-40"
        />
        <span className="text-xs text-muted-foreground">sampai</span>
        <DateField
          value={filter.sampai}
          onValueChange={(sampai) => ubah({ sampai })}
          aria-label="Sampai tanggal"
          className="w-40"
        />
        {tersaring && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              setKetik("");
              setFilter(FILTER_KOSONG);
              setPage(1);
            }}
          >
            <RotateCcw /> Hapus filter
          </Button>
        )}
      </div>

      <div
        className={cn(
          "min-h-64 flex-1 overflow-auto rounded-lg border border-border lg:min-h-0",
          riwayat.isPlaceholderData && "opacity-60",
        )}
      >
        <table className="w-full min-w-[980px] text-[13px]">
          <thead className="sticky top-0 z-10 bg-card text-left text-xs text-muted-foreground shadow-[inset_0_-1px_0_var(--border)]">
            <tr>
              {[
                "Waktu selesai",
                "Dijalankan",
                "Status",
                "Pemicu",
                "Lama",
                "Data sampai",
                "Hasil",
                "Keterangan",
              ].map((h) => (
                <th key={h} scope="col" className="px-3 py-2 font-medium">
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {items.map((r) => (
              <Baris key={`${r.jenis}-${r.id}`} r={r} />
            ))}
          </tbody>
        </table>
        {items.length === 0 && (
          <p className="p-6 text-center text-[13px] text-muted-foreground">
            {terbalik
              ? "Tanggal awal harus sebelum tanggal akhir."
              : riwayat.isLoading
                ? "Memuat riwayat…"
                : riwayat.isError
                  ? "Riwayat gagal dimuat. Coba lagi sebentar."
                  : tersaring
                    ? "Tidak ada riwayat yang cocok dengan filter ini."
                    : "Belum ada yang dijalankan."}
          </p>
        )}
      </div>

      <div className="flex shrink-0 items-center justify-between gap-2 text-xs text-muted-foreground">
        <span className="num" aria-live="polite">
          {formatAngka(total)} riwayat
        </span>
        <span className="flex items-center gap-1.5">
          <Button
            size="sm"
            variant="outline"
            aria-label="Halaman sebelumnya"
            disabled={page <= 1}
            onClick={() => setPage((p) => p - 1)}
          >
            <ChevronLeft />
          </Button>
          <span className="num">
            {page} / {halaman}
          </span>
          <Button
            size="sm"
            variant="outline"
            aria-label="Halaman berikutnya"
            disabled={page >= halaman}
            onClick={() => setPage((p) => p + 1)}
          >
            <ChevronRight />
          </Button>
        </span>
      </div>
    </>
  );
}

function Baris({ r }: { r: BarisRiwayat }) {
  const st = STATUS[r.status] ?? { tone: "netral" as const, label: r.status };
  const latih = r.jenis === "LATIH";
  const model = latih ? teksModel(r) : "";
  const mape = r.ringkasan.mape_median;
  const perSumber = teksBaruPerSumber(r);
  return (
    <tr className="border-t border-border/60 align-top hover:bg-secondary/40">
      <td className="num px-3 py-2 whitespace-nowrap">
        {WAKTU_WIB.format(new Date(r.selesai ?? r.mulai))}
      </td>
      <td className="px-3 py-2">
        <span className="flex items-center gap-1.5 font-medium whitespace-nowrap">
          {latih && <BrainCircuit aria-hidden className="size-3.5 text-primary" />}
          {latih ? "Latih ML" : `Crawl ${r.sumber}`}
        </span>
        <span className="block text-xs text-muted-foreground">
          {latih ? (r.cycle_id ?? "Tidak ada siklus terbit") : r.dataset}
        </span>
      </td>
      <td className="px-3 py-2">
        <StatusBadge tone={st.tone}>
          {latih && r.status === "DILEWATI" ? "Dilewati" : st.label}
        </StatusBadge>
      </td>
      <td className="px-3 py-2">
        {PEMICU[r.pemicu] ?? r.pemicu}
        {latih && r.sumber && (
          <span className="block text-xs text-muted-foreground">{r.sumber}</span>
        )}
      </td>
      <td className="num px-3 py-2 whitespace-nowrap">
        {teksDurasi(r.durasi_ms)}
        {!latih && (
          <span className="block text-xs text-muted-foreground">
            sejak crawl dimulai
          </span>
        )}
      </td>
      <td className="num px-3 py-2 whitespace-nowrap">
        {r.data_sampai ? formatTanggal(r.data_sampai) : "–"}
      </td>
      <td className="px-3 py-2 whitespace-nowrap">{hasilBaris(r)}</td>
      <td className="max-w-md px-3 py-2 text-xs text-muted-foreground">
        {model && (
          <span className="block text-foreground">
            {model}
            {typeof mape === "number" &&
              ` · galat median ${formatPersen(mape, { digits: 1 })}`}
          </span>
        )}
        <span className="line-clamp-2 break-words" title={r.pesan}>
          {r.pesan || "–"}
        </span>
        {perSumber && (
          <span className="block break-words">
            Baris baru siklus ini: {perSumber}
          </span>
        )}
      </td>
    </tr>
  );
}

function Pilih({
  label,
  semua,
  nilai,
  opsi,
  onUbah,
}: {
  label: string;
  semua: string;
  nilai: string;
  opsi: [string, string][];
  onUbah: (nilai: string) => void;
}) {
  return (
    <Select
      value={nilai || SEMUA}
      onValueChange={(v) => onUbah(v === SEMUA ? "" : v)}
    >
      <SelectTrigger aria-label={label} className="w-auto min-w-36">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={SEMUA}>{semua}</SelectItem>
        {opsi.map(([k, teks]) => (
          <SelectItem key={k} value={k}>
            {teks}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
