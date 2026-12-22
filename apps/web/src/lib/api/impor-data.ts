/**
 * Impor data resmi (izin `sumber.kelola`): angka BPS, BI, Bapanas, Dinas Pangan, DJPb, dan BPKA yang tidak punya
 * crawler diunggah operator sebagai CSV/XLSX. Web hanya membaca berkas dan menampilkan hasil; API yang memvalidasi
 * dan menulis (UPSERT per kunci alami, menimpa baris DEMO berkunci sama, satu entri audit per impor).
 *
 * - `POST /v1/impor-data/{jenis}/validasi`: periksa tanpa menulis.
 * - `POST /v1/impor-data/{jenis}` + `Idempotency-Key`: tulis (API memvalidasi ulang).
 * - `GET /v1/impor-data/ringkasan`: jumlah baris resmi/DEMO, periode terbaru, dan impor terakhir per jenis.
 */
import { MODE_MOCK, apiFetch, mockDelay } from "./client";
import type { SumberAngka } from "@/lib/data/types";
import type { BarisBerkas } from "@/lib/impor-data/berkas";

export const JENIS_IMPOR = [
  "inflasi",
  "andil",
  "neraca-pangan",
  "neraca-wilayah",
  "ruang-fiskal",
] as const;
export type JenisImpor = (typeof JENIS_IMPOR)[number];

/** Sumber yang boleh dipilih untuk impor; `DEMO` tidak pernah boleh lewat impor. */
export type SumberImpor = Exclude<SumberAngka, "DEMO">;

/** Tempat angka hasil impor tampil di aplikasi. */
export interface TempatTampil {
  label: string;
  href: string;
}

export interface SpesifikasiImpor {
  jenis: JenisImpor;
  /** Nama tab. */
  label: string;
  /** Tabel PostgreSQL yang diisi. */
  tabel: string;
  ringkas: string;
  wajib: readonly string[];
  opsional: readonly string[];
  /** Urutan = pilihan bawaan lebih dulu. */
  sumber: readonly SumberImpor[];
  /** Kunci alami: baris dengan kunci yang sudah ada diperbarui, bukan ditambah. */
  kunci: readonly string[];
  tampilDi: readonly TempatTampil[];
  /** Satu baris contoh untuk templat CSV (desimal koma, terbaca benar di Excel berlokal Indonesia). */
  contoh: Readonly<Record<string, string>>;
}

/** Arti tiap kolom, untuk panel format berkas. */
export const KETERANGAN_KOLOM: Readonly<Record<string, string>> = {
  wilayah_kode: "11 = Provinsi Aceh, atau kode kab/kota 4 digit (mis. 1171)",
  kabupaten_kode: "Kode kab/kota 4 digit yang ada di master wilayah",
  komoditas_kode: "Kode master komoditas (mis. BRS-MED, CBM-KRT)",
  periode:
    "Bulan data: YYYY-MM atau YYYY-MM-DD (disimpan sebagai tanggal 1); tidak boleh di masa depan",
  ihk: "Indeks harga konsumen, lebih dari 0 sampai 1000",
  inflasi_mtm: "Inflasi bulan ke bulan (%), -50 sampai 50",
  inflasi_yoy: "Inflasi tahunan (%), -50 sampai 50",
  inflasi_ytd: "Inflasi tahun kalender (%), -50 sampai 50",
  andil: "Andil komoditas terhadap inflasi (poin persen), -20 sampai 20",
  inflasi_pct: "Inflasi komoditas (%), -50 sampai 50",
  produksi_ton: "Produksi bulanan (ton), 0 atau lebih",
  konsumsi_ton: "Kebutuhan konsumsi bulanan (ton), lebih dari 0",
  stok_ton: "Stok (ton), 0 atau lebih",
  surplus_defisit_ton: "Surplus (+) atau defisit (−) dalam ton",
  delta_harga_pct: "Perubahan harga (%), -100 sampai 1000; kosong = 0",
  tahun: "Tahun anggaran, 4 digit",
  instrumen: "Nama instrumen belanja pengendalian inflasi",
  pagu: "Pagu dalam rupiah, bilangan bulat tanpa pemisah ribuan",
  realisasi: "Realisasi dalam rupiah, bilangan bulat, 0 sampai pagu",
  per_tanggal: "Posisi data: YYYY-MM-DD, tidak di masa depan",
  kode: "Kode instrumen (opsional)",
};

export const SPESIFIKASI_IMPOR: Readonly<Record<JenisImpor, SpesifikasiImpor>> =
  {
    inflasi: {
      jenis: "inflasi",
      label: "Inflasi bulanan",
      tabel: "inflasi_bulanan",
      ringkas:
        "IHK dan inflasi bulanan, tahunan, dan tahun kalender Provinsi Aceh serta kota IHK.",
      wajib: [
        "wilayah_kode",
        "periode",
        "ihk",
        "inflasi_mtm",
        "inflasi_yoy",
        "inflasi_ytd",
      ],
      opsional: [],
      sumber: ["BPS", "BI"],
      kunci: ["wilayah_kode", "periode"],
      tampilDi: [
        {
          label:
            "Dashboard eksekutif: inflasi tahunan, koridor sasaran, dan tren 12 bulan",
          href: "/eksekutif",
        },
        {
          label: "Dashboard eksekutif, tab Daerah: inflasi resmi kota IHK",
          href: "/eksekutif?tab=daerah",
        },
        { label: "Policy brief: fakta inflasi", href: "/policy-brief" },
      ],
      contoh: {
        wilayah_kode: "11",
        periode: "2026-11",
        ihk: "108,52",
        inflasi_mtm: "0,31",
        inflasi_yoy: "2,14",
        inflasi_ytd: "1,97",
      },
    },
    andil: {
      jenis: "andil",
      label: "Andil inflasi",
      tabel: "andil_inflasi",
      ringkas: "Andil tiap komoditas terhadap inflasi bulanan.",
      wajib: [
        "wilayah_kode",
        "periode",
        "komoditas_kode",
        "andil",
        "inflasi_pct",
      ],
      opsional: [],
      sumber: ["BPS", "BI"],
      kunci: ["wilayah_kode", "periode", "komoditas_kode"],
      tampilDi: [
        {
          label:
            "Dashboard eksekutif: Penyumbang utama dan kartu Pendorong terbesar",
          href: "/eksekutif",
        },
      ],
      contoh: {
        wilayah_kode: "11",
        periode: "2026-11",
        komoditas_kode: "CBM-KRT",
        andil: "0,12",
        inflasi_pct: "4,85",
      },
    },
    "neraca-pangan": {
      jenis: "neraca-pangan",
      label: "Neraca pangan provinsi",
      tabel: "neraca_pangan",
      ringkas: "Produksi, konsumsi, dan stok bulanan per komoditas.",
      wajib: [
        "wilayah_kode",
        "komoditas_kode",
        "periode",
        "produksi_ton",
        "konsumsi_ton",
      ],
      opsional: ["stok_ton"],
      sumber: ["BAPANAS", "DINAS", "BPS"],
      kunci: ["wilayah_kode", "komoditas_kode", "periode"],
      tampilDi: [
        {
          label:
            "Dashboard eksekutif, tab Neraca: panel Neraca pangan dan kartu Defisit terbesar",
          href: "/eksekutif?tab=neraca",
        },
        {
          label: "Dashboard operasional: produksi pada kartu harga produsen",
          href: "/operasional",
        },
      ],
      contoh: {
        wilayah_kode: "11",
        komoditas_kode: "BRS-MED",
        periode: "2026-11",
        produksi_ton: "152000",
        konsumsi_ton: "98500",
        stok_ton: "21000",
      },
    },
    "neraca-wilayah": {
      jenis: "neraca-wilayah",
      label: "Neraca per kab/kota",
      tabel: "neraca_wilayah",
      ringkas: "Surplus atau defisit tiap komoditas per kabupaten/kota.",
      wajib: [
        "kabupaten_kode",
        "komoditas_kode",
        "periode",
        "surplus_defisit_ton",
      ],
      opsional: ["delta_harga_pct"],
      sumber: ["BAPANAS", "DINAS", "BPS"],
      kunci: ["kabupaten_kode", "komoditas_kode", "periode"],
      tampilDi: [
        { label: "Peta surplus–defisit dan rute distribusi", href: "/peta" },
        {
          label: "Dashboard eksekutif, tab Daerah: pemerataan antardaerah",
          href: "/eksekutif?tab=daerah",
        },
      ],
      contoh: {
        kabupaten_kode: "1171",
        komoditas_kode: "CBM-KRT",
        periode: "2026-11",
        surplus_defisit_ton: "-120,5",
        delta_harga_pct: "3,2",
      },
    },
    "ruang-fiskal": {
      jenis: "ruang-fiskal",
      label: "Ruang fiskal",
      tabel: "ruang_fiskal",
      ringkas: "Pagu dan realisasi instrumen belanja pengendalian inflasi.",
      wajib: ["tahun", "instrumen", "pagu", "realisasi", "per_tanggal"],
      opsional: ["kode"],
      sumber: ["DJPB", "BPKA"],
      kunci: ["tahun", "instrumen", "per_tanggal"],
      tampilDi: [
        {
          label:
            "Dashboard eksekutif, tab Neraca & fiskal: panel Ruang fiskal dan kartu Sisa ruang fiskal",
          href: "/eksekutif?tab=neraca",
        },
      ],
      contoh: {
        tahun: "2026",
        instrumen: "Operasi pasar murah",
        pagu: "1250000000",
        realisasi: "830000000",
        per_tanggal: "2026-12-15",
        kode: "OPM",
      },
    },
  };

export const isJenisImpor = (v: unknown): v is JenisImpor =>
  typeof v === "string" && (JENIS_IMPOR as readonly string[]).includes(v);

/** Kolom yang dikenali satu jenis (wajib lalu opsional). */
export const kolomJenis = (s: SpesifikasiImpor): string[] => [
  ...s.wajib,
  ...s.opsional,
];

// ── Kontrak ──────────────────────────────────────────────────────────

export interface PermintaanImpor {
  sumber: SumberImpor;
  nama_berkas: string;
  baris: BarisBerkas[];
}

export interface GalatBarisImpor {
  /** Nomor baris berkas: header = 1, baris data pertama = 2. */
  baris: number;
  /** Null = galat tingkat baris. */
  kolom: string | null;
  pesan: string;
}

export type NilaiPratinjau = string | number | boolean | null;

export interface HasilValidasiImpor {
  jenis: JenisImpor;
  jumlah_baris: number;
  valid: boolean;
  /** Maksimal 200 entri dari API. */
  galat: GalatBarisImpor[];
  /** Maksimal 50 baris pertama yang sudah dinormalkan. */
  pratinjau: Record<string, NilaiPratinjau>[];
  akan_ditambah: number;
  akan_diperbarui: number;
}

export interface HasilImporData {
  jenis: JenisImpor;
  jumlah_baris: number;
  ditambah: number;
  diperbarui: number;
}

export interface RingkasanJenisImpor {
  jenis: JenisImpor;
  /** Baris non-DEMO. */
  jumlah_baris: number;
  jumlah_demo: number;
  /** Untuk ruang-fiskal: `per_tanggal` terbaru. Null bila belum ada baris non-DEMO. */
  periode_terbaru: string | null;
  /** Null bila belum ada baris non-DEMO (neraca-wilayah tidak mencatat waktu impor). */
  diimpor_terakhir: string | null;
  sumber: string[];
}

const angka = (v: unknown) =>
  typeof v === "number" && Number.isFinite(v) ? v : 0;
const teksAtauNull = (v: unknown) => (typeof v === "string" && v ? v : null);

/** Respons validasi yang longgar menjadi bentuk aman: daftar kosong bila tidak dikirim, valid hanya bila tanpa galat. */
export function toHasilValidasi(
  jenis: JenisImpor,
  raw: Partial<HasilValidasiImpor> | null | undefined,
): HasilValidasiImpor {
  const galat = Array.isArray(raw?.galat)
    ? raw.galat.map((g) => ({
        baris: angka(g?.baris),
        kolom: teksAtauNull(g?.kolom),
        pesan: typeof g?.pesan === "string" ? g.pesan : "tidak valid",
      }))
    : [];
  return {
    jenis,
    jumlah_baris: angka(raw?.jumlah_baris),
    valid: raw?.valid === true && galat.length === 0,
    galat,
    pratinjau: Array.isArray(raw?.pratinjau)
      ? raw.pratinjau.filter((b) => b && typeof b === "object")
      : [],
    akan_ditambah: angka(raw?.akan_ditambah),
    akan_diperbarui: angka(raw?.akan_diperbarui),
  };
}

/** Ringkasan per jenis, selalu lengkap lima jenis dan berurutan seperti tab. */
export function toRingkasanImpor(raw: unknown): RingkasanJenisImpor[] {
  const daftar = Array.isArray(raw)
    ? (raw as Partial<RingkasanJenisImpor>[])
    : [];
  return JENIS_IMPOR.map((jenis) => {
    const r = daftar.find((d) => d?.jenis === jenis);
    return {
      jenis,
      jumlah_baris: angka(r?.jumlah_baris),
      jumlah_demo: angka(r?.jumlah_demo),
      periode_terbaru: teksAtauNull(r?.periode_terbaru),
      diimpor_terakhir: teksAtauNull(r?.diimpor_terakhir),
      sumber: Array.isArray(r?.sumber)
        ? r.sumber.filter((s): s is string => typeof s === "string")
        : [],
    };
  });
}

const PATH = "/v1/impor-data";

/** Memeriksa berkas tanpa menulis apa pun. */
export async function validasiImpor(
  jenis: JenisImpor,
  permintaan: PermintaanImpor,
): Promise<HasilValidasiImpor> {
  if (MODE_MOCK)
    return mockDelay(() => mockValidasi(jenis, permintaan), 300, 700);
  const raw = await apiFetch<Partial<HasilValidasiImpor>>(
    `${PATH}/${jenis}/validasi`,
    {
      method: "POST",
      body: JSON.stringify(permintaan),
    },
  );
  return toHasilValidasi(jenis, raw);
}

/** Menulis baris yang sudah lolos validasi. Kunci idempoten yang sama untuk muatan yang sama: aman diulang. */
export async function imporData(
  jenis: JenisImpor,
  permintaan: PermintaanImpor,
  idempotencyKey: string,
): Promise<HasilImporData> {
  if (MODE_MOCK) return mockDelay(() => mockImpor(jenis, permintaan), 400, 900);
  const raw = await apiFetch<Partial<HasilImporData>>(`${PATH}/${jenis}`, {
    method: "POST",
    body: JSON.stringify(permintaan),
    idempotencyKey,
  });
  return {
    jenis,
    jumlah_baris: angka(raw?.jumlah_baris),
    ditambah: angka(raw?.ditambah),
    diperbarui: angka(raw?.diperbarui),
  };
}

export async function ringkasanImpor(): Promise<RingkasanJenisImpor[]> {
  if (MODE_MOCK) return mockDelay(() => toRingkasanImpor(mockRingkasan()));
  return toRingkasanImpor(await apiFetch<unknown>(`${PATH}/ringkasan`));
}

// ── Mode mock (tanpa backend) ────────────────────────────────────────

/** Kolom yang divalidasi sebagai angka di mode mock (API memegang aturan lengkapnya). */
const KOLOM_ANGKA = new Set([
  "ihk",
  "inflasi_mtm",
  "inflasi_yoy",
  "inflasi_ytd",
  "andil",
  "inflasi_pct",
  "produksi_ton",
  "konsumsi_ton",
  "stok_ton",
  "surplus_defisit_ton",
  "delta_harga_pct",
  "pagu",
  "realisasi",
]);
const KOLOM_TANGGAL = new Set(["periode", "per_tanggal"]);

/** "12,5" → 12.5 (koma desimal bila tanpa titik); null bila bukan angka. */
export function angkaImpor(teks: string): number | null {
  const t = teks.trim();
  if (!/^-?\d+([.,]\d+)?$/.test(t)) return null;
  const n = Number(t.replace(",", "."));
  return Number.isFinite(n) ? n : null;
}

/** Tanggal kunci: `YYYY-MM` atau `YYYY-MM-DD` → `YYYY-MM-01` untuk periode, tanggal penuh untuk per_tanggal. */
function tanggalImpor(kolom: string, teks: string): string | null {
  const m = /^(\d{4})-(\d{2})(?:-(\d{2}))?$/.exec(teks.trim());
  if (!m) return null;
  if (kolom === "periode") return `${m[1]}-${m[2]}-01`;
  return m[3] ? `${m[1]}-${m[2]}-${m[3]}` : null;
}

interface StatusMock {
  jumlah_baris: number;
  jumlah_demo: number;
  periode_terbaru: string | null;
  diimpor_terakhir: string | null;
  sumber: Set<string>;
  kunci: Set<string>;
}

const mockAwal = (jumlah_demo: number): StatusMock => ({
  jumlah_baris: 0,
  jumlah_demo,
  periode_terbaru: null,
  diimpor_terakhir: null,
  sumber: new Set(),
  kunci: new Set(),
});

let mockStatus: Record<JenisImpor, StatusMock> | null = null;
function statusMock(): Record<JenisImpor, StatusMock> {
  mockStatus ??= {
    inflasi: mockAwal(24),
    andil: mockAwal(60),
    "neraca-pangan": mockAwal(8),
    "neraca-wilayah": mockAwal(115),
    "ruang-fiskal": mockAwal(5),
  };
  return mockStatus;
}

const kunciBaris = (s: SpesifikasiImpor, b: BarisBerkas) =>
  s.kunci
    .map(
      (k) =>
        (KOLOM_TANGGAL.has(k) ? (tanggalImpor(k, b[k] ?? "") ?? b[k]) : b[k]) ??
        "",
    )
    .join("|");

function mockValidasi(
  jenis: JenisImpor,
  p: PermintaanImpor,
): HasilValidasiImpor {
  const spek = SPESIFIKASI_IMPOR[jenis];
  if (!spek.sumber.includes(p.sumber))
    throw new Error(`Sumber ${p.sumber} tidak diizinkan untuk ${spek.label}.`);
  const galat: GalatBarisImpor[] = [];
  const pratinjau: Record<string, NilaiPratinjau>[] = [];
  const dilihat = new Set<string>();
  const status = statusMock()[jenis];
  let akanDiperbarui = 0;
  p.baris.forEach((b, i) => {
    const nomor = i + 2;
    const normal: Record<string, NilaiPratinjau> = {};
    for (const kolom of kolomJenis(spek)) {
      const v = (b[kolom] ?? "").trim();
      if (!v) {
        if (spek.wajib.includes(kolom))
          galat.push({ baris: nomor, kolom, pesan: "wajib diisi" });
        normal[kolom] = kolom === "delta_harga_pct" ? 0 : null;
      } else if (KOLOM_ANGKA.has(kolom)) {
        const n = angkaImpor(v);
        if (n === null)
          galat.push({ baris: nomor, kolom, pesan: "bukan angka" });
        normal[kolom] = n;
      } else if (KOLOM_TANGGAL.has(kolom)) {
        const t = tanggalImpor(kolom, v);
        if (t === null)
          galat.push({
            baris: nomor,
            kolom,
            pesan:
              kolom === "periode"
                ? "format YYYY-MM atau YYYY-MM-DD"
                : "format YYYY-MM-DD",
          });
        normal[kolom] = t;
      } else {
        normal[kolom] = v;
      }
    }
    const kunci = kunciBaris(spek, b);
    if (dilihat.has(kunci))
      galat.push({
        baris: nomor,
        kolom: null,
        pesan: "kunci ganda di dalam berkas",
      });
    dilihat.add(kunci);
    if (status.kunci.has(kunci)) akanDiperbarui++;
    if (pratinjau.length < 50) pratinjau.push(normal);
  });
  return {
    jenis,
    jumlah_baris: p.baris.length,
    valid: galat.length === 0 && p.baris.length > 0,
    galat: galat.slice(0, 200),
    pratinjau,
    akan_ditambah: p.baris.length - akanDiperbarui,
    akan_diperbarui: akanDiperbarui,
  };
}

function mockImpor(jenis: JenisImpor, p: PermintaanImpor): HasilImporData {
  const cek = mockValidasi(jenis, p);
  if (!cek.valid)
    throw new Error(
      `${cek.galat.length} baris tidak valid; perbaiki lalu validasi ulang`,
    );
  const spek = SPESIFIKASI_IMPOR[jenis];
  const status = statusMock()[jenis];
  const kolomTanggal = jenis === "ruang-fiskal" ? "per_tanggal" : "periode";
  for (const b of p.baris) {
    status.kunci.add(kunciBaris(spek, b));
    const t = tanggalImpor(kolomTanggal, b[kolomTanggal] ?? "");
    if (t && (!status.periode_terbaru || t > status.periode_terbaru))
      status.periode_terbaru = t;
  }
  status.jumlah_baris += cek.akan_ditambah;
  status.diimpor_terakhir =
    jenis === "neraca-wilayah" ? null : new Date().toISOString();
  status.sumber.add(p.sumber);
  return {
    jenis,
    jumlah_baris: cek.jumlah_baris,
    ditambah: cek.akan_ditambah,
    diperbarui: cek.akan_diperbarui,
  };
}

function mockRingkasan(): RingkasanJenisImpor[] {
  const s = statusMock();
  return JENIS_IMPOR.map((jenis) => ({
    jenis,
    jumlah_baris: s[jenis].jumlah_baris,
    jumlah_demo: s[jenis].jumlah_demo,
    periode_terbaru: s[jenis].periode_terbaru,
    diimpor_terakhir: s[jenis].diimpor_terakhir,
    sumber: [...s[jenis].sumber],
  }));
}
