/** Label, warna, dan nada Kalender Aceh. Warna tidak pernah berdiri sendiri: selalu ditemani teks atau legenda. */
import type {
  Kategori,
  Keparahan,
  NamaFase,
  Peristiwa,
  RegulasiRingkas,
  StatusKalender,
  StatusRegulasi,
} from "@/lib/api/kalender";
import type { Tone } from "@/lib/design/tokens";
import { tanggalBisnis } from "@/lib/ml/label";

export interface MetaKategori {
  label: string;
  /** Titik, batang, dan sel tahun. */
  isi: string;
  garis: string;
  /** Untuk SVG `currentColor`. */
  tinta: string;
}

/**
 * Delapan rona palet kategori tervalidasi (terang dan gelap); bencana memakai tinta netral. Kelas harus literal
 * supaya terbaca pemindai Tailwind.
 */
export const META_KATEGORI: Record<Kategori, MetaKategori> = {
  LIBUR_NASIONAL: {
    label: "Libur nasional",
    isi: "bg-[#ec4647] dark:bg-[#eb6263]",
    garis: "border-[#ec4647] dark:border-[#eb6263]",
    tinta: "text-[#ec4647] dark:text-[#eb6263]",
  },
  CUTI_BERSAMA: {
    label: "Cuti bersama",
    isi: "bg-[#00b894] dark:bg-[#00a888]",
    garis: "border-[#00b894] dark:border-[#00a888]",
    tinta: "text-[#00b894] dark:text-[#00a888]",
  },
  LIBUR_DAERAH: {
    label: "Libur daerah",
    isi: "bg-[#ee7fac] dark:bg-[#e24d8b]",
    garis: "border-[#ee7fac] dark:border-[#e24d8b]",
    tinta: "text-[#ee7fac] dark:text-[#e24d8b]",
  },
  KEAGAMAAN: {
    label: "Keagamaan",
    isi: "bg-[#008a17] dark:bg-[#0aac23]",
    garis: "border-[#008a17] dark:border-[#0aac23]",
    tinta: "text-[#008a17] dark:text-[#0aac23]",
  },
  TRADISI: {
    label: "Tradisi",
    isi: "bg-[#f47230] dark:bg-[#e76624]",
    garis: "border-[#f47230] dark:border-[#e76624]",
    tinta: "text-[#f47230] dark:text-[#e76624]",
  },
  PERINGATAN: {
    label: "Peringatan",
    isi: "bg-[#257de0] dark:bg-[#338ced]",
    garis: "border-[#257de0] dark:border-[#338ced]",
    tinta: "text-[#257de0] dark:text-[#338ced]",
  },
  EVENT: {
    label: "Acara",
    isi: "bg-[#6a4ce2] dark:bg-[#9887ef]",
    garis: "border-[#6a4ce2] dark:border-[#9887ef]",
    tinta: "text-[#6a4ce2] dark:text-[#9887ef]",
  },
  PANEN: {
    label: "Panen",
    isi: "bg-[#f2a600] dark:bg-[#d28e05]",
    garis: "border-[#f2a600] dark:border-[#d28e05]",
    tinta: "text-[#f2a600] dark:text-[#d28e05]",
  },
  BENCANA: {
    label: "Bencana",
    isi: "bg-foreground",
    garis: "border-foreground",
    tinta: "text-foreground",
  },
};

export function hurufAwal(kode: string): string {
  const s = kode.replaceAll("_", " ").toLowerCase();
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** Kategori tak dikenal (API lebih baru) tetap tampil, dengan warna netral. */
export const metaKategori = (k: string): MetaKategori =>
  META_KATEGORI[k as Kategori] ?? {
    ...META_KATEGORI.BENCANA,
    label: hurufAwal(k),
  };

export const META_STATUS: Record<StatusKalender, { tone: Tone; label: string }> =
  {
    DRAF: { tone: "netral", label: "Draf" },
    DIAJUKAN: { tone: "waspada", label: "Menunggu persetujuan" },
    DISETUJUI: { tone: "normal", label: "Disetujui" },
    DITOLAK: { tone: "defisit", label: "Ditolak" },
    DIARSIPKAN: { tone: "netral", label: "Diarsipkan" },
  };

export const META_FASE: Record<
  NamaFase,
  { label: string; tone: Tone; isi: string }
> = {
  SIAGA: { label: "Siaga", tone: "waspada", isi: "bg-waspada" },
  TANGGAP_DARURAT: {
    label: "Tanggap darurat",
    tone: "kritis",
    isi: "bg-kritis",
  },
  TRANSISI_PEMULIHAN: {
    label: "Transisi pemulihan",
    tone: "surplus",
    isi: "bg-surplus",
  },
  REHAB_REKON: {
    label: "Rehabilitasi & rekonstruksi",
    tone: "data",
    isi: "bg-data-600",
  },
  SELESAI: { label: "Selesai", tone: "normal", isi: "bg-normal" },
};

export const LABEL_KEPARAHAN: Record<Keparahan, string> = {
  RINGAN: "Ringan",
  SEDANG: "Sedang",
  BERAT: "Berat",
  SANGAT_BERAT: "Sangat berat",
};

const LABEL_JENIS_REGULASI: Record<string, string> = {
  SKB_MENTERI: "SKB Menteri",
  QANUN: "Qanun",
  PERGUB: "Peraturan Gubernur",
  KEPGUB: "Keputusan Gubernur",
  SE_GUBERNUR: "Surat Edaran Gubernur",
  PERBUP_PERWAL: "Peraturan Bupati/Wali Kota",
  KEPBUP_KEPWAL: "Keputusan Bupati/Wali Kota",
  LAINNYA: "Lainnya",
};
export const labelJenisRegulasi = (j: string) =>
  LABEL_JENIS_REGULASI[j] ?? hurufAwal(j);

export const META_STATUS_REGULASI: Record<
  StatusRegulasi,
  { tone: Tone; label: string }
> = {
  BERLAKU: { tone: "normal", label: "Berlaku" },
  DIUBAH: { tone: "waspada", label: "Diubah" },
  DICABUT: { tone: "defisit", label: "Dicabut" },
};

export const LABEL_ASAL: Record<Peristiwa["asal"], string> = {
  MANUAL: "Diisi manual",
  REFERENSI: "Data referensi",
  SALIN_TAHUN: "Salinan tahun sebelumnya",
  IMPOR: "Impor berkas",
};

/** Nomor regulasi biasanya sudah memuat tahun; tahun hanya ditambahkan bila belum ada. */
export const namaRegulasi = (
  r: Pick<RegulasiRingkas, "jenis" | "nomor" | "tahun">,
) =>
  `${labelJenisRegulasi(r.jenis)} ${r.nomor}${
    r.nomor.includes(String(r.tahun)) ? "" : ` Tahun ${r.tahun}`
  }`;

/** "15 Feb 2026", "15 Feb 2026 – 16 Feb 2026", atau "27 Nov 2025 – masih berlangsung". */
export function teksRentang(mulai: string, selesai: string | null): string {
  if (selesai === null) return `${tanggalBisnis(mulai)} – masih berlangsung`;
  return selesai === mulai
    ? tanggalBisnis(mulai)
    : `${tanggalBisnis(mulai)} – ${tanggalBisnis(selesai)}`;
}

export function teksCakupan(
  p: Pick<Peristiwa, "cakupan" | "kabupaten">,
  maks = 3,
): string {
  if (p.cakupan === "PROVINSI") return "Seluruh Aceh";
  if (p.kabupaten.length === 0) return "Kabupaten belum dipilih";
  const nama = p.kabupaten.slice(0, maks).map((k) => k.nama);
  const sisa = p.kabupaten.length - nama.length;
  return nama.join(", ") + (sisa > 0 ? `, +${sisa} lainnya` : "");
}

/** Hanya http/https yang boleh menjadi tautan; `javascript:` dan sejenisnya ditampilkan sebagai teks biasa. */
export function urlAman(url: string | null | undefined): string | null {
  return url && /^https?:\/\//i.test(url.trim()) ? url.trim() : null;
}
