/**
 * Fungsi murni dataset viewer crawler: format ukuran dan sel, urutan halaman, kolom ekspor CSV, nama berkas, dan
 * pemilihan run awal. Tanpa React supaya dapat dites sebagai unit.
 */
import type {
  BarisPratinjau,
  GrupDatasetCrawler,
  KolomPratinjau,
  NilaiSel,
  RunDatasetCrawler,
} from "@/lib/api/crawler-dataset";
import type { Tone } from "@/lib/design/tokens";

const angka = (n: number, digit = 0) =>
  n.toLocaleString("id-ID", {
    minimumFractionDigits: digit,
    maximumFractionDigits: digit,
  });

/** Ukuran berkas yang mudah dibaca: `512 byte`, `47,1 KiB`, `1,2 MiB`. */
export function formatUkuranByte(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n) || n < 0) return "—";
  if (n >= 1024 * 1024) return `${angka(n / (1024 * 1024), 1)} MiB`;
  if (n >= 1024) return `${angka(n / 1024, 1)} KiB`;
  return `${angka(n)} byte`;
}

/** Waktu dalam WIB, mis. `22 Des 2026 07.00 WIB`; "—" bila kosong atau tidak terbaca. */
export function formatWaktuWib(iso: string | null | undefined): string {
  if (!iso) return "—";
  const t = new Date(iso);
  if (Number.isNaN(t.getTime())) return "—";
  const teks = new Intl.DateTimeFormat("id-ID", {
    timeZone: "Asia/Jakarta",
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  }).format(t);
  return `${teks} WIB`;
}

/** SHA-256 dipendekkan untuk chip (12 karakter pertama). */
export function pendekSha(sha: string | null | undefined): string {
  const s = (sha ?? "").trim();
  if (!s) return "—";
  return s.length > 12 ? `${s.slice(0, 12)}…` : s;
}

/** Status run dengan nada warna dan label pengguna. `STALE_CARRIED_FORWARD` disebut BASI. */
export function statusRun(status: string): { tone: Tone; label: string } {
  switch (status) {
    case "FRESH":
      return { tone: "normal", label: "FRESH" };
    case "SKIPPED_DUPLICATE":
      return { tone: "data", label: "SKIPPED_DUPLICATE" };
    case "STALE_CARRIED_FORWARD":
    case "BASI":
      return { tone: "waspada", label: "BASI" };
    case "ERROR":
      return { tone: "defisit", label: "ERROR" };
    default:
      return { tone: "netral", label: status || "—" };
  }
}

/** Isi sel tabel sebagai teks; null tampil sebagai "—". */
export function teksSel(v: NilaiSel | undefined): string {
  if (v === null || v === undefined) return "—";
  if (typeof v === "boolean") return v ? "true" : "false";
  if (typeof v === "number")
    return Number.isInteger(v) ? String(v) : String(Number(v.toPrecision(12)));
  return v;
}

export type ArahUrut = "naik" | "turun";

/**
 * Baris halaman yang tampil, diurutkan di peramban (paginasi tetap di server). Angka dibandingkan sebagai angka,
 * selainnya dengan urutan teks Indonesia; nilai kosong selalu di akhir.
 */
export function urutkanBaris(
  rows: BarisPratinjau[],
  kolom: string | null,
  arah: ArahUrut,
): BarisPratinjau[] {
  if (!kolom) return rows;
  const faktor = arah === "naik" ? 1 : -1;
  const banding = new Intl.Collator("id-ID", {
    numeric: true,
    sensitivity: "base",
  });
  return [...rows].sort((a, b) => {
    const x = a[kolom];
    const y = b[kolom];
    const kosongX = x === null || x === undefined;
    const kosongY = y === null || y === undefined;
    if (kosongX || kosongY) return kosongX === kosongY ? 0 : kosongX ? 1 : -1;
    if (typeof x === "number" && typeof y === "number") return (x - y) * faktor;
    return banding.compare(String(x), String(y)) * faktor;
  });
}

/** Kolom ekspor CSV mengikuti kolom berkas; nilai disanitasi oleh `exportCsv`. */
export function kolomEkspor(kolom: KolomPratinjau[]) {
  return kolom.map((k) => ({
    header: k.nama,
    value: (r: BarisPratinjau) => {
      const v = r[k.nama];
      return v === null || v === undefined
        ? ""
        : typeof v === "boolean"
          ? v
            ? "true"
            : "false"
          : v;
    },
  }));
}

/** Nama berkas unduhan yang aman: huruf, angka, garis bawah, dan tanda hubung saja. */
export function namaBerkas(...bagian: string[]): string {
  return (
    bagian
      .map((b) => b.replace(/[^A-Za-z0-9_-]+/g, "_").replace(/^_+|_+$/g, ""))
      .filter(Boolean)
      .join("-")
      .slice(0, 150) || "dataset"
  );
}

export interface TargetDataset {
  sumber?: string;
  dataset?: string;
  runId?: string;
}

/** Grup dataset yang dibuka: sesuai sasaran bila ada, selain itu grup dengan run selesai paling baru. */
export function pilihGrup(
  grup: GrupDatasetCrawler[],
  sasaran: TargetDataset,
): GrupDatasetCrawler | null {
  if (grup.length === 0) return null;
  const cocok =
    grup.find(
      (g) => g.sumber === sasaran.sumber && g.dataset === sasaran.dataset,
    ) ??
    (sasaran.sumber
      ? grup.find((g) => g.sumber === sasaran.sumber)
      : undefined);
  if (cocok) return cocok;
  const waktu = (r: RunDatasetCrawler) => r.selesai ?? r.mulai;
  return (
    [...grup].sort((a, b) =>
      waktu(b.run_terbaru).localeCompare(waktu(a.run_terbaru)),
    )[0] ?? null
  );
}

/** Run terbaru yang menyimpan data dari baris kesegaran crawler, atau null bila belum ada yang selesai. */
export function runBerdata<
  R extends {
    run_id: string;
    selesai: string | null;
    jumlah_baru: number;
    status: string;
  },
>(...kandidat: (R | null | undefined)[]): R | null {
  return (
    kandidat.find(
      (r): r is R =>
        !!r &&
        !!r.selesai &&
        r.jumlah_baru > 0 &&
        (r.status === "FRESH" || r.status === "STALE_CARRIED_FORWARD"),
    ) ?? null
  );
}
