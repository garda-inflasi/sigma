import type { NeracaWilayah, StatusNeraca } from "@/lib/api/spasial";
import { komoditasByKode } from "@/lib/data/reference";
import { formatAngka } from "@/lib/format";
import {
  META_STATUS,
  type LegendaPeta,
  type MarkerWilayah,
  type MetaStatus,
  type StatusWilayah,
} from "./aceh";

/**
 * Komoditas yang neracanya bisa diperkirakan (`v_neraca_perkiraan`): BPS menerbitkan produksi per kab/kota dan
 * Susenas konsumsinya. Cabai merah tidak termasuk karena tabel produksinya tidak memuat cabai keriting.
 */
export const KOMODITAS_PERKIRAAN = ["BRS-MED", "BWM", "CBR-RWT", "KTG", "TMT"];
export const KOMODITAS_NERACA_BAWAAN = KOMODITAS_PERKIRAAN[0];

export const TANPA_PERKIRAAN = `Neraca resmi belum diimpor, dan perkiraan hanya tersedia untuk ${KOMODITAS_PERKIRAAN.map(
  (k) => komoditasByKode[k].nama.toLowerCase(),
).join(", ")}. Untuk komoditas lain belum ada angka produksi per kabupaten yang dapat dipakai.`;

/** Penjelasan yang selalu menyertai angka perkiraan; `singkat` untuk kartu kecil. */
export function keteranganPerkiraan(
  items: NeracaWilayah[] | undefined,
  singkat = false,
): string | null {
  const p = items?.find((n) => n.perkiraan)?.perkiraan;
  if (p && singkat)
    return `Perkiraan, bukan neraca resmi: produksi BPS ${p.tahunProduksi} dikurangi konsumsi rumah tangga ${p.tahunKonsumsi}, ton per bulan`;
  return p
    ? `Perkiraan, bukan neraca resmi: produksi BPS ${p.tahunProduksi} dikurangi konsumsi rumah tangga ${p.tahunKonsumsi}, rata-rata ton per bulan. Belum menghitung musim panen, kebutuhan restoran dan industri, susut, serta perdagangan antardaerah. Angka beras dan cabai rawit mencakup semua jenis.`
    : null;
}

/** Status lapisan neraca perkiraan: bicara ton pasokan, bukan perubahan harga. */
export const META_PERKIRAAN: MetaStatus = {
  ...META_STATUS,
  defisit: {
    ...META_STATUS.defisit,
    arti: "Konsumsi rumah tangga lebih besar daripada produksi daerah itu.",
  },
  normal: {
    ...META_STATUS.normal,
    label: "Seimbang",
    arti: "Produksi kira-kira sama dengan konsumsi rumah tangga.",
  },
  surplus: {
    ...META_STATUS.surplus,
    arti: "Produksi lebih besar daripada konsumsi rumah tangga daerah itu.",
  },
  tanpa_data: {
    ...META_STATUS.tanpa_data,
    arti: "Produksi atau konsumsi daerah ini belum tersedia.",
  },
};

/** Legenda peta berwarna ton; "waspada" tidak dipakai pada neraca. */
export const legendaNeraca = (markers: MarkerWilayah[] | undefined): LegendaPeta => ({
  label: "Legenda perkiraan neraca",
  items: [
    META_PERKIRAAN.defisit,
    META_PERKIRAAN.normal,
    META_PERKIRAAN.surplus,
    ...(markers?.some((m) => m.status === "tanpa_data") ? [META_PERKIRAAN.tanpa_data] : []),
  ],
});

const STATUS_PETA: Record<StatusNeraca, StatusWilayah> = {
  surplus: "surplus",
  defisit: "defisit",
  seimbang: "normal",
};

export const formatTonBertanda = (ton: number) =>
  `${ton > 0 ? "+" : ton < 0 ? "−" : ""}${formatAngka(Math.abs(ton), 1)} ton`;

/** Penanda peta dari neraca satu komoditas; daerah tanpa angka tetap "tanpa_data". */
export function markerNeracaTon(
  markers: MarkerWilayah[],
  neraca: NeracaWilayah[],
): MarkerWilayah[] {
  const per = new Map(neraca.map((n) => [n.kabupatenKode, n]));
  return markers.map((m) => {
    const n = per.get(m.kode);
    const status = n ? STATUS_PETA[n.status] : "tanpa_data";
    const { label, warna } = META_PERKIRAAN[status];
    const nilai = n ? formatTonBertanda(n.surplusDefisitTon) : "–";
    return {
      ...m,
      // Hanya untuk mengurutkan: selisih terbesar lebih dulu.
      delta: Math.abs(n?.surplusDefisitTon ?? 0),
      komoditas: n?.komoditas ?? "",
      status,
      tampilan: {
        warna,
        label,
        nilai,
        aria: `${m.nama}: ${label.toLowerCase()} ${nilai}${n ? ` ${n.komoditas.toLowerCase()}` : ""}`,
        denyut: false,
      },
    };
  });
}
