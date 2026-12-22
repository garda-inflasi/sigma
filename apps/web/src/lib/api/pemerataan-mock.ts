/**
 * Data CONTOH (mode mock, tanpa backend) untuk analisis tetangga & pemerataan inflasi 23 kab/kota Aceh.
 * Angka di sini disusun tangan agar realistis untuk demo antarmuka; BUKAN angka resmi BPS/BI dan tidak boleh dikutip.
 * Bentuknya mengikuti respons API (snake_case) sehingga melewati mapper yang sama dengan data sungguhan.
 */

import { KABUPATEN, KOMODITAS } from "@/lib/data/reference";
import { haversineKm } from "@/lib/peta/aceh";
import type { TambahanEksekutifResponse } from "./eksekutif";
import type {
  AliranResponse,
  PaketResponse,
  PemerataanResponse,
  SimulasiPemerataanBody,
  WilayahPemerataanResponse,
} from "./pemerataan";

type Neraca = "SURPLUS" | "SEIMBANG" | "DEFISIT";
type Kategori =
  "EPICENTER" | "TERDAMPAK_RAMBATAN" | "PENYANGGA_SURPLUS" | "NETRAL";

interface BarisMock {
  mtm: number;
  yoy: number | null;
  neraca: Neraca;
  ton: number;
  kategori: Kategori;
  skor: number;
  resmi: boolean;
  pemicu: string[];
  penyebab: [kelompok: string, ringkasan: string, bobot: number][];
  /** Penduduk (perkiraan SP2020) untuk bobot konsumsi kab → provinsi. */
  penduduk: number;
}

const PENDUDUK_ACEH = 5_274_871;
const PENDUDUK_NASIONAL = 270_203_917;
const TARIF_TON_KM = 4200;

/** Kondisi contoh per kab/kota. Kota IHK BPS di Aceh: Banda Aceh, Lhokseumawe, Meulaboh, Takengon. */
const BARIS: Record<string, BarisMock> = {
  "1101": {
    mtm: 1.42,
    yoy: null,
    neraca: "DEFISIT",
    ton: -85,
    kategori: "EPICENTER",
    skor: 86,
    resmi: false,
    pemicu: ["CBM-KRT", "BWM"],
    penduduk: 92_865,
    penyebab: [
      [
        "LOGISTIK",
        "Penyeberangan Singkil–Sinabang tertunda gelombang tinggi",
        0.46,
      ],
      ["CUACA", "Gelombang 2,5–4 m menurut prakiraan maritim", 0.31],
      ["NERACA", "Produksi cabai lokal hanya 40% kebutuhan", 0.23],
    ],
  },
  "1102": {
    mtm: 0.71,
    yoy: null,
    neraca: "DEFISIT",
    ton: -40,
    kategori: "TERDAMPAK_RAMBATAN",
    skor: 64,
    resmi: false,
    pemicu: ["CBM-KRT"],
    penduduk: 126_514,
    penyebab: [
      ["TETANGGA", "Rambatan harga dari Subulussalam dan Simeulue", 0.44],
      ["NERACA", "Defisit cabai 40 ton/bulan", 0.36],
      ["LOGISTIK", "Jalan Singkil–Rimo terhambat banjir", 0.2],
    ],
  },
  "1103": {
    mtm: 0.38,
    yoy: null,
    neraca: "SEIMBANG",
    ton: 5,
    kategori: "NETRAL",
    skor: 41,
    resmi: false,
    pemicu: ["IKN-TGK"],
    penduduk: 232_414,
    penyebab: [
      ["TREN", "Harga ikan tongkol naik pelan 7 hari", 0.55],
      ["CUACA", "Hujan lebat pesisir selatan", 0.45],
    ],
  },
  "1104": {
    mtm: 0.22,
    yoy: null,
    neraca: "SURPLUS",
    ton: 120,
    kategori: "PENYANGGA_SURPLUS",
    skor: 28,
    resmi: false,
    pemicu: [],
    penduduk: 220_860,
    penyebab: [
      ["NERACA", "Panen cabai Lawe Alas masuk pasar", 0.6],
      ["TREN", "Harga produsen turun 6%", 0.4],
    ],
  },
  "1105": {
    mtm: 0.31,
    yoy: null,
    neraca: "SURPLUS",
    ton: 210,
    kategori: "PENYANGGA_SURPLUS",
    skor: 33,
    resmi: false,
    pemicu: [],
    penduduk: 422_401,
    penyebab: [
      ["NERACA", "Surplus beras pascapanen rendeng", 0.7],
      ["TREN", "Harga beras stabil", 0.3],
    ],
  },
  "1106": {
    mtm: -0.18,
    yoy: 1.84,
    neraca: "SURPLUS",
    ton: 420,
    kategori: "PENYANGGA_SURPLUS",
    skor: 18,
    resmi: true,
    pemicu: [],
    penduduk: 215_860,
    penyebab: [
      ["NERACA", "Sentra cabai & kentang Gayo surplus 420 ton", 0.72],
      ["TREN", "Harga produsen cabai turun 9%", 0.28],
    ],
  },
  "1107": {
    mtm: 0.88,
    yoy: 2.91,
    neraca: "DEFISIT",
    ton: -95,
    kategori: "EPICENTER",
    skor: 74,
    resmi: true,
    pemicu: ["CBM-KRT", "IKN-TGK"],
    penduduk: 198_736,
    penyebab: [
      ["LOGISTIK", "Pasokan dari Takengon tersendat longsor Geumpang", 0.41],
      ["NERACA", "Defisit cabai 95 ton/bulan", 0.34],
      ["CUACA", "Gelombang tinggi menekan tangkapan tongkol", 0.25],
    ],
  },
  "1108": {
    mtm: 0.35,
    yoy: null,
    neraca: "SURPLUS",
    ton: 260,
    kategori: "PENYANGGA_SURPLUS",
    skor: 30,
    resmi: false,
    pemicu: [],
    penduduk: 405_535,
    penyebab: [
      ["NERACA", "Surplus beras Seulimeum–Indrapuri", 0.65],
      ["TETANGGA", "Ikut terdorong permintaan Banda Aceh", 0.35],
    ],
  },
  "1109": {
    mtm: 0.12,
    yoy: null,
    neraca: "SURPLUS",
    ton: 310,
    kategori: "PENYANGGA_SURPLUS",
    skor: 22,
    resmi: false,
    pemicu: [],
    penduduk: 435_275,
    penyebab: [
      ["NERACA", "Panen bawang merah & beras Pidie", 0.8],
      ["TREN", "Harga stabil 14 hari", 0.2],
    ],
  },
  "1110": {
    mtm: 0.41,
    yoy: null,
    neraca: "SEIMBANG",
    ton: 10,
    kategori: "NETRAL",
    skor: 38,
    resmi: false,
    pemicu: ["TLR"],
    penduduk: 436_418,
    penyebab: [
      ["TREN", "Harga telur ayam naik 3%", 0.6],
      ["KALENDER", "Permintaan kenduri meningkat", 0.4],
    ],
  },
  "1111": {
    mtm: 0.27,
    yoy: null,
    neraca: "SURPLUS",
    ton: 180,
    kategori: "PENYANGGA_SURPLUS",
    skor: 26,
    resmi: false,
    pemicu: [],
    penduduk: 602_793,
    penyebab: [
      ["NERACA", "Surplus beras Aceh Utara", 0.7],
      ["TREN", "Harga beras turun tipis", 0.3],
    ],
  },
  "1112": {
    mtm: 0.64,
    yoy: null,
    neraca: "DEFISIT",
    ton: -30,
    kategori: "TERDAMPAK_RAMBATAN",
    skor: 57,
    resmi: false,
    pemicu: ["CBM-KRT"],
    penduduk: 150_775,
    penyebab: [
      ["TETANGGA", "Rambatan dari Nagan Raya & Aceh Barat", 0.5],
      ["NERACA", "Defisit cabai 30 ton/bulan", 0.5],
    ],
  },
  "1113": {
    mtm: 0.95,
    yoy: null,
    neraca: "DEFISIT",
    ton: -55,
    kategori: "EPICENTER",
    skor: 78,
    resmi: false,
    pemicu: ["CBM-KRT", "BWM"],
    penduduk: 99_532,
    penyebab: [
      ["LOGISTIK", "Longsor ruas Blangkejeren–Kutacane menutup jalur", 0.52],
      ["CUACA", "Curah hujan 2× normal 10 hari", 0.28],
      ["NERACA", "Defisit cabai 55 ton/bulan", 0.2],
    ],
  },
  "1114": {
    mtm: 0.48,
    yoy: null,
    neraca: "SEIMBANG",
    ton: -5,
    kategori: "NETRAL",
    skor: 44,
    resmi: false,
    pemicu: ["BWM"],
    penduduk: 294_356,
    penyebab: [
      ["MAKRO", "Harga bawang dari Sumatera Utara naik", 0.6],
      ["TREN", "Kenaikan moderat 7 hari", 0.4],
    ],
  },
  "1115": {
    mtm: 0.69,
    yoy: null,
    neraca: "DEFISIT",
    ton: -25,
    kategori: "TERDAMPAK_RAMBATAN",
    skor: 60,
    resmi: false,
    pemicu: ["CBM-KRT"],
    penduduk: 168_392,
    penyebab: [
      ["TETANGGA", "Rambatan dari Aceh Barat (episentrum)", 0.55],
      ["NERACA", "Defisit cabai 25 ton/bulan", 0.45],
    ],
  },
  "1116": {
    mtm: 0.58,
    yoy: null,
    neraca: "DEFISIT",
    ton: -20,
    kategori: "TERDAMPAK_RAMBATAN",
    skor: 52,
    resmi: false,
    pemicu: ["BWM"],
    penduduk: 93_159,
    penyebab: [
      ["LOGISTIK", "Jalur Calang–Banda Aceh padat perbaikan", 0.5],
      ["NERACA", "Defisit bawang merah 20 ton/bulan", 0.5],
    ],
  },
  "1117": {
    mtm: -0.09,
    yoy: null,
    neraca: "SURPLUS",
    ton: 380,
    kategori: "PENYANGGA_SURPLUS",
    skor: 16,
    resmi: false,
    pemicu: [],
    penduduk: 161_342,
    penyebab: [
      ["NERACA", "Panen raya cabai Bener Meriah", 0.75],
      ["TREN", "Harga produsen turun 7%", 0.25],
    ],
  },
  "1118": {
    mtm: 0.33,
    yoy: null,
    neraca: "SEIMBANG",
    ton: 8,
    kategori: "NETRAL",
    skor: 35,
    resmi: false,
    pemicu: ["IKN-TGK"],
    penduduk: 158_397,
    penyebab: [
      ["TREN", "Harga ikan naik tipis", 0.6],
      ["CUACA", "Angin barat menahan nelayan", 0.4],
    ],
  },
  "1171": {
    mtm: 1.08,
    yoy: 3.24,
    neraca: "DEFISIT",
    ton: -150,
    kategori: "EPICENTER",
    skor: 88,
    resmi: true,
    pemicu: ["CBM-KRT", "BWM", "BRS-MED"],
    penduduk: 252_899,
    penyebab: [
      ["NERACA", "Defisit cabai 150 ton/bulan, bergantung pasokan Gayo", 0.42],
      ["LOGISTIK", "Kiriman Takengon–Banda Aceh tertunda longsor", 0.33],
      ["KALENDER", "Permintaan Maulid naik", 0.25],
    ],
  },
  "1172": {
    mtm: 1.21,
    yoy: null,
    neraca: "DEFISIT",
    ton: -35,
    kategori: "TERDAMPAK_RAMBATAN",
    skor: 80,
    resmi: false,
    pemicu: ["CBM-KRT", "BRS-MED"],
    penduduk: 41_197,
    penyebab: [
      ["LOGISTIK", "Kapal Ulee Lheue–Balohan terbatas cuaca", 0.5],
      ["TETANGGA", "Rambatan dari Banda Aceh", 0.5],
    ],
  },
  "1173": {
    mtm: 0.52,
    yoy: null,
    neraca: "DEFISIT",
    ton: -45,
    kategori: "TERDAMPAK_RAMBATAN",
    skor: 55,
    resmi: false,
    pemicu: ["BRS-MED"],
    penduduk: 185_971,
    penyebab: [
      ["NERACA", "Defisit beras 45 ton/bulan", 0.55],
      ["MAKRO", "Harga beras Medan naik", 0.45],
    ],
  },
  "1174": {
    mtm: 0.79,
    yoy: 2.66,
    neraca: "DEFISIT",
    ton: -70,
    kategori: "EPICENTER",
    skor: 70,
    resmi: true,
    pemicu: ["CBM-KRT", "BRS-MED"],
    penduduk: 188_713,
    penyebab: [
      ["NERACA", "Defisit cabai & beras 70 ton/bulan", 0.48],
      ["TREN", "Kenaikan beruntun 9 hari", 0.3],
      ["KALENDER", "Permintaan akhir tahun", 0.22],
    ],
  },
  "1175": {
    mtm: 0.47,
    yoy: null,
    neraca: "SEIMBANG",
    ton: -8,
    kategori: "NETRAL",
    skor: 46,
    resmi: false,
    pemicu: ["CBM-KRT"],
    penduduk: 90_751,
    penyebab: [
      ["TETANGGA", "Berbatasan dengan Aceh Singkil yang defisit", 0.6],
      ["TREN", "Harga cabai naik 4%", 0.4],
    ],
  },
};

/** Ketetanggaan contoh: darat dua arah, plus laut untuk Simeulue dan Sabang. */
const TEPI: [
  asal: string,
  tujuan: string,
  jenis: "DARAT" | "LAUT",
  jamLaut?: number,
][] = [
  ["1171", "1108", "DARAT"],
  ["1108", "1109", "DARAT"],
  ["1108", "1116", "DARAT"],
  ["1109", "1116", "DARAT"],
  ["1109", "1118", "DARAT"],
  ["1109", "1107", "DARAT"],
  ["1109", "1106", "DARAT"],
  ["1118", "1110", "DARAT"],
  ["1118", "1106", "DARAT"],
  ["1110", "1111", "DARAT"],
  ["1110", "1117", "DARAT"],
  ["1110", "1106", "DARAT"],
  ["1111", "1174", "DARAT"],
  ["1111", "1117", "DARAT"],
  ["1111", "1105", "DARAT"],
  ["1117", "1106", "DARAT"],
  ["1117", "1105", "DARAT"],
  ["1106", "1107", "DARAT"],
  ["1106", "1115", "DARAT"],
  ["1106", "1113", "DARAT"],
  ["1106", "1105", "DARAT"],
  ["1105", "1113", "DARAT"],
  ["1105", "1114", "DARAT"],
  ["1105", "1173", "DARAT"],
  ["1173", "1114", "DARAT"],
  ["1114", "1113", "DARAT"],
  ["1113", "1104", "DARAT"],
  ["1113", "1112", "DARAT"],
  ["1113", "1103", "DARAT"],
  ["1113", "1115", "DARAT"],
  ["1116", "1107", "DARAT"],
  ["1107", "1115", "DARAT"],
  ["1115", "1112", "DARAT"],
  ["1112", "1103", "DARAT"],
  ["1103", "1104", "DARAT"],
  ["1103", "1175", "DARAT"],
  ["1103", "1102", "DARAT"],
  ["1175", "1102", "DARAT"],
  ["1175", "1104", "DARAT"],
  ["1172", "1171", "LAUT", 2.5],
  ["1101", "1102", "LAUT", 13],
  ["1101", "1107", "LAUT", 11],
];

const kab = (kode: string) => KABUPATEN.find((k) => k.kode === kode);
const namaKab = (kode: string) => {
  const k = kab(kode);
  return k ? (k.jenis === "Kota" ? `Kota ${k.nama}` : `Kab. ${k.nama}`) : kode;
};
const namaKomoditas = (kode: string) =>
  KOMODITAS.find((k) => k.kode === kode)?.nama ?? kode;
const bulat = (n: number, d = 2) => Math.round(n * 10 ** d) / 10 ** d;

function jamDarat(a: string, b: string) {
  const ka = kab(a);
  const kb = kab(b);
  if (!ka || !kb) return 0;
  return (haversineKm(ka.lat, ka.lng, kb.lat, kb.lng) * 1.35) / 45;
}

function tetangga(kode: string, statusDari: (k: string) => Neraca) {
  const hasil: WilayahPemerataanResponse["tetangga"] = [];
  for (const [a, b, jenis, jamLaut] of TEPI) {
    if (a !== kode && b !== kode) continue;
    const lain = a === kode ? b : a;
    hasil.push({
      kode: lain,
      nama: namaKab(lain),
      jenis,
      jam_tempuh: bulat(
        jenis === "LAUT" ? (jamLaut ?? 4) : jamDarat(kode, lain),
        1,
      ),
      bobot: 0,
      status_neraca: statusDari(lain),
    });
  }
  // Bobot ∝ 1/jam, dinormalisasi per baris (seperti matriks W di backend).
  const total = hasil.reduce((s, t) => s + 1 / Math.max(t.jam_tempuh, 0.25), 0);
  return hasil.map((t) => ({
    ...t,
    bobot: bulat(1 / Math.max(t.jam_tempuh, 0.25) / total, 3),
  }));
}

/** Aliran dasar surplus → defisit beserta jalur kab/kota yang dilalui. */
const ALIRAN_DASAR: {
  asal: string;
  tujuan: string;
  kom: string;
  ton: number;
  jalur: string[];
  laut?: number;
}[] = [
  {
    asal: "1106",
    tujuan: "1171",
    kom: "CBM-KRT",
    ton: 120,
    jalur: ["1106", "1118", "1109", "1108", "1171"],
  },
  {
    asal: "1117",
    tujuan: "1174",
    kom: "CBM-KRT",
    ton: 70,
    jalur: ["1117", "1111", "1174"],
  },
  {
    asal: "1106",
    tujuan: "1107",
    kom: "CBM-KRT",
    ton: 60,
    jalur: ["1106", "1115", "1107"],
  },
  {
    asal: "1111",
    tujuan: "1174",
    kom: "BRS-MED",
    ton: 50,
    jalur: ["1111", "1174"],
  },
  {
    asal: "1105",
    tujuan: "1173",
    kom: "BRS-MED",
    ton: 45,
    jalur: ["1105", "1173"],
  },
  {
    asal: "1109",
    tujuan: "1171",
    kom: "BWM",
    ton: 40,
    jalur: ["1109", "1108", "1171"],
  },
  {
    asal: "1104",
    tujuan: "1102",
    kom: "CBM-KRT",
    ton: 40,
    jalur: ["1104", "1175", "1102"],
  },
  {
    asal: "1108",
    tujuan: "1172",
    kom: "BRS-MED",
    ton: 35,
    jalur: ["1108", "1171", "1172"],
    laut: 2.5,
  },
  {
    asal: "1104",
    tujuan: "1113",
    kom: "CBM-KRT",
    ton: 30,
    jalur: ["1104", "1113"],
  },
  {
    asal: "1104",
    tujuan: "1101",
    kom: "CBM-KRT",
    ton: 25,
    jalur: ["1104", "1175", "1102", "1101"],
    laut: 13,
  },
  {
    asal: "1106",
    tujuan: "1115",
    kom: "CBM-KRT",
    ton: 25,
    jalur: ["1106", "1115"],
  },
  {
    asal: "1106",
    tujuan: "1112",
    kom: "CBM-KRT",
    ton: 25,
    jalur: ["1106", "1113", "1112"],
  },
  {
    asal: "1109",
    tujuan: "1116",
    kom: "BWM",
    ton: 20,
    jalur: ["1109", "1116"],
  },
];

/** Bobot komoditas dalam keranjang IHK (perkiraan, untuk demo). */
const BOBOT_IHK: Record<string, number> = {
  "CBM-KRT": 0.011,
  BWM: 0.007,
  "BRS-MED": 0.034,
  "IKN-TGK": 0.009,
  TLR: 0.006,
};

function hitungAliran(body: SimulasiPemerataanBody, efektivitas: number) {
  const gangguan = new Set(body.gangguan_tambahan ?? []);
  const ubah = new Map(
    (body.penyesuaian ?? []).map((p) => [p.kabupaten_kode, p.ton]),
  );
  const komoditas = body.komoditas_kode;
  const hasil: AliranResponse[] = [];
  for (const a of ALIRAN_DASAR) {
    if (komoditas && a.kom !== komoditas) continue;
    let km = 0;
    for (let i = 1; i < a.jalur.length; i++) {
      const ka = kab(a.jalur[i - 1]);
      const kb = kab(a.jalur[i]);
      if (ka && kb) km += haversineKm(ka.lat, ka.lng, kb.lat, kb.lng) * 1.35;
    }
    let jam = km / 45 + (a.laut ?? 0);
    const terganggu = a.jalur.some((k) => gangguan.has(k));
    if (terganggu) jam *= 1.6;
    if (body.maks_jam_tempuh !== undefined && jam > body.maks_jam_tempuh)
      continue;
    // Penyesuaian surplus di asal menambah/mengurangi kiriman; tidak pernah negatif.
    const ton = Math.max(
      0,
      a.ton + (ubah.get(a.asal) ?? 0) * 0.5 - (ubah.get(a.tujuan) ?? 0) * 0.5,
    );
    if (ton <= 0) continue;
    const volume = bulat(ton * (0.6 + 0.4 * efektivitas), 1);
    const koordinat = a.jalur
      .map((k) => kab(k))
      .filter((k) => !!k)
      .map((k) => [k.lng, k.lat] as [number, number]);
    hasil.push({
      asal_kode: a.asal,
      asal_nama: namaKab(a.asal),
      tujuan_kode: a.tujuan,
      tujuan_nama: namaKab(a.tujuan),
      komoditas_kode: a.kom,
      komoditas_nama: namaKomoditas(a.kom),
      volume_ton: volume,
      jarak_km: bulat(km, 1),
      jam_tempuh: bulat(jam, 1),
      biaya_rp: Math.round(km * volume * TARIF_TON_KM * (terganggu ? 1.3 : 1)),
      moda: a.laut ? "CAMPURAN" : "DARAT",
      jalur: a.jalur,
      koordinat,
    });
  }
  return hasil.sort((x, y) => y.volume_ton - x.volume_ton);
}

/** Respons analisis (GET) atau simulasi (POST) contoh; `body` mengikuti body simulasi. */
export function mockAnalisisPemerataan(
  body: SimulasiPemerataanBody = {},
  simulasi = false,
): PemerataanResponse {
  const efektivitas = body.efektivitas ?? 0.7;
  const ubah = new Map(
    (body.penyesuaian ?? []).map((p) => [p.kabupaten_kode, p.ton]),
  );
  const gangguan = new Set(body.gangguan_tambahan ?? []);
  const tonDari = (k: string) => (BARIS[k]?.ton ?? 0) + (ubah.get(k) ?? 0);
  const statusDari = (k: string): Neraca => {
    const ton = tonDari(k);
    return ton > 15 ? "SURPLUS" : ton < -15 ? "DEFISIT" : "SEIMBANG";
  };
  const aliran = hitungAliran(body, efektivitas);

  const wilayah: WilayahPemerataanResponse[] = KABUPATEN.map((k) => {
    const b = BARIS[k.kode];
    const tekanan = b.mtm + (gangguan.has(k.kode) ? 0.35 : 0);
    const z = (tekanan - 0.5) / 0.4;
    const tg = tetangga(k.kode, statusDari);
    const lagZ = tg.reduce(
      (s, t) => s + t.bobot * ((BARIS[t.kode].mtm - 0.5) / 0.4),
      0,
    );
    return {
      kode: k.kode,
      nama: namaKab(k.kode),
      lat: k.lat,
      lng: k.lng,
      tekanan_pct: bulat(tekanan),
      inflasi_mtm_pct: b.mtm,
      inflasi_yoy_pct: b.yoy,
      z: bulat(z),
      lag_z: bulat(lagZ),
      moran_i_lokal: bulat(z * lagZ),
      kategori: b.kategori,
      skor_rambatan: bulat(Math.max(0, lagZ) / 2, 2),
      status_neraca: statusDari(k.kode),
      surplus_defisit_ton: tonDari(k.kode),
      komoditas_pemicu: b.pemicu,
      penyebab: [
        ...(gangguan.has(k.kode)
          ? [
              {
                kelompok: "LOGISTIK",
                ringkasan: "Gangguan jalan tambahan (skenario simulasi)",
                bobot: 0.3,
              },
            ]
          : []),
        ...b.penyebab.map(([kelompok, ringkasan, bobot]) => ({
          kelompok,
          ringkasan,
          bobot,
        })),
      ],
      tetangga: tg,
    };
  });

  const paket: PaketResponse[] = wilayah
    .filter((w) => w.status_neraca === "DEFISIT")
    .sort((a, b) => BARIS[b.kode].skor - BARIS[a.kode].skor)
    .map((w, i) => {
      const masuk = aliran.filter((a) => a.tujuan_kode === w.kode);
      const kom = BARIS[w.kode].pemicu[0] ?? "CBM-KRT";
      const volume = masuk.reduce((s, a) => s + a.volume_ton, 0);
      const defisit = Math.max(1, Math.abs(w.surplus_defisit_ton));
      const cakupan = Math.min(1, volume / defisit);
      const hargaPct = bulat((4 + 10 * cakupan) * efektivitas, 1);
      const pp = bulat(hargaPct * (BOBOT_IHK[kom] ?? 0.008), 3);
      const lambat = masuk.some((a) => a.jam_tempuh > 6 || a.moda !== "DARAT");
      const langkah: PaketResponse["langkah"] = [
        ...masuk.map((a) => ({
          jenis: "REDISTRIBUSI",
          judul: `Kirim ${a.volume_ton.toLocaleString("id-ID")} ton ${a.komoditas_nama.toLowerCase()} dari ${a.asal_nama}`,
          rincian: `${a.jarak_km.toLocaleString("id-ID")} km, ±${a.jam_tempuh.toLocaleString("id-ID")} jam${a.moda === "CAMPURAN" ? " (darat + kapal)" : ""}.`,
          volume_ton: a.volume_ton,
          asal_kode: a.asal_kode,
          jam_tempuh: a.jam_tempuh,
          biaya_rp: a.biaya_rp,
        })),
        {
          jenis: "COLD_STORAGE",
          judul: "Lepas stok cold storage terdekat",
          rincian: `Lepas ±${Math.round(defisit * 0.15)} ton dari gudang berpendingin terdekat selama pengiriman berjalan.`,
          volume_ton: Math.round(defisit * 0.15),
          asal_kode: null,
          jam_tempuh: null,
          biaya_rp: Math.round(defisit * 0.15 * 350_000),
        },
        {
          jenis: "OPERASI_PASAR",
          judul: "Operasi pasar murah 3 hari",
          rincian: "Di pasar utama ibu kota kab/kota, bersama Bulog dan TPID.",
          volume_ton: null,
          asal_kode: null,
          jam_tempuh: null,
          biaya_rp: 85_000_000,
        },
        ...(lambat
          ? [
              {
                jenis: "SUBSIDI_ONGKOS",
                judul: "Subsidi ongkos angkut",
                rincian:
                  "Menutup selisih ongkos rute panjang/kapal agar harga sampai tidak melonjak.",
                volume_ton: null,
                asal_kode: null,
                jam_tempuh: null,
                biaya_rp: 40_000_000,
              },
            ]
          : []),
        ...((w.penyebab ?? []).some(
          (p) => p.kelompok === "LOGISTIK" || p.kelompok === "CUACA",
        )
          ? [
              {
                jenis: "MITIGASI",
                judul: "Mitigasi gangguan jalan/cuaca",
                rincian:
                  "Siapkan rute alternatif dan jadwal kapal cadangan; koordinasi BPBD & Dinas Perhubungan.",
                volume_ton: null,
                asal_kode: null,
                jam_tempuh: null,
                biaya_rp: null,
              },
            ]
          : []),
      ];
      return {
        kabupaten_kode: w.kode,
        kabupaten_nama: w.nama,
        komoditas_kode: kom,
        komoditas_nama: namaKomoditas(kom),
        prioritas: i + 1,
        langkah,
        estimasi: {
          penurunan_harga_pct: hargaPct,
          penurunan_inflasi_kab_pp: pp,
        },
      };
    });

  const perKab = paket.map((p) => ({
    kode: p.kabupaten_kode,
    penurunan_inflasi_pp: p.estimasi?.penurunan_inflasi_kab_pp ?? 0,
  }));
  const provinsi = perKab.reduce(
    (s, d) =>
      s + d.penurunan_inflasi_pp * (BARIS[d.kode].penduduk / PENDUDUK_ACEH),
    0,
  );
  const nasionalBps = provinsi * (PENDUDUK_ACEH / PENDUDUK_NASIONAL) * 100;

  return {
    periode: "2026-12-01",
    dibuat_pada: "2026-12-22T08:00:00+07:00",
    metode: {
      tekanan: "Proksi m-t-m dari harga pangan harian (contoh)",
      bobot_wilayah: "W ∝ 1/jam tempuh, dinormalisasi per baris",
      bobot_komoditas: "Bobot keranjang IHK (perkiraan)",
      elastisitas: "Elastisitas harga terhadap pasokan −0,6 (asumsi)",
    },
    asumsi: [
      "Data contoh mode mock, bukan angka resmi BPS/BI.",
      `Efektivitas penyaluran ${Math.round(efektivitas * 100)}%.`,
      "Bobot kab → provinsi memakai penduduk SP2020; provinsi → nasional memakai porsi penduduk Aceh.",
    ],
    moran_global: {
      nilai: 0.31,
      z: 2.42,
      p_kira: 0.016,
      interpretasi:
        "Autokorelasi spasial positif: tekanan inflasi mengelompok bersama tetangganya (data contoh).",
    },
    wilayah,
    aliran,
    paket,
    dampak: {
      per_kabupaten: perKab,
      provinsi_pp: bulat(provinsi, 3),
      nasional_bps: bulat(nasionalBps, 2),
      catatan: "Estimasi berbasis elastisitas & bobot IHK; bukan angka resmi.",
    },
    ...(simulasi
      ? {
          skenario: {
            komoditas_kode: body.komoditas_kode ?? null,
            efektivitas,
            maks_jam_tempuh: body.maks_jam_tempuh ?? null,
            penyesuaian: body.penyesuaian ?? [],
            gangguan_tambahan: body.gangguan_tambahan ?? [],
          },
        }
      : {}),
  };
}

/** Field ringkasan dewan pengarah contoh, konsisten dengan `mockAnalisisPemerataan()`. */
export function mockTambahanEksekutif(): TambahanEksekutifResponse {
  const a = mockAnalisisPemerataan();
  const wilayah = a.wilayah ?? [];
  const aliran = a.aliran ?? [];
  const paket = a.paket ?? [];
  return {
    daerah: wilayah.map((w) => {
      const b = BARIS[w.kode];
      return {
        kabupaten_kode: w.kode,
        kabupaten_nama: w.nama,
        lat: w.lat,
        lng: w.lng,
        inflasi_mtm_pct: b.mtm,
        inflasi_yoy_pct: b.yoy,
        andil_provinsi_pct: bulat((b.mtm * b.penduduk) / PENDUDUK_ACEH, 3),
        status_neraca: w.status_neraca,
        surplus_defisit_ton: w.surplus_defisit_ton,
        komoditas_pemicu: b.pemicu.map(namaKomoditas),
        penyebab_ringkas: b.penyebab.map(([, r]) => r),
        skor_risiko: b.skor,
        kategori_spasial: b.kategori,
        metode: b.resmi ? "BPS_RESMI" : "PROKSI_HARGA_PANGAN",
      };
    }),
    prioritas: paket.slice(0, 6).map((p) => {
      const w = wilayah.find((x) => x.kode === p.kabupaten_kode);
      const biaya = (p.langkah ?? []).reduce(
        (s, l) => s + (l.biaya_rp ?? 0),
        0,
      );
      return {
        prioritas: p.prioritas,
        kabupaten_kode: p.kabupaten_kode,
        kabupaten_nama: p.kabupaten_nama,
        komoditas_kode: p.komoditas_kode,
        komoditas_nama: p.komoditas_nama,
        tekanan_inflasi_pct: w?.tekanan_pct ?? 0,
        status_neraca: w?.status_neraca ?? "SEIMBANG",
        penyebab_utama: w?.penyebab?.[0]?.ringkasan ?? "",
        aksi_rekomendasi: p.langkah?.[0]?.judul ?? "",
        target_penurunan_inflasi_pct:
          p.estimasi?.penurunan_inflasi_kab_pp ?? null,
        estimasi_biaya_intervensi: biaya,
      };
    }),
    dampak_agregat: {
      penurunan_inflasi_kab_pp: (a.dampak?.per_kabupaten ?? []).map((d) => ({
        kode: d.kode,
        pp: d.penurunan_inflasi_pp,
      })),
      penurunan_inflasi_provinsi_pp: a.dampak?.provinsi_pp ?? 0,
      andil_nasional_bps: a.dampak?.nasional_bps ?? 0,
      asumsi: a.asumsi ?? [],
    },
    pemerataan_ringkas: {
      aliran_teratas: aliran.slice(0, 5),
      total_volume_ton: bulat(
        aliran.reduce((s, x) => s + x.volume_ton, 0),
        1,
      ),
      total_biaya_rp: aliran.reduce((s, x) => s + x.biaya_rp, 0),
    },
  };
}
