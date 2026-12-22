import type { StatusJadwal } from "@/lib/api/indikator";
import type { Tone } from "@/lib/design/tokens";

/** Label, nada, dan arti tiap status jadwal; status yang `wajib_tarik` memakai nada peringatan. */
export const STATUS_JADWAL_META: Record<
  StatusJadwal,
  { tone: Tone; label: string; arti: string }
> = {
  VALID: {
    tone: "normal",
    label: "Valid",
    arti: "Periode terbaru yang sudah terbit sudah tersimpan; belum ada rilis baru yang terlewat.",
  },
  MENUNGGU_SUMBER: {
    tone: "data",
    label: "Menunggu rilis sumber",
    arti: "Perkiraan rilis sudah lewat dan sudah ditarik, tetapi periode baru belum terbit di sumber.",
  },
  JATUH_TEMPO: {
    tone: "waspada",
    label: "Jatuh tempo — wajib tarik",
    arti: "Perkiraan rilis periode berikutnya sudah lewat dan belum ditarik sejak itu.",
  },
  KEDALUWARSA: {
    tone: "defisit",
    label: "Kedaluwarsa — wajib tarik",
    arti: "Tarik berhasil terakhir lebih tua dari batas umur data (SLA).",
  },
  GAGAL: {
    tone: "kritis",
    label: "Gagal — wajib tarik",
    arti: "Run crawler terbaru gagal.",
  },
  TIDAK_AKTIF: {
    tone: "netral",
    label: "Tidak aktif",
    arti: "Crawler melewati dataset ini (kunci atau variabel belum diisi).",
  },
  BELUM_ADA_DATA: {
    tone: "netral",
    label: "Belum ada data",
    arti: "Belum pernah ada run yang menyimpan data.",
  },
};

export function metaStatusJadwal(status: string): {
  tone: Tone;
  label: string;
  arti: string;
} {
  return (
    STATUS_JADWAL_META[status as StatusJadwal] ?? {
      tone: "netral",
      label: status.replaceAll("_", " ").toLowerCase(),
      arti: "",
    }
  );
}

/** Status satu run crawler (`crawl_runs.status`). */
const STATUS_TARIK: Record<string, { tone: Tone; label: string }> = {
  FRESH: { tone: "normal", label: "Data baru" },
  SKIPPED_DUPLICATE: { tone: "data", label: "Data identik" },
  STALE_CARRIED_FORWARD: { tone: "waspada", label: "Basi (dibawa maju)" },
  SKIPPED: { tone: "netral", label: "Dilewati" },
  ERROR: { tone: "defisit", label: "Gagal" },
  RUNNING: { tone: "data", label: "Berjalan" },
};

export function metaStatusTarik(status: string | null): {
  tone: Tone;
  label: string;
} {
  if (!status) return { tone: "netral", label: "–" };
  return STATUS_TARIK[status] ?? { tone: "netral", label: status };
}
