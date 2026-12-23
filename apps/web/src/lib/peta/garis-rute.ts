/**
 * Garis rute untuk peta. Arti gaya garis selalu sama: garis utuh adalah jalan sebenarnya, garis putus merah
 * adalah jalan yang tertutup, garis titik adalah pelayaran, dan garis putus abu-abu hanya perkiraan garis lurus.
 */

import type { JarakSpasialResult, OpsiRuteJalan, SegmenRute } from "@/lib/api/spasial-jarak";
import type { RencanaOptimasi } from "@/lib/api/spasial";
import type { AliranPemerataan } from "@/lib/data/types";

export type JenisGaris =
  | "utama"
  | "pengalihan"
  | "alternatif"
  | "terhambat"
  | "terblokir"
  | "laut"
  | "estimasi"
  | "aliran";

export const GAYA_GARIS: Record<
  JenisGaris,
  {
    label: string;
    warna: string;
    tebal: number;
    putus?: string;
    /** Kelas CSS path SVG Leaflet (mis. animasi putus-putus yang bergerak). */
    kelas?: string;
    /** Gambar mata panah searah garis (asal → tujuan). */
    panah?: boolean;
  }
> = {
  utama: { label: "Jalur utama", warna: "#0284c7", tebal: 4.5 },
  pengalihan: { label: "Jalur pengalihan", warna: "#059669", tebal: 4.5 },
  alternatif: { label: "Jalur alternatif", warna: "#4f46e5", tebal: 4.5 },
  terhambat: { label: "Jalan terhambat", warna: "#d97706", tebal: 4.5 },
  terblokir: { label: "Jalur terblokir", warna: "#dc2626", tebal: 4, putus: "6 9" },
  laut: { label: "Kapal penyeberangan", warna: "#0e7490", tebal: 4.5, putus: "1 9" },
  estimasi: { label: "Perkiraan garis lurus", warna: "#64748b", tebal: 3.5, putus: "9 8" },
  aliran: {
    label: "Aliran pemerataan (surplus → defisit)",
    warna: "#7c3aed",
    tebal: 4,
    putus: "10 8",
    kelas: "garda-garis-aliran",
    panah: true,
  },
};

export interface GarisPeta {
  jenis: JenisGaris;
  /** Koordinat GeoJSON `[lng, lat]`. */
  koordinat: [number, number][];
  /** Isi tooltip; baris pertama menjadi judul. */
  keterangan: string[];
  /** Garis pilihan yang tidak aktif digambar lebih tipis. */
  aktif: boolean;
  /** Nomor pilihan yang dipilih saat garis diklik. */
  pilihan?: number;
  /** Tebal khusus garis aktif (mis. sebanding volume); bawaan dari `GAYA_GARIS`. */
  tebal?: number;
}

export interface GarisUkurPeta {
  garis: GarisPeta[];
  /** Label tetap di tengah garis aktif. */
  label?: string;
  /** `false`: peta tidak bergeser ke garis; seluruh Aceh tetap terlihat. */
  bingkai?: boolean;
}

/** `sumber_rute` yang berasal dari jaringan jalan, bukan garis lurus. */
export const dariJaringanJalan = (sumber?: string | null) =>
  sumber === "VALHALLA_OSM" || sumber === "OSRM_OSM" || sumber === "SIMULASI_JARINGAN_JALAN";

export function formatDurasi(menit: number): string {
  const bulat = Math.round(menit);
  const jam = Math.floor(bulat / 60);
  const sisa = bulat % 60;
  if (jam === 0) return `${sisa} mnt`;
  return sisa === 0 ? `${jam} jam` : `${jam} jam ${sisa} mnt`;
}

export const formatKm = (km: number) =>
  `${km.toLocaleString("id-ID", { maximumFractionDigits: 1 })} km`;

/** Selisih terhadap jalur utama, mis. "+63 km, +1 jam 10 mnt". */
export function formatSelisih(km: number, menit: number): string {
  const tanda = (v: number) => (v < 0 ? "−" : "+");
  return `${tanda(km)}${formatKm(Math.abs(km))}, ${tanda(menit)}${formatDurasi(Math.abs(menit))}`;
}

function jenisSegmen(s: Pick<SegmenRute, "moda" | "sumber" | "terblokir" | "dialihkan">): JenisGaris {
  if (s.moda === "LAUT") return "laut";
  if (s.terblokir) return "terblokir";
  if (!dariJaringanJalan(s.sumber)) return "estimasi";
  return s.dialihkan ? "pengalihan" : "utama";
}

function jenisOpsi(r: OpsiRuteJalan, sumber?: string | null): JenisGaris {
  if (!dariJaringanJalan(sumber)) return "estimasi";
  if (r.terdampak_gangguan) return "terhambat";
  if (r.tipe === "Jalur Pengalihan") return "pengalihan";
  return r.tipe === "Jalur Alternatif" ? "alternatif" : "utama";
}

const keteranganOpsi = (r: OpsiRuteJalan) =>
  [
    `${r.tipe}: ${formatKm(r.jarak_km)}, ${formatDurasi(r.durasi_menit)}`,
    r.ringkasan_jalan,
    r.alasan ?? "",
  ].filter(Boolean);

/** Rute perjalanan antara dua titik beserta jalur yang tertutup dan pilihan lain. */
export function garisPerjalanan(h: JarakSpasialResult, dipilih = 0): GarisUkurPeta {
  const rute = h.rute ?? [];
  const segmen = h.segmen ?? [];
  const garis: GarisPeta[] = [];
  const buntu = segmen.some((s) => s.terblokir);
  // Jalur per ruas menunjukkan ruas yang buntu dengan lebih tepat daripada seluruh jalur terdampak.
  const perRuas = segmen.length > 0 && dipilih === 0 && (h.moda === "MULTIMODA" || buntu);

  if (h.rute_diblokir && !(perRuas && buntu)) {
    const r = h.rute_diblokir;
    garis.push({
      jenis: "terblokir",
      koordinat: r.geometry.coordinates,
      keterangan: [
        `Terblokir: ${formatKm(r.jarak_km)}, ${formatDurasi(r.durasi_menit)} bila terbuka`,
        h.alasan_dampak ?? r.ringkasan_jalan,
      ],
      aktif: false,
    });
  }
  rute.forEach((r, i) => {
    if (perRuas && i === 0) return;
    garis.push({
      jenis: jenisOpsi(r, h.sumber_rute),
      koordinat: r.geometry.coordinates,
      keterangan: i === dipilih ? keteranganOpsi(r) : [...keteranganOpsi(r), "Klik untuk memilih"],
      aktif: i === dipilih,
      pilihan: i,
    });
  });
  if (perRuas) {
    for (const s of segmen) {
      garis.push({
        jenis: jenisSegmen(s),
        koordinat: s.geometry.coordinates,
        keterangan: [
          `${s.moda === "LAUT" ? "Kapal" : "Darat"}: ${s.dari} → ${s.ke}`,
          `${formatKm(s.jarak_km)}, ${s.moda === "LAUT" ? "berlayar " : ""}${formatDurasi(s.durasi_menit)}`,
          s.terblokir ? (h.alasan_dampak ?? "Ruas ini terblokir") : s.ringkasan,
        ].filter(Boolean),
        aktif: true,
      });
    }
  }

  const aktif = rute[dipilih];
  const label = aktif
    ? `${dariJaringanJalan(h.sumber_rute) ? aktif.tipe : "Perkiraan"} · ${formatKm(aktif.jarak_km)} · ${formatDurasi(aktif.durasi_menit)}`
    : h.rute_diblokir
      ? "Tidak ada jalur terbuka"
      : undefined;
  return { garis, label };
}

/** Garis lurus sementara ketika rute sedang dihitung atau tidak dapat dihitung. */
export function garisLurus(
  asal: { lat: number; lng: number },
  tujuan: { lat: number; lng: number },
  keterangan: string,
): GarisUkurPeta {
  return {
    garis: [
      {
        jenis: "estimasi",
        koordinat: [
          [asal.lng, asal.lat],
          [tujuan.lng, tujuan.lat],
        ],
        keterangan: [keterangan],
        aktif: true,
      },
    ],
    label: keterangan,
  };
}

/** Semua rute dalam satu rencana distribusi; `dipilih` menonjolkan satu rute. */
export function garisRencana(rencana: RencanaOptimasi, dipilih?: number): GarisUkurPeta {
  return {
    garis: rencana.rute.flatMap((r, i) =>
      r.segmen.map((s) => ({
        jenis: jenisSegmen(s),
        koordinat: s.geometry.coordinates,
        keterangan: [
          `${r.asal} → ${r.tujuan}`,
          `${r.volumeTon.toLocaleString("id-ID", { maximumFractionDigits: 1 })} ton, ${formatKm(r.jarakKm)}, ${formatDurasi(r.jamTempuh * 60)}`,
          s.moda === "LAUT" ? `Kapal: ${s.dari} → ${s.ke}` : "",
          s.dialihkan || s.terblokir ? (r.alasanDampak ?? "") : "",
        ].filter(Boolean),
        aktif: dipilih === undefined || dipilih === i,
        pilihan: i,
      })),
    ),
  };
}

/** Jenis garis yang tampil, urut seperti di `GAYA_GARIS`, untuk legenda. */
export function jenisTampil(g?: GarisUkurPeta | null): JenisGaris[] {
  const ada = new Set(g?.garis.map((x) => x.jenis));
  return (Object.keys(GAYA_GARIS) as JenisGaris[]).filter((j) => ada.has(j));
}

/**
 * Aliran pemerataan surplus → defisit dari `aliran[].koordinat`. Tebal garis sebanding akar volume; aliran tanpa
 * koordinat dilewati (tetap tampil di daftar). `pilihan` = indeks aliran di array masukan.
 */
export function garisAliran(aliran: AliranPemerataan[], dipilih?: number): GarisUkurPeta {
  const maks = Math.max(1, ...aliran.map((a) => a.volumeTon));
  return {
    garis: aliran.flatMap((a, i) =>
      a.koordinat.length < 2
        ? []
        : [
            {
              jenis: "aliran" as const,
              koordinat: a.koordinat,
              keterangan: [
                `${a.asalNama} → ${a.tujuanNama}`,
                `${a.komoditasNama}: ${a.volumeTon.toLocaleString("id-ID", { maximumFractionDigits: 1 })} ton`,
                `${formatKm(a.jarakKm)}, ${formatDurasi(a.jamTempuh * 60)}${a.moda === "DARAT" ? "" : " (dengan kapal)"}`,
              ],
              aktif: dipilih === undefined || dipilih === i,
              pilihan: i,
              tebal: Math.round((2.5 + 4 * Math.sqrt(Math.max(0, a.volumeTon) / maks)) * 10) / 10,
            },
          ],
    ),
  };
}
