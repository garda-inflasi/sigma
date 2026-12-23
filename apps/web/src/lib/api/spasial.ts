/**
 * Pemetaan peta spasial dari representasi API Go (snake_case) ke model UI.
 * Endpoint: GET /v1/spasial/{wilayah,rute,kandidat-cold-storage}.
 */

import type { MarkerWilayah } from "@/lib/peta/aceh";
import { formatWilayah } from "./cold-storage";
import type { SegmenRute, StatusMesinRute } from "./spasial-jarak";

export interface MarkerResponse {
  kode: string;
  /** Nama resmi, mis. "KOTA BANDA ACEH". */
  nama: string;
  lat: number;
  lng: number;
  delta: number;
  komoditas: string;
  status: MarkerWilayah["status"];
  punya_pasar: boolean;
}

export interface RuteResponse {
  id: string;
  asal: string;
  tujuan: string;
  komoditas_nama: string;
  volume_ton: number;
  jarak_km: number;
  jam_tempuh: number;
  biaya: number;
  /** Dihitung dari perkiraan neraca, bukan neraca resmi. */
  perkiraan?: boolean;
}

export interface KandidatResponse {
  id: string;
  lokasi: string;
  skor: number;
  alasan: string;
  status: string;
}

export interface Rute {
  id: string;
  asal: string;
  tujuan: string;
  komoditas: string;
  volumeTon: number;
  jarakKm: number;
  jamTempuh: number;
  biaya: number;
  perkiraan?: boolean;
}

export interface KandidatColdStorage {
  id: string;
  lokasi: string;
  skor: number;
  alasan: string;
  /** Sudah direncanakan atau usulan baru. */
  rencana: boolean;
}

/** Geometri GeoJSON satu wilayah (Polygon atau MultiPolygon). */
export type GeometriGeoJSON =
  | { type: "Polygon"; coordinates: number[][][] }
  | { type: "MultiPolygon"; coordinates: number[][][][] };

/** `GET /v1/spasial/geometri`: FeatureCollection; `perkiraan` benar bila bukan batas resmi. */
export interface GeometriResponse {
  type: "FeatureCollection";
  features: {
    id: string;
    properties: {
      kode: string;
      nama: string;
      level: string;
      sumber: string;
      perkiraan: boolean;
      keterangan: string;
    };
    geometry: GeometriGeoJSON;
  }[];
}

export interface GeometriWilayah {
  kode: string;
  nama: string;
  /** Poligon perkiraan, bukan batas administratif resmi. */
  perkiraan: boolean;
  geometry: GeometriGeoJSON;
}

export function toGeometri(r: GeometriResponse): GeometriWilayah[] {
  return r.features.map((f) => ({
    kode: f.properties.kode,
    nama: formatWilayah(f.properties.nama),
    perkiraan: f.properties.perkiraan,
    geometry: f.geometry,
  }));
}

/** Tingkat zoom bawaan untuk geometri peta (cukup rinci untuk satu provinsi). */
export const ZOOM_GEOMETRI = 11;

/**
 * FeatureCollection untuk lapisan peta: tiap wilayah membawa `status` marker-nya
 * supaya warna isian ditentukan data, bukan kode komponen.
 */
export function geometriKeFeatureCollection(
  geometri: GeometriWilayah[],
  markers: MarkerWilayah[],
) {
  const status = new Map(markers.map((m) => [m.kode, m.status]));
  return {
    type: "FeatureCollection" as const,
    features: geometri.map((g) => ({
      type: "Feature" as const,
      id: g.kode,
      properties: {
        kode: g.kode,
        nama: g.nama,
        status: status.get(g.kode) ?? "normal",
        perkiraan: g.perkiraan,
      },
      geometry: g.geometry,
    })),
  };
}

/** Isian optimasi rute; nilai kosong memakai bawaan server. */
export interface OptimasiParams {
  komoditasKode: string;
  /** Tambahan/kurangan surplus (ton) per wilayah untuk simulasi skenario; tidak dapat disimpan. */
  penyesuaian?: { kabupatenKode: string; ton: number }[];
  maksJamTempuh?: number;
  simpan?: boolean;
}

export interface OptimasiResponse {
  komoditas_kode: string;
  komoditas_nama: string;
  periode: string;
  sumber_neraca?: "RESMI" | "PERKIRAAN" | "DEMO";
  rute: {
    asal_kode: string;
    asal: string;
    tujuan_kode: string;
    tujuan: string;
    volume_ton: number;
    jarak_km: number;
    jam_tempuh: number;
    biaya: number;
    sumber_jarak?: SumberJarakRencana;
    /** Kosong bila garis tidak sempat digambar. */
    segmen?: SegmenRencana[];
    alasan_dampak?: string | null;
  }[];
  total_volume_ton: number;
  total_biaya: number;
  belum_terpenuhi: { kode: string; nama: string; ton: number }[];
  surplus_sisa: { kode: string; nama: string; ton: number }[];
  /** Biaya rencana serakah (pasangan terdekat dulu) untuk volume yang sama; null bila tak sebanding. */
  biaya_pembanding: number | null;
  penghematan_persen: number | null;
  /** ID BIGINT rencana (string desimal); terisi bila rencana disimpan. */
  optimasi_id: string | null;
  /** Kode tampilan rencana (OPT-000042); terisi bersama `optimasi_id`. */
  optimasi_kode?: string | null;
  status_mesin?: StatusMesinRute;
  keterangan_sumber?: string;
  tarif_ton_km?: number;
}

/** Asal jarak satu rute: jaringan jalan, jalan dan kapal, atau garis lurus dengan faktor jalan. */
export type SumberJarakRencana = "VALHALLA" | "MULTIMODA" | "ESTIMASI";

export type SegmenRencana = Pick<
  SegmenRute,
  "moda" | "dari" | "ke" | "sumber" | "dialihkan" | "terblokir" | "geometry"
>;

export interface RuteRencana extends Rute {
  sumberJarak: SumberJarakRencana;
  segmen: SegmenRencana[];
  /** Gangguan jalan yang mengenai rute ini. */
  alasanDampak: string | null;
}

export interface RencanaOptimasi {
  komoditasKode: string;
  komoditasNama: string;
  periode: string;
  /** Neracanya perkiraan (produksi BPS dikurangi konsumsi), bukan data resmi. */
  perkiraan: boolean;
  rute: RuteRencana[];
  totalVolumeTon: number;
  totalBiaya: number;
  /** Defisit yang tidak tertutup: nama wilayah dan ton. */
  belumTerpenuhi: { kode: string; nama: string; ton: number }[];
  surplusSisa: { kode: string; nama: string; ton: number }[];
  /** Penghematan terhadap rencana serakah (persen); null bila tidak sebanding. */
  penghematanPersen: number | null;
  /** Terisi bila rencana disimpan sebagai usulan rute. */
  optimasiId: string | null;
  /** Kode tampilan rencana tersimpan; teks untuk manusia memakai `optimasiKode ?? optimasiId`. */
  optimasiKode: string | null;
  /** Kalimat tentang asal jarak; null bila semua jarak dari jaringan jalan. */
  keteranganSumber: string | null;
  tarifTonKm: number | null;
}

/** Badan permintaan POST /v1/spasial/optimasi-rute (snake_case, kolom kosong dibuang). */
export function toOptimasiBody(p: OptimasiParams): Record<string, unknown> {
  return {
    komoditas_kode: p.komoditasKode,
    penyesuaian: p.penyesuaian?.length
      ? p.penyesuaian.map((a) => ({
          kabupaten_kode: a.kabupatenKode,
          ton: a.ton,
        }))
      : undefined,
    maks_jam_tempuh: p.maksJamTempuh || undefined,
    simpan: p.simpan || undefined,
  };
}

export function toRencanaOptimasi(r: OptimasiResponse): RencanaOptimasi {
  return {
    komoditasKode: r.komoditas_kode,
    komoditasNama: r.komoditas_nama,
    periode: r.periode,
    perkiraan: r.sumber_neraca === "PERKIRAAN",
    rute: r.rute.map((x) => ({
      id: `${x.asal_kode}-${x.tujuan_kode}`,
      asal: formatWilayah(x.asal),
      tujuan: formatWilayah(x.tujuan),
      komoditas: r.komoditas_nama,
      volumeTon: x.volume_ton,
      jarakKm: x.jarak_km,
      jamTempuh: x.jam_tempuh,
      biaya: x.biaya,
      sumberJarak: x.sumber_jarak ?? "ESTIMASI",
      segmen: x.segmen ?? [],
      alasanDampak: x.alasan_dampak ?? null,
    })),
    totalVolumeTon: r.total_volume_ton,
    totalBiaya: r.total_biaya,
    belumTerpenuhi: r.belum_terpenuhi.map((s) => ({
      ...s,
      nama: formatWilayah(s.nama),
    })),
    surplusSisa: r.surplus_sisa.map((s) => ({
      ...s,
      nama: formatWilayah(s.nama),
    })),
    penghematanPersen: r.penghematan_persen,
    optimasiId: r.optimasi_id,
    optimasiKode: r.optimasi_kode ?? null,
    keteranganSumber: r.status_mesin === "TERHUBUNG" ? null : (r.keterangan_sumber ?? null),
    tarifTonKm: r.tarif_ton_km ?? null,
  };
}

export function toMarker(r: MarkerResponse): MarkerWilayah {
  return {
    kode: r.kode,
    nama: formatWilayah(r.nama),
    lat: r.lat,
    lng: r.lng,
    delta: r.delta,
    komoditas: r.komoditas,
    status: r.status,
    punyaPasar: r.punya_pasar,
  };
}

export function toRute(r: RuteResponse): Rute {
  return {
    id: r.id,
    asal: formatWilayah(r.asal),
    tujuan: formatWilayah(r.tujuan),
    komoditas: r.komoditas_nama,
    volumeTon: r.volume_ton,
    jarakKm: r.jarak_km,
    jamTempuh: r.jam_tempuh,
    biaya: r.biaya,
    ...(r.perkiraan ? { perkiraan: true } : {}),
  };
}

export function toKandidat(r: KandidatResponse): KandidatColdStorage {
  return {
    id: r.id,
    lokasi: r.lokasi,
    skor: r.skor,
    alasan: r.alasan,
    rencana: r.status === "RENCANA",
  };
}

/** `GET /v1/spasial/neraca`: neraca pasokan satu komoditas di satu wilayah. */
export interface NeracaResponse {
  komoditas_kode: string;
  komoditas_nama: string;
  kabupaten_kode: string;
  /** Nama resmi, mis. "KOTA BANDA ACEH". */
  wilayah: string;
  periode: string;
  surplus_defisit_ton: number;
  /** null pada perkiraan: neraca itu tidak memuat perubahan harga. */
  delta_harga_pct: number | null;
  /** DEMO = data contoh; PERKIRAAN = produksi BPS dikurangi konsumsi rumah tangga; selain itu data resmi. */
  sumber: string;
  /** Hanya pada PERKIRAAN: rata-rata ton per bulan beserta tahun datanya. */
  produksi_ton?: number;
  konsumsi_ton?: number;
  tahun_produksi?: number;
  tahun_konsumsi?: number;
}

export type StatusNeraca = "surplus" | "defisit" | "seimbang";

export interface PerkiraanNeraca {
  produksiTon: number;
  konsumsiTon: number;
  tahunProduksi: number;
  tahunKonsumsi: number;
}

export interface NeracaWilayah {
  /** Kunci unik baris: komoditas + kabupaten. */
  id: string;
  komoditasKode: string;
  komoditas: string;
  kabupatenKode: string;
  wilayah: string;
  periode: string;
  /** Positif = surplus, negatif = defisit. */
  surplusDefisitTon: number;
  deltaHargaPct: number | null;
  sumber: string;
  demo: boolean;
  /** Terisi bila angkanya perkiraan, bukan neraca resmi. */
  perkiraan?: PerkiraanNeraca;
  status: StatusNeraca;
}

export function statusNeraca(ton: number): StatusNeraca {
  return ton > 0 ? "surplus" : ton < 0 ? "defisit" : "seimbang";
}

export function toNeraca(r: NeracaResponse): NeracaWilayah {
  return {
    id: `${r.komoditas_kode}-${r.kabupaten_kode}`,
    komoditasKode: r.komoditas_kode,
    komoditas: r.komoditas_nama,
    kabupatenKode: r.kabupaten_kode,
    wilayah: formatWilayah(r.wilayah),
    periode: r.periode,
    surplusDefisitTon: r.surplus_defisit_ton,
    deltaHargaPct: r.delta_harga_pct,
    sumber: r.sumber,
    demo: r.sumber === "DEMO",
    status: statusNeraca(r.surplus_defisit_ton),
    ...(r.sumber === "PERKIRAAN"
      ? {
          perkiraan: {
            produksiTon: r.produksi_ton ?? 0,
            konsumsiTon: r.konsumsi_ton ?? 0,
            tahunProduksi: r.tahun_produksi ?? 0,
            tahunKonsumsi: r.tahun_konsumsi ?? 0,
          },
        }
      : {}),
  };
}

/** Query neraca; komoditas/periode kosong dibuang (server memakai periode terbaru dan semua komoditas). */
export function toNeracaQuery(
  komoditasKode?: string,
  periode?: string,
): string {
  const q = new URLSearchParams();
  if (komoditasKode) q.set("komoditas", komoditasKode);
  if (periode) q.set("periode", periode);
  const s = q.toString();
  return s ? `?${s}` : "";
}

export interface RingkasanNeraca {
  surplusTon: number;
  defisitTon: number;
  jumlahSurplus: number;
  jumlahDefisit: number;
}

/** Total surplus dan defisit (ton, defisit sebagai angka positif) untuk satu tampilan neraca. */
export function ringkasNeraca(items: NeracaWilayah[]): RingkasanNeraca {
  const r: RingkasanNeraca = {
    surplusTon: 0,
    defisitTon: 0,
    jumlahSurplus: 0,
    jumlahDefisit: 0,
  };
  for (const n of items) {
    if (n.surplusDefisitTon > 0) {
      r.surplusTon += n.surplusDefisitTon;
      r.jumlahSurplus++;
    } else if (n.surplusDefisitTon < 0) {
      r.defisitTon += -n.surplusDefisitTon;
      r.jumlahDefisit++;
    }
  }
  return r;
}

/** `GET /v1/spasial/lokasi`: wilayah untuk satu titik. */
export interface LokasiResponse {
  kode: string;
  nama: string;
  di_dalam: boolean;
  jarak_pusat_km: number;
}

export interface LokasiWilayah {
  kode: string;
  nama: string;
  /** Titik berada di dalam poligon wilayah (poligon terdaftar). */
  diDalam: boolean;
  jarakPusatKm: number;
}

export function toLokasi(r: LokasiResponse): LokasiWilayah {
  return {
    kode: r.kode,
    nama: formatWilayah(r.nama),
    diDalam: r.di_dalam,
    jarakPusatKm: r.jarak_pusat_km,
  };
}

export function toLokasiQuery(lat: number, lng: number): string {
  return `?${new URLSearchParams({ lat: String(lat), lng: String(lng) }).toString()}`;
}

/** Keterangan posisi titik terhadap wilayah hasil pencarian. */
export function keteranganLokasi(l: LokasiWilayah): string {
  const km = l.jarakPusatKm.toLocaleString("id-ID", {
    maximumFractionDigits: 1,
    minimumFractionDigits: 1,
  });
  return l.diDalam
    ? `di dalam batas wilayah, ${km} km dari pusat`
    : `terdekat, ${km} km dari pusat`;
}

/** Pesan galat geolokasi peramban (GeolocationPositionError.code). */
export function pesanGalatGeolokasi(code: number): string {
  switch (code) {
    case 1:
      return "Izin lokasi ditolak. Izinkan akses lokasi di pengaturan peramban, lalu coba lagi.";
    case 2:
      return "Posisi perangkat tidak dapat ditentukan. Periksa sambungan atau GPS Anda.";
    case 3:
      return "Penentuan posisi melewati batas waktu. Coba lagi.";
    default:
      return "Gagal menentukan lokasi Anda.";
  }
}

/** `GET /v1/spasial/optimasi-rute`: ringkasan satu rencana optimasi yang tersimpan. */
export interface RiwayatOptimasiResponse {
  /** ID BIGINT rencana (string desimal). */
  id: string;
  /** Kode tampilan (OPT-000042, atau ID lama pada data migrasi). */
  kode?: string | null;
  komoditas_kode: string;
  komoditas_nama: string;
  periode: string;
  total_volume_ton: number;
  total_biaya: number;
  belum_terpenuhi_ton: number;
  /** Nama pembuat; null bila akunnya sudah dihapus. */
  dibuat_oleh: string | null;
  dibuat_pada: string;
  /** Terisi bila neracanya bukan data resmi. */
  sumber?: "DEMO" | "PERKIRAAN" | null;
}

export interface RiwayatOptimasi {
  id: string;
  kode: string | null;
  komoditasKode: string;
  komoditas: string;
  periode: string;
  totalVolumeTon: number;
  totalBiaya: number;
  belumTerpenuhiTon: number;
  dibuatOleh: string | null;
  dibuatPada: string;
  perkiraan?: boolean;
}

export function toRiwayatOptimasi(r: RiwayatOptimasiResponse): RiwayatOptimasi {
  return {
    id: r.id,
    kode: r.kode ?? null,
    komoditasKode: r.komoditas_kode,
    komoditas: r.komoditas_nama,
    periode: r.periode,
    totalVolumeTon: r.total_volume_ton,
    totalBiaya: r.total_biaya,
    belumTerpenuhiTon: r.belum_terpenuhi_ton,
    dibuatOleh: r.dibuat_oleh,
    dibuatPada: r.dibuat_pada,
    ...(r.sumber === "PERKIRAAN" ? { perkiraan: true } : {}),
  };
}
