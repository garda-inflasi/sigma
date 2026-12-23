/** Aksi yang tersedia per izin dan status, dan perbandingan isi untuk peninjau. Aturan akhirnya tetap di API. */
import type { Bencana, Fase, Peristiwa } from "@/lib/api/kalender";
import { tanggalBisnis } from "@/lib/ml/label";
import {
  LABEL_KEPARAHAN,
  hurufAwal,
  metaKategori,
  namaRegulasi,
  teksCakupan,
} from "./tampilan";

export interface HakKalender {
  kelola: boolean;
  setujui: boolean;
  penggunaId?: string;
}

export interface AksiPeristiwa {
  /** "revisi": peristiwa disetujui tidak ditimpa, perubahan menjadi draf baru. */
  ubah: "langsung" | "revisi" | null;
  ajukan: boolean;
  /** "arsip" wajib beralasan; ditahan selama masih ada revisi terbuka. */
  hapus: "hapus" | "arsip" | null;
  putuskan: boolean;
  /** Pengaju tidak boleh memutuskan usulannya sendiri. */
  pengajuSendiri: boolean;
}

export function aksiPeristiwa(
  p: Pick<
    Peristiwa,
    "status" | "asal" | "revisi_terbuka_id" | "diajukan_oleh"
  >,
  hak: HakKalender,
): AksiPeristiwa {
  const terbuka = p.status === "DRAF" || p.status === "DITOLAK";
  const disetujui = p.status === "DISETUJUI";
  return {
    ubah: !hak.kelola
      ? null
      : terbuka
        ? "langsung"
        : disetujui && !p.revisi_terbuka_id
          ? "revisi"
          : null,
    // Usulan yang ditolak harus diperbaiki dulu; menyimpannya mengembalikan status ke draf.
    ajukan: hak.kelola && p.status === "DRAF",
    hapus:
      !hak.kelola || !(terbuka || disetujui) || p.revisi_terbuka_id
        ? null
        : disetujui || p.asal === "REFERENSI"
          ? "arsip"
          : "hapus",
    putuskan: hak.setujui && p.status === "DIAJUKAN",
    pengajuSendiri:
      !!hak.penggunaId && p.diajukan_oleh?.id === hak.penggunaId,
  };
}

/** Aksi satu fase. Menutup hanya boleh memajukan tanggal selesai. Perpanjangan melanjutkan fase bertanggal akhir yang belum pernah diperpanjang. */
export function aksiFase(
  f: Fase,
  bencana: Pick<Bencana, "status" | "menggantikan_id" | "fase">,
  kelola: boolean,
  hariIni: string,
) {
  const boleh = kelola && bencana.status !== "DIARSIPKAN";
  return {
    tutup: boleh && (f.selesai === null || f.selesai > hariIni),
    lengkapi: boleh && f.selesai !== null,
    perpanjang:
      boleh &&
      f.selesai !== null &&
      f.fase !== "SELESAI" &&
      !bencana.fase.some((x) => x.perpanjangan_dari === f.id),
    // Fase bencana yang pernah disetujui tidak boleh dihapus: model lama merujuknya.
    hapus:
      boleh && bencana.status !== "DISETUJUI" && bencana.menggantikan_id === null,
  };
}

const KOSONG = "–";

/** Bidang yang dibandingkan peninjau, berikut cara menampilkannya. */
const BIDANG: readonly (readonly [string, (p: Peristiwa) => string])[] = [
  ["Nama", (p) => p.nama],
  ["Kode seri", (p) => p.seri_kode],
  ["Kategori", (p) => metaKategori(p.kategori).label],
  ["Hari libur", (p) => (p.hari_libur ? "Ya" : "Tidak")],
  ["Tanggal mulai", (p) => tanggalBisnis(p.tanggal_mulai)],
  [
    "Tanggal selesai",
    (p) =>
      p.tanggal_selesai
        ? tanggalBisnis(p.tanggal_selesai)
        : "Masih berlangsung",
  ],
  ["Tanggal Hijriah", (p) => p.tanggal_hijriah ?? ""],
  [
    "Kepastian",
    (p) => (p.kepastian === "PERKIRAAN" ? "Perkiraan" : "Ditetapkan"),
  ],
  ["Diketahui publik", (p) => tanggalBisnis(p.diketahui_pada)],
  ["Wilayah", (p) => teksCakupan(p, Infinity)],
  ["Komoditas", (p) => p.komoditas.map((k) => k.nama).join(", ")],
  ["Dasar hukum", (p) => (p.regulasi ? namaRegulasi(p.regulasi) : "")],
  ["Deskripsi", (p) => p.deskripsi],
  ["Tautan sumber", (p) => p.url_sumber ?? ""],
  ["Catatan", (p) => p.catatan],
  ["Jenis bencana", (p) => (p.bencana ? hurufAwal(p.bencana.jenis) : "")],
  [
    "Keparahan",
    (p) => (p.bencana ? LABEL_KEPARAHAN[p.bencana.keparahan] : ""),
  ],
  ["Dampak pasokan", (p) => p.bencana?.dampak_pasokan ?? ""],
  ["Sumber data bencana", (p) => p.bencana?.sumber_data ?? ""],
];

export interface BarisBeda {
  bidang: string;
  sebelum: string;
  sesudah: string;
}

/** Revisi: hanya bidang yang berubah. Peristiwa baru (`sebelum` null): semua bidang yang terisi. */
export function bedaPeristiwa(
  sebelum: Peristiwa | null,
  sesudah: Peristiwa,
): BarisBeda[] {
  return BIDANG.map(([bidang, baca]) => ({
    bidang,
    sebelum: (sebelum && baca(sebelum)) || KOSONG,
    sesudah: baca(sesudah) || KOSONG,
  })).filter((b) => b.sebelum !== b.sesudah);
}

/** Bidang tingkat atas yang nilainya berbeda pada catatan audit; muatannya bebas bentuk, jadi hanya namanya. */
export function bidangAuditBerubah(sebelum: unknown, sesudah: unknown): string[] {
  const objek = (v: unknown) =>
    v && typeof v === "object" && !Array.isArray(v)
      ? (v as Record<string, unknown>)
      : null;
  const a = objek(sebelum);
  const b = objek(sesudah);
  if (!a || !b) return [];
  const abaikan = new Set(["versi", "diperbarui_pada"]);
  return [...new Set([...Object.keys(a), ...Object.keys(b)])]
    .filter(
      (k) => !abaikan.has(k) && JSON.stringify(a[k]) !== JSON.stringify(b[k]),
    )
    .map(hurufAwal);
}
