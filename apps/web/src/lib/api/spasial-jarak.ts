import { MODE_MOCK, apiFetch, mockDelay } from "./client";
import {
  estimasiJalanKm,
  estimasiMenitTempuh,
  haversineKm,
  risikoFoodLossDariMenit,
} from "@/lib/peta/aceh";

export type JenisTitikDesa = "PERTANIAN" | "PERKAMPUNGAN";

export interface TitikDesa {
  id: string;
  kode: string;
  jenis: JenisTitikDesa;
  nama: string;
  kabupaten_kode: string;
  kabupaten_nama: string;
  kecamatan_kode?: string | null;
  komoditas_utama: string;
  luas_ha?: number | null;
  estimasi_panen_ton?: number | null;
  populasi?: number | null;
  lat: number;
  lng: number;
}

export interface FasilitasTerdekat {
  jenis?: "PASAR" | "COLD_STORAGE";
  kode: string;
  nama: string;
  kabupaten_kode: string;
  kabupaten_nama?: string;
  lat: number;
  lng: number;
  jarak_lurus_km: number;
  jarak_jalan_km: number;
  estimasi_menit_tempuh?: number;
  menit_tempuh?: number;
  kapasitas_ton?: number | null;
  status?: string | null;
}

export type JenisGangguanJalan =
  | "LONGSOR"
  | "BANJIR"
  | "JEMBATAN_PUTUS"
  | "JALAN_RUSAK"
  | "PENUTUPAN";

export type TingkatGangguanJalan = "TUTUP_TOTAL" | "TERHAMBAT";

export interface GangguanJalanItem {
  id: string;
  kode: string;
  judul: string;
  jenis: JenisGangguanJalan;
  tingkat: TingkatGangguanJalan;
  kabupaten_kode?: string | null;
  kabupaten_nama?: string | null;
  ruas_jalan: string;
  lat: number;
  lng: number;
  radius_m: number;
  keterangan: string;
  aktif: boolean;
  mulai?: string | null;
  perkiraan_selesai?: string | null;
}

export interface CreateGangguanInput {
  judul: string;
  jenis: JenisGangguanJalan;
  tingkat: TingkatGangguanJalan;
  ruas_jalan?: string;
  lat: number;
  lng: number;
  radius_m?: number;
  keterangan?: string;
}

export interface UpdateGangguanInput {
  judul?: string;
  jenis?: JenisGangguanJalan;
  tingkat?: TingkatGangguanJalan;
  ruas_jalan?: string;
  radius_m?: number;
  keterangan?: string;
  aktif?: boolean;
}

export interface GeoJSONLineString {
  type: "LineString";
  coordinates: [number, number][];
}

export interface OpsiRuteJalan {
  tipe:
    | "Jalur Utama"
    | "Jalur Pengalihan"
    | "Jalur Alternatif"
    | "Jalur Terdampak";
  ringkasan_jalan: string;
  jarak_km: number;
  durasi_menit: number;
  risiko_food_loss: "RENDAH" | "SEDANG" | "TINGGI";
  snap_asal_m?: number;
  snap_tujuan_m?: number;
  terdampak_gangguan: boolean;
  selisih_km?: number;
  selisih_menit?: number;
  /** Gangguan yang mengenai jalur ini. */
  alasan?: string;
  geometry: GeoJSONLineString;
}

/** Data lintas kapal pada satu ruas laut. */
export interface PenyeberanganRute {
  kode: string;
  nama_kapal: string;
  jenis_kapal: "RORO" | "KMP" | "PERINTIS";
  waktu_tunggu_menit: number;
  waktu_bongkar_muat_menit: number;
  /** Keberangkatan per arah per hari; di bawah 1 berarti beberapa kali seminggu. */
  frekuensi_harian: number;
  /** Rata-rata jeda antarkeberangkatan; tidak termasuk dalam waktu tempuh. */
  jeda_jadwal_jam: number;
  /** Nama kolom yang berupa perkiraan, bukan angka terbitan resmi. */
  kolom_estimasi: string[];
  /** URL sumber data. */
  sumber: string;
  keterangan: string;
}

/** Satu ruas perjalanan, urut dari asal ke tujuan. */
export interface SegmenRute {
  urutan: number;
  moda: "DARAT" | "LAUT";
  dari: string;
  ke: string;
  jarak_km: number;
  durasi_menit: number;
  /** VALHALLA_OSM, ESTIMASI_HAVERSINE, atau DATA_PENYEBERANGAN. */
  sumber: string;
  ringkasan: string;
  dialihkan: boolean;
  /** Ruas tertutup dan tidak punya jalan lain. */
  terblokir: boolean;
  penyeberangan?: PenyeberanganRute;
  geometry: GeoJSONLineString;
}

export interface RincianWaktu {
  darat_asal_menit: number;
  tunggu_menit: number;
  layar_menit: number;
  bongkar_muat_menit: number;
  /** Darat di antara dua pelayaran. */
  darat_antara_menit: number;
  darat_tujuan_menit: number;
  total_menit: number;
}

export type StatusAlternatif =
  | "TIDAK_PERLU"
  | "TERSEDIA"
  | "TIDAK_ADA"
  | "GAGAL_DIHITUNG";

export type StatusMesinRute =
  | "TERHUBUNG"
  | "TIDAK_AKTIF"
  | "TIDAK_MERESPONS"
  | "TANPA_RUTE";

/** `GET /v1/spasial/jarak`; server mengirim null untuk nilai yang tidak ada. */
export interface JarakSpasialResult {
  asal_kode?: string | null;
  asal_nama?: string | null;
  tujuan_kode?: string | null;
  tujuan_nama?: string | null;
  asal_lat: number;
  asal_lng: number;
  tujuan_lat?: number | null;
  tujuan_lng?: number | null;
  faktor_jalan: number;
  jarak_lurus_km?: number | null;
  jarak_jalan_km?: number | null;
  jam_tempuh?: number | null;
  estimasi_menit_tempuh?: number | null;
  menit_tempuh?: number | null;
  risiko_food_loss?: "RENDAH" | "SEDANG" | "TINGGI" | null;
  /** MULTIMODA: beda pulau, sebagian perjalanan memakai kapal. */
  moda?: "DARAT" | "MULTIMODA" | null;
  sumber_rute?: string | null;
  status_mesin?: StatusMesinRute | null;
  /** Kalimat tentang asal angka, terutama bila hanya perkiraan. */
  keterangan_sumber?: string | null;
  profil_kendaraan?: string | null;
  jalur_utama_diblokir?: boolean;
  /** Jalur yang dapat dipakai, terbaik dulu; kosong bila jalur utama tertutup tanpa pengganti. */
  rute?: OpsiRuteJalan[];
  /** Jalur tercepat bila semua jalan terbuka. */
  rute_utama?: OpsiRuteJalan | null;
  rute_diblokir?: OpsiRuteJalan | null;
  rute_terdampak?: OpsiRuteJalan | null;
  rute_alternatif?: OpsiRuteJalan | null;
  status_alternatif?: StatusAlternatif | null;
  pesan_alternatif?: string | null;
  alasan_dampak?: string | null;
  delta_km?: number | null;
  delta_menit?: number | null;
  gangguan_terkait?: GangguanJalanItem[];
  /** Ruas jalur terbaik (`rute[0]`). */
  segmen?: SegmenRute[];
  rincian_waktu?: RincianWaktu | null;
  pasar_terdekat: FasilitasTerdekat[];
  cold_storage_terdekat: FasilitasTerdekat[];
}

export const MOCK_TITIK_DESA: TitikDesa[] = [
  {
    id: "stn-1106-01",
    kode: "STN-1106-01",
    jenis: "PERTANIAN",
    nama: "Sentra Hortikultura Pegasing",
    kabupaten_kode: "1106",
    kabupaten_nama: "Kab. Aceh Tengah",
    komoditas_utama: "Cabai merah keriting & Tomat",
    luas_ha: 420.5,
    estimasi_panen_ton: 680,
    lat: 4.5975,
    lng: 96.8142,
  },
  {
    id: "stn-1117-01",
    kode: "STN-1117-01",
    jenis: "PERTANIAN",
    nama: "Sentra Sayuran Bukit Redelong",
    kabupaten_kode: "1117",
    kabupaten_nama: "Kab. Bener Meriah",
    komoditas_utama: "Cabai merah & Bawang merah",
    luas_ha: 365,
    estimasi_panen_ton: 540,
    lat: 4.7495,
    lng: 96.885,
  },
  {
    id: "stn-1109-01",
    kode: "STN-1109-01",
    jenis: "PERTANIAN",
    nama: "Sentra Cabai & Padi Indrajaya",
    kabupaten_kode: "1109",
    kabupaten_nama: "Kab. Pidie",
    komoditas_utama: "Beras medium & Cabai rawit",
    luas_ha: 890,
    estimasi_panen_ton: 1450,
    lat: 5.3312,
    lng: 95.9218,
  },
  {
    id: "stn-1108-01",
    kode: "STN-1108-01",
    jenis: "PERTANIAN",
    nama: "Sentra Padi Seulimeum",
    kabupaten_kode: "1108",
    kabupaten_nama: "Kab. Aceh Besar",
    komoditas_utama: "Beras premium & Bawang merah",
    luas_ha: 760,
    estimasi_panen_ton: 1180,
    lat: 5.4428,
    lng: 95.5914,
  },
  {
    id: "kmp-1171-01",
    kode: "KMP-1171-01",
    jenis: "PERKAMPUNGAN",
    nama: "Gampong Lambaro Skep",
    kabupaten_kode: "1171",
    kabupaten_nama: "Kota Banda Aceh",
    komoditas_utama: "Konsumsi Rumah Tangga",
    populasi: 6420,
    lat: 5.5681,
    lng: 95.3372,
  },
  {
    id: "kmp-1106-01",
    kode: "KMP-1106-01",
    jenis: "PERKAMPUNGAN",
    nama: "Kampung Asir-Asir Lut Tawar",
    kabupaten_kode: "1106",
    kabupaten_nama: "Kab. Aceh Tengah",
    komoditas_utama: "Petani Hortikultura",
    populasi: 3920,
    lat: 4.6215,
    lng: 96.854,
  },
];

export async function listTitikDesa(
  jenis?: JenisTitikDesa,
  kabupatenKode?: string,
): Promise<TitikDesa[]> {
  if (MODE_MOCK) {
    return mockDelay(
      MOCK_TITIK_DESA.filter(
        (x) =>
          (!jenis || x.jenis === jenis) &&
          (!kabupatenKode || x.kabupaten_kode === kabupatenKode),
      ),
      100,
      180,
    );
  }
  const q = new URLSearchParams();
  if (jenis) q.set("jenis", jenis);
  if (kabupatenKode) q.set("kabupaten_kode", kabupatenKode);
  const qs = q.toString();
  return apiFetch<TitikDesa[]>(`/v1/spasial/titik-desa${qs ? `?${qs}` : ""}`);
}

let MOCK_GANGGUAN_STORE: GangguanJalanItem[] = [
  {
    id: "mock-ggj-1",
    kode: "GGJ-LONG-01",
    judul: "Longsor Ruas Takengon – Bireuen",
    jenis: "LONGSOR",
    tingkat: "TUTUP_TOTAL",
    kabupaten_kode: "1104",
    kabupaten_nama: "Aceh Tengah",
    ruas_jalan: "Jl. Bireuen – Takengon KM 42",
    lat: 4.918,
    lng: 96.762,
    radius_m: 600,
    keterangan: "Material tebing menutup badan jalan; dialihkan ke Lintas Tengah-Barat.",
    aktif: false,
  },
];

function buatJejakMock(
  lat1: number,
  lng1: number,
  lat2: number,
  lng2: number,
  offsetLat: number,
  offsetLng: number,
): [number, number][] {
  const m1Lat = lat1 + (lat2 - lat1) * 0.35 + offsetLat;
  const m1Lng = lng1 + (lng2 - lng1) * 0.35 + offsetLng;
  const m2Lat = lat1 + (lat2 - lat1) * 0.68 + offsetLat * 0.65;
  const m2Lng = lng1 + (lng2 - lng1) * 0.68 + offsetLng * 0.65;
  return [
    [lng1, lat1],
    [m1Lng, m1Lat],
    [m2Lng, m2Lat],
    [lng2, lat2],
  ];
}

function titikDekatSegmenMock(
  pLat: number,
  pLng: number,
  coords: [number, number][],
): number {
  let minKm = Infinity;
  for (let i = 0; i < coords.length - 1; i++) {
    const [aLng, aLat] = coords[i];
    const [bLng, bLat] = coords[i + 1];
    const d1 = haversineKm(pLat, pLng, aLat, aLng);
    const d2 = haversineKm(pLat, pLng, bLat, bLng);
    const dm = haversineKm(pLat, pLng, (aLat + bLat) / 2, (aLng + bLng) / 2);
    minKm = Math.min(minKm, d1, d2, dm);
  }
  return minKm * 1000;
}

type TitikMock = { lat: number; lng: number };

/** Lintas kapal untuk mode simulasi; angkanya sama dengan tabel `rute_penyeberangan`. */
const MOCK_LINTAS = [
  {
    pulau: (t: TitikMock) => t.lat > 5.77 && t.lng > 95.15,
    kode: "ULEE-LHEUE--BALOHAN",
    daratan: { nama: "Pelabuhan Ulee Lheue, Banda Aceh", lat: 5.5648, lng: 95.2945 },
    seberang: { nama: "Pelabuhan Balohan, Sabang", lat: 5.82646, lng: 95.34741 },
    km: 33.3,
    layar: 120,
    frekuensi: 4,
    kapal: "KMP BRR, KMP Aceh Hebat 2",
    jenis: "RORO" as const,
  },
  {
    pulau: (t: TitikMock) => t.lat < 2.95 && t.lng < 96.6,
    kode: "LABUHAN-HAJI--SINABANG",
    daratan: { nama: "Pelabuhan Labuhan Haji, Aceh Selatan", lat: 3.54608, lng: 96.99909 },
    seberang: { nama: "Pelabuhan Kolok, Sinabang", lat: 2.45605, lng: 96.4029 },
    km: 148.2,
    layar: 540,
    frekuensi: 0.14,
    kapal: "KMP Teluk Sinabang",
    jenis: "KMP" as const,
  },
];

const bulat1 = (v: number) => Math.round(v * 10) / 10;

function ruasDaratMock(
  a: TitikMock & { nama: string },
  b: TitikMock & { nama: string },
  faktor: number,
  geser: number,
): Omit<SegmenRute, "urutan"> {
  const dLat = b.lat - a.lat;
  const dLng = b.lng - a.lng;
  const km = estimasiJalanKm(haversineKm(a.lat, a.lng, b.lat, b.lng), faktor);
  return {
    moda: "DARAT",
    dari: a.nama,
    ke: b.nama,
    jarak_km: km,
    durasi_menit: estimasiMenitTempuh(km),
    sumber: "SIMULASI_JARINGAN_JALAN",
    ringkasan: "Jalan Lintas Utama Aceh",
    dialihkan: false,
    terblokir: false,
    geometry: {
      type: "LineString",
      coordinates: buatJejakMock(a.lat, a.lng, b.lat, b.lng, -dLng * geser, dLat * geser),
    },
  };
}

/** Perjalanan simulasi dari satu titik ke titik lain, lewat kapal bila berbeda pulau. */
function segmenMock(asal: TitikMock, tujuan: TitikMock, faktor: number): SegmenRute[] {
  const dari = MOCK_LINTAS.find((l) => l.pulau(asal));
  const ke = MOCK_LINTAS.find((l) => l.pulau(tujuan));
  const lintas = dari === ke ? [] : [dari && { l: dari, pulang: true }, ke && { l: ke, pulang: false }];
  const hasil: Omit<SegmenRute, "urutan">[] = [];
  let posisi = { nama: "Titik asal", ...asal };
  for (const x of lintas) {
    if (!x) continue;
    const { l, pulang } = x;
    const [naik, turun] = pulang ? [l.seberang, l.daratan] : [l.daratan, l.seberang];
    hasil.push(ruasDaratMock(posisi, naik, faktor, 0.08), {
      moda: "LAUT",
      dari: naik.nama,
      ke: turun.nama,
      jarak_km: l.km,
      durasi_menit: l.layar,
      sumber: "DATA_PENYEBERANGAN",
      ringkasan: l.kapal,
      dialihkan: false,
      terblokir: false,
      penyeberangan: {
        kode: l.kode,
        nama_kapal: l.kapal,
        jenis_kapal: l.jenis,
        waktu_tunggu_menit: 60,
        waktu_bongkar_muat_menit: 60,
        frekuensi_harian: l.frekuensi,
        jeda_jadwal_jam: bulat1(24 / l.frekuensi),
        kolom_estimasi: ["waktu_tunggu_pelabuhan_menit", "waktu_bongkar_muat_menit"],
        sumber: "https://jdih.acehprov.go.id/dih/view/44da31d2-e367-4ce1-a457-9919809ad04d",
        keterangan: "Waktu tunggu dan bongkar muat adalah asumsi perencanaan.",
      },
      geometry: {
        type: "LineString",
        coordinates: [
          [naik.lng, naik.lat],
          [turun.lng, turun.lat],
        ],
      },
    });
    posisi = turun;
  }
  hasil.push(ruasDaratMock(posisi, { nama: "Titik tujuan", ...tujuan }, faktor, 0.08));
  return hasil.map((s, i) => ({ ...s, urutan: i + 1 }));
}

function rincianMock(segmen: SegmenRute[]): RincianWaktu {
  const darat = segmen.filter((s) => s.moda === "DARAT").map((s) => s.durasi_menit);
  const laut = segmen.filter((s) => s.moda === "LAUT");
  const jumlah = (v: number[]) => v.reduce((a, b) => a + b, 0);
  const r = {
    darat_asal_menit: darat[0] ?? 0,
    tunggu_menit: laut.length * 60,
    layar_menit: jumlah(laut.map((s) => s.durasi_menit)),
    bongkar_muat_menit: laut.length * 60,
    darat_antara_menit: jumlah(darat.slice(1, -1)),
    darat_tujuan_menit: darat.length > 1 ? darat[darat.length - 1] : 0,
  };
  return { ...r, total_menit: jumlah(Object.values(r)) };
}

/** Rute simulasi: jalur utama dan alternatif, atau pengalihan bila gangguan aktif menutup jalur utama. */
function hitungJarakMock(
  asal: TitikMock,
  tujuan: TitikMock,
  faktor: number,
): Partial<JarakSpasialResult> {
  const segmen = segmenMock(asal, tujuan, faktor);
  const multimoda = segmen.length > 1;
  const rincian = rincianMock(segmen);
  const opsi = (
    tipe: OpsiRuteJalan["tipe"],
    ruas: SegmenRute[],
    menit: number,
    ringkasan: string,
  ): OpsiRuteJalan => ({
    tipe,
    ringkasan_jalan: ringkasan,
    jarak_km: bulat1(ruas.reduce((a, s) => a + s.jarak_km, 0)),
    durasi_menit: menit,
    risiko_food_loss: risikoFoodLossDariMenit(menit),
    terdampak_gangguan: false,
    geometry: {
      type: "LineString",
      coordinates: ruas.flatMap((s) => s.geometry.coordinates),
    },
  });

  const utama = opsi(
    "Jalur Utama",
    segmen,
    rincian.total_menit,
    multimoda ? "Darat dan kapal penyeberangan" : "Jalan Lintas Utama Aceh",
  );
  const kena = MOCK_GANGGUAN_STORE.filter(
    (g) =>
      g.aktif &&
      segmen.some(
        (s) =>
          s.moda === "DARAT" &&
          titikDekatSegmenMock(g.lat, g.lng, s.geometry.coordinates) <= Math.max(g.radius_m, 1500),
      ),
  );
  const diblokir = kena.some((g) => g.tingkat === "TUTUP_TOTAL");
  const alasan = kena.length
    ? kena.map((g) => `${g.judul}${g.ruas_jalan ? ` di ${g.ruas_jalan}` : ""}`).join("; ")
    : null;

  // Jalan lain dibuat dengan membelokkan ruas darat ke sisi sebaliknya dan memanjangkannya.
  const ruasLain = segmen.map((s) => {
    if (s.moda === "LAUT") return s;
    const [a, b] = [s.geometry.coordinates[0], s.geometry.coordinates[3]];
    const km = bulat1(s.jarak_km * 1.16);
    const dLat = b[1] - a[1];
    const dLng = b[0] - a[0];
    return {
      ...s,
      jarak_km: km,
      durasi_menit: Math.max(s.durasi_menit + 8, Math.round(s.durasi_menit * 1.18)),
      ringkasan: "Koridor Penghubung Kabupaten",
      dialihkan: diblokir,
      geometry: {
        type: "LineString" as const,
        coordinates: buatJejakMock(a[1], a[0], b[1], b[0], dLng * 0.18, -dLat * 0.18),
      },
    };
  });
  const rincianLain = rincianMock(ruasLain);
  const lain = opsi(
    diblokir ? "Jalur Pengalihan" : "Jalur Alternatif",
    ruasLain,
    rincianLain.total_menit,
    "Koridor Penghubung Kabupaten",
  );
  lain.selisih_km = bulat1(lain.jarak_km - utama.jarak_km);
  lain.selisih_menit = lain.durasi_menit - utama.durasi_menit;
  if (alasan) {
    utama.alasan = alasan;
    utama.terdampak_gangguan = true;
  }

  const terdampak: OpsiRuteJalan | null = diblokir ? { ...utama, tipe: "Jalur Terdampak" } : null;
  const rute = diblokir ? [lain] : multimoda ? [utama] : [utama, lain];
  return {
    jarak_jalan_km: rute[0].jarak_km,
    jam_tempuh: bulat1(rute[0].durasi_menit / 60),
    estimasi_menit_tempuh: rute[0].durasi_menit,
    menit_tempuh: rute[0].durasi_menit,
    risiko_food_loss: rute[0].risiko_food_loss,
    moda: multimoda ? "MULTIMODA" : "DARAT",
    jalur_utama_diblokir: diblokir,
    rute,
    rute_utama: utama,
    rute_diblokir: terdampak,
    rute_terdampak: terdampak,
    rute_alternatif: diblokir ? lain : null,
    status_alternatif: diblokir ? "TERSEDIA" : "TIDAK_PERLU",
    alasan_dampak: alasan,
    delta_km: diblokir ? lain.selisih_km : null,
    delta_menit: diblokir ? lain.selisih_menit : null,
    gangguan_terkait: kena,
    segmen: diblokir ? ruasLain : segmen,
    rincian_waktu: diblokir ? rincianLain : rincian,
  };
}

export async function hitungJarakSpasial(params: {
  asalKode?: string;
  tujuanKode?: string;
  asalLat: number;
  asalLng: number;
  tujuanLat?: number;
  tujuanLng?: number;
  faktorJalan?: number;
  profil?: "truck" | "auto";
}): Promise<JarakSpasialResult> {
  const faktor = params.faktorJalan ?? 1.28;
  const profil = params.profil ?? "truck";
  if (MODE_MOCK) {
    const { asalLat, asalLng, tujuanLat, tujuanLng } = params;
    const adaTujuan = typeof tujuanLat === "number" && typeof tujuanLng === "number";
    return mockDelay(
      {
        asal_kode: params.asalKode,
        tujuan_kode: params.tujuanKode,
        asal_lat: asalLat,
        asal_lng: asalLng,
        tujuan_lat: tujuanLat,
        tujuan_lng: tujuanLng,
        faktor_jalan: faktor,
        jarak_lurus_km: adaTujuan
          ? bulat1(haversineKm(asalLat, asalLng, tujuanLat, tujuanLng))
          : null,
        sumber_rute: "SIMULASI_JARINGAN_JALAN",
        status_mesin: "TIDAK_AKTIF",
        keterangan_sumber: "Data simulasi untuk mode tanpa server; bukan jalan sebenarnya.",
        profil_kendaraan: profil,
        pasar_terdekat: [],
        cold_storage_terdekat: [],
        ...(adaTujuan
          ? hitungJarakMock(
              { lat: asalLat, lng: asalLng },
              { lat: tujuanLat, lng: tujuanLng },
              faktor,
            )
          : {}),
      },
      60,
      140,
    );
  }
  const q = new URLSearchParams({
    asal_lat: String(params.asalLat),
    asal_lng: String(params.asalLng),
    faktor_jalan: String(faktor),
    profil,
  });
  if (params.asalKode) q.set("asal_kode", params.asalKode);
  if (params.tujuanKode) q.set("tujuan_kode", params.tujuanKode);
  if (typeof params.tujuanLat === "number" && typeof params.tujuanLng === "number") {
    q.set("tujuan_lat", String(params.tujuanLat));
    q.set("tujuan_lng", String(params.tujuanLng));
  }
  return apiFetch<JarakSpasialResult>(`/v1/spasial/jarak?${q.toString()}`);
}

export async function listGangguanJalan(
  aktif?: boolean,
): Promise<GangguanJalanItem[]> {
  if (MODE_MOCK) {
    const filtered =
      aktif === undefined
        ? MOCK_GANGGUAN_STORE
        : MOCK_GANGGUAN_STORE.filter((g) => g.aktif === aktif);
    return mockDelay([...filtered], 40, 90);
  }
  const qs = aktif === undefined ? "" : `?aktif=${String(aktif)}`;
  return apiFetch<GangguanJalanItem[]>(`/v1/spasial/gangguan-jalan${qs}`);
}

export async function createGangguanJalan(
  payload: CreateGangguanInput,
): Promise<{ id: string; kode: string }> {
  if (MODE_MOCK) {
    const item: GangguanJalanItem = {
      id: `mock-ggj-${Date.now()}`,
      kode: `GGJ-${Math.floor(1000 + Math.random() * 9000)}`,
      judul: payload.judul,
      jenis: payload.jenis,
      tingkat: payload.tingkat,
      ruas_jalan: payload.ruas_jalan ?? "",
      lat: payload.lat,
      lng: payload.lng,
      radius_m: payload.radius_m ?? 450,
      keterangan: payload.keterangan ?? "",
      aktif: true,
    };
    MOCK_GANGGUAN_STORE = [item, ...MOCK_GANGGUAN_STORE];
    return mockDelay({ id: item.id, kode: item.kode }, 50, 100);
  }
  return apiFetch<{ id: string; kode: string }>("/v1/spasial/gangguan-jalan", {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

export async function updateGangguanJalan(
  id: string,
  payload: UpdateGangguanInput,
): Promise<{ id: string; updated: boolean }> {
  if (MODE_MOCK) {
    MOCK_GANGGUAN_STORE = MOCK_GANGGUAN_STORE.map((g) =>
      g.id === id ? { ...g, ...payload } : g,
    );
    return mockDelay({ id, updated: true }, 40, 80);
  }
  return apiFetch<{ id: string; updated: boolean }>(
    `/v1/spasial/gangguan-jalan/${encodeURIComponent(id)}`,
    {
      method: "PATCH",
      body: JSON.stringify(payload),
    },
  );
}

export async function deleteGangguanJalan(
  id: string,
): Promise<{ id: string; deleted: boolean }> {
  if (MODE_MOCK) {
    MOCK_GANGGUAN_STORE = MOCK_GANGGUAN_STORE.filter((g) => g.id !== id);
    return mockDelay({ id, deleted: true }, 40, 80);
  }
  return apiFetch<{ id: string; deleted: boolean }>(
    `/v1/spasial/gangguan-jalan/${encodeURIComponent(id)}`,
    {
      method: "DELETE",
    },
  );
}
