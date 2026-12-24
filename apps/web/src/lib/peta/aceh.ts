/**
 * Konstanta dan helper geografis Provinsi Aceh untuk Leaflet. Leaflet memakai urutan `[lat, lng]`, sedangkan GeoJSON
 * memakai `[lng, lat]`: konversi hanya lewat `lngLatKeLatLng` atau `L.geoJSON` supaya sumbu tidak pernah tertukar.
 */

/** `tanpa_data`: neraca wilayah itu belum terisi, jadi statusnya tidak diketahui (bukan "normal"). */
export type StatusWilayah =
  | "defisit"
  | "waspada"
  | "surplus"
  | "normal"
  | "tanpa_data";

export interface MarkerWilayah {
  kode: string;
  nama: string;
  lat: number;
  lng: number;
  delta: number;
  komoditas: string;
  status: StatusWilayah;
  punyaPasar: boolean;
  /** Pengganti warna dan teks status, untuk lapisan yang bukan status harga (mis. inflasi atau skor risiko). */
  tampilan?: TampilanMarker;
}

export interface TampilanMarker {
  warna: string;
  label: string;
  /** Angka di kartu peta. */
  nilai: string;
  /** Kalimat lengkap untuk pembaca layar. */
  aria: string;
  denyut: boolean;
  /** Cincin di sekeliling pin, mis. status neraca. */
  cincin?: { warna: string; jari: number; putus?: string };
}

/** Isi legenda peta bila bukan legenda status bawaan. */
export interface LegendaPeta {
  label: string;
  items: { label: string; warna: string }[];
}

/** Titik tambahan di peta selain pusat kabupaten/kota. */
export interface TitikPeta {
  id: string;
  jenis: "pasar" | "cold-storage" | "pertanian" | "perkampungan";
  nama: string;
  keterangan?: string;
  lat: number;
  lng: number;
}

/** Jarak garis lurus (Haversine) dua koordinat dalam kilometer. */
export function haversineKm(
  lat1: number,
  lng1: number,
  lat2: number,
  lng2: number,
): number {
  const R = 6371.0088;
  const toRad = (deg: number) => (deg * Math.PI) / 180;
  const dLat = toRad(lat2 - lat1);
  const dLng = toRad(lng2 - lng1);
  const a =
    Math.sin(dLat / 2) ** 2 +
    Math.cos(toRad(lat1)) * Math.cos(toRad(lat2)) * Math.sin(dLng / 2) ** 2;
  return 2 * R * Math.atan2(Math.sqrt(a), Math.sqrt(1 - a));
}

export function estimasiJalanKm(lurusKm: number, faktor = 1.28): number {
  return Math.round(lurusKm * faktor * 10) / 10;
}

export function estimasiMenitTempuh(jalanKm: number, kecepatanKmh = 42): number {
  return Math.round((jalanKm / kecepatanKmh) * 60);
}

export function risikoFoodLossDariMenit(
  menit: number,
): "RENDAH" | "SEDANG" | "TINGGI" {
  if (menit >= 240) return "TINGGI";
  if (menit >= 120) return "SEDANG";
  return "RENDAH";
}

export type LatLng = [lat: number, lng: number];
export type BatasLatLng = [baratDaya: LatLng, timurLaut: LatLng];

/** Kotak terkecil yang memuat 23 kabupaten/kota (hasil batas BPS 2020): Simeulue/Singkil sampai Sabang. */
export const BATAS_ACEH: BatasLatLng = [
  [2.004, 95.011],
  [6.077, 98.287],
];

/** Batas geser peta: cukup longgar agar seluruh Aceh tetap bisa ditengahkan di layar lebar maupun sempit. */
export const BATAS_GESER: BatasLatLng = [
  [0.9, 93.4],
  [7.2, 99.9],
];

export const TILE_PETA = {
  url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
  atribusi:
    '&copy; <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">OpenStreetMap</a> · Batas: BPS 2020 via <a href="https://www.geoboundaries.org" target="_blank" rel="noreferrer">geoBoundaries</a> (CC BY 3.0 IGO)',
} as const;

export const URL_GEOJSON_ACEH = "/geojson/aceh-kabupaten.geojson";

export type MetaStatus = Record<
  StatusWilayah,
  { label: string; arti: string; warna: string; urutan: number }
>;

/** Label, arti dalam bahasa sehari-hari, dan warna tiap status harga wilayah. */
export const META_STATUS: MetaStatus = {
  defisit: {
    label: "Defisit",
    arti: "Harga naik tajam karena pasokan kurang. Perlu tindakan segera.",
    warna: "#ef4444",
    urutan: 0,
  },
  waspada: {
    label: "Waspada",
    arti: "Harga mulai naik. Pantau dan siapkan langkah antisipasi.",
    warna: "#f59e0b",
    urutan: 1,
  },
  normal: {
    label: "Normal",
    arti: "Harga stabil, tidak perlu tindakan.",
    warna: "#10b981",
    urutan: 2,
  },
  surplus: {
    label: "Surplus",
    arti: "Pasokan berlebih dan harga turun. Bisa menjadi sumber distribusi.",
    warna: "#3b82f6",
    urutan: 3,
  },
  tanpa_data: {
    label: "Belum ada data",
    arti: "Neraca pasokan wilayah ini belum terisi, jadi statusnya belum diketahui.",
    warna: "#94a3b8",
    urutan: 4,
  },
};

/**
 * Lapisan perubahan harga terbit: kelas dan warna sama, tetapi labelnya hanya bicara harga. Harga yang bergerak
 * tidak membuktikan pasokan berlebih atau kurang.
 */
export const META_HARGA: MetaStatus = {
  defisit: {
    ...META_STATUS.defisit,
    label: "Naik tajam",
    arti: "Ada komoditas yang harganya naik lebih dari 10%.",
  },
  waspada: {
    ...META_STATUS.waspada,
    label: "Naik",
    arti: "Ada komoditas yang harganya naik lebih dari 5%.",
  },
  normal: {
    ...META_STATUS.normal,
    label: "Stabil",
    arti: "Perubahan harga terbesar antara −6% dan +5%.",
  },
  surplus: {
    ...META_STATUS.surplus,
    label: "Turun",
    arti: "Ada komoditas yang turun lebih dari 6%, dan tidak ada yang naik lebih dari 5%.",
  },
  tanpa_data: {
    ...META_STATUS.tanpa_data,
    label: "Belum ada harga",
    arti: "Belum ada harga terbit untuk dibandingkan di wilayah ini.",
  },
};

export const lngLatKeLatLng = ([lng, lat]: readonly [
  number,
  number,
]): LatLng => [lat, lng];

/** Titik berada di dalam kotak Provinsi Aceh. */
export function diDalamBatasAceh(lat: number, lng: number): boolean {
  const [[minLat, minLng], [maxLat, maxLng]] = BATAS_ACEH;
  return lat >= minLat && lat <= maxLat && lng >= minLng && lng <= maxLng;
}

/** Perubahan harga satu wilayah untuk ditampilkan; "–" bila belum ada data. */
export function teksDeltaWilayah(
  m: Pick<MarkerWilayah, "status" | "delta">,
): string {
  return m.status === "tanpa_data" ? "–" : formatDelta(m.delta);
}

/** Perubahan harga bertanda untuk kartu peta, mis. "+12,4%". */
export function formatDelta(delta: number): string {
  const nilai = Math.abs(delta).toLocaleString("id-ID", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  return `${delta > 0 ? "+" : delta < 0 ? "−" : ""}${nilai}%`;
}
