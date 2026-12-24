/**
 * Inflasi bulanan dan tahunan Provinsi Aceh, lima kota inflasi BPS, dan Indonesia sejak 2019, berikut prediksi bulan
 * yang belum dirilis (`GET /v1/inflasi`, izin `dashboard.eksekutif`). Bentuk data mengikuti docs/kontrak-dan-rute.md.
 *
 * Mode mock sengaja kosong: angka inflasi contoh mudah disangka angka resmi.
 */
import { MODE_MOCK, apiFetch, mockDelay } from "./client";

export type MetodeInflasi = "RESMI" | "RASIO_IHK" | "RANTAI_BULANAN";

export interface AngkaInflasi {
  nilai: number;
  metode: MetodeInflasi;
}

export interface TitikInflasi {
  /** Hari pertama bulan, `YYYY-MM-01`. */
  periode: string;
  mtm: number;
  ihk: number | null;
  ytd: AngkaInflasi | null;
  yoy: AngkaInflasi | null;
}

export interface TahunInflasi {
  tahun: number;
  nilai: number;
  metode: MetodeInflasi;
  /** false = tahun berjalan, baru sampai bulan rilis terakhir. */
  selesai: boolean;
}

export interface WilayahInflasi {
  kode: string;
  nama: string;
  bulanan: TitikInflasi[];
  tahunan: TahunInflasi[];
}

export interface PrediksiInflasi {
  wilayah_kode: string;
  periode: string;
  mtm: number;
  mtm_bawah: number;
  mtm_atas: number;
  yoy: number | null;
  ytd: number | null;
  harga_sampai: string;
  siklus_ml: string | null;
  faktor: { komoditas_kode: string; nama: string; perubahan_pct: number }[];
  akurasi: {
    galat: number;
    galat_dasar: number;
    arah_benar_pct: number;
    jumlah_uji: number;
  };
  diperbarui_pada: string;
}

export interface RiwayatPrediksiInflasi {
  wilayah_kode: string;
  periode: string;
  dibuat_tanggal: string;
  mtm: number;
  mtm_bawah: number;
  mtm_atas: number;
  aktual: number;
}

export interface DataInflasi {
  rilis: {
    periode_terakhir: string | null;
    periode_berikutnya: string | null;
    perkiraan_rilis: string | null;
    ditarik_pada: string | null;
  };
  sasaran: { tahun: number; bawah: number; atas: number }[];
  wilayah: WilayahInflasi[];
  prediksi: PrediksiInflasi[];
  riwayat_prediksi: RiwayatPrediksiInflasi[];
}

const KOSONG: DataInflasi = {
  rilis: {
    periode_terakhir: null,
    periode_berikutnya: null,
    perkiraan_rilis: null,
    ditarik_pada: null,
  },
  sasaran: [],
  wilayah: [],
  prediksi: [],
  riwayat_prediksi: [],
};

export async function dataInflasi(): Promise<DataInflasi> {
  if (MODE_MOCK) return mockDelay(KOSONG);
  return {
    ...KOSONG,
    ...(await apiFetch<Partial<DataInflasi>>("/v1/inflasi")),
  };
}

export const UKURAN = ["mtm", "yoy", "ytd", "ihk"] as const;
export type UkuranInflasi = (typeof UKURAN)[number];

export interface SelInflasi {
  nilai: number | null;
  /** `HITUNG` = dihitung aplikasi dari angka BPS; `PREDIKSI` = belum dirilis. */
  jenis: "RESMI" | "HITUNG" | "PREDIKSI";
  metode?: MetodeInflasi;
  rentang?: [number, number];
}

const dariAngka = (a: AngkaInflasi | null): SelInflasi | null =>
  a && {
    nilai: a.nilai,
    jenis: a.metode === "RESMI" ? "RESMI" : "HITUNG",
    metode: a.metode,
  };

/** Satu baris tabel tahunan: 12 bulan dan kolom "Tahunan"; null = BPS tidak punya angkanya. */
export function barisTahun(
  w: WilayahInflasi,
  tahun: number,
  ukuran: UkuranInflasi,
  prediksi: readonly PrediksiInflasi[],
): {
  bulan: (SelInflasi | null)[];
  tahunan: (SelInflasi & { selesai: boolean }) | null;
} {
  const bulan = Array.from({ length: 12 }, (_, i): SelInflasi | null => {
    const periode = `${tahun}-${String(i + 1).padStart(2, "0")}-01`;
    const t = w.bulanan.find((x) => x.periode === periode);
    if (t) {
      if (ukuran === "mtm") return { nilai: t.mtm, jenis: "RESMI" };
      if (ukuran === "ihk")
        return t.ihk === null ? null : { nilai: t.ihk, jenis: "RESMI" };
      return dariAngka(t[ukuran]);
    }
    const p = prediksi.find(
      (x) => x.wilayah_kode === w.kode && x.periode === periode,
    );
    if (!p || ukuran === "ihk" || p[ukuran] === null) return null;
    return {
      nilai: p[ukuran],
      jenis: "PREDIKSI",
      ...(ukuran === "mtm" && {
        rentang: [p.mtm_bawah, p.mtm_atas] as [number, number],
      }),
    };
  });
  const th = w.tahunan.find((x) => x.tahun === tahun);
  const sel = th && dariAngka(th);
  return { bulan, tahunan: th && sel ? { ...sel, selesai: th.selesai } : null };
}

/** Tahun yang punya angka, terbaru dulu. */
export function daftarTahun(d: DataInflasi): number[] {
  const tahun = new Set<number>();
  for (const w of d.wilayah)
    for (const t of w.bulanan) tahun.add(Number(t.periode.slice(0, 4)));
  for (const p of d.prediksi) tahun.add(Number(p.periode.slice(0, 4)));
  return [...tahun].sort((a, b) => b - a);
}

export const LABEL_METODE: Record<MetodeInflasi, string> = {
  RESMI: "Angka resmi BPS",
  RASIO_IHK: "Dihitung dari IHK BPS (rumus yang sama dengan BPS)",
  RANTAI_BULANAN:
    "Dihitung dari rangkaian inflasi bulanan BPS; bisa berbeda sampai 0,03 poin",
};
