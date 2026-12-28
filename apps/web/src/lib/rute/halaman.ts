/**
 * Tata bahasa path halaman konsol: tab, status, dan objek yang dibuka adalah segmen path (`/crawler/siklus`,
 * `/ews/101`), bukan query. Modul murni ini satu-satunya sumber untuk tiga pemakai: middleware (mengalihkan URL
 * lama ber-query), page.tsx (404 untuk segmen tak dikenal), dan komponen (membaca serta menulis path).
 *
 * Yang tetap query: saringan yang bisa digabung bebas (tanggal, pencarian, urutan, nomor halaman, `cycle_id`),
 * isian awal form lapangan, dan parameter autentikasi (`lanjut`, `token`, `error`, `mfa`, `dari`).
 */

export const TAB_HALAMAN = {
  "/alur-sistem": ["arsitektur", "siklus"],
  "/cold-storage": ["fasilitas", "stok"],
  "/crawler": ["monitoring", "siklus"],
  "/data/impor": [
    "inflasi",
    "andil",
    "neraca-pangan",
    "neraca-wilayah",
    "ruang-fiskal",
  ],
  "/data/indikator": ["indikator", "jadwal"],
  "/data/kalender": [
    "kalender",
    "daftar",
    "bencana",
    "regulasi",
    "persetujuan",
    "dampak",
  ],
  "/eksekutif": [
    "ringkasan",
    "inflasi",
    "daerah",
    "proyeksi",
    "neraca",
    "makro",
  ],
  "/ews": ["peringatan", "ambang"],
  "/impersonasi": ["kebijakan", "cepat", "riwayat"],
  "/intervensi": ["papan", "tabel", "persetujuan"],
  "/operasional": [
    "ringkasan",
    "harga",
    "pasokan",
    "validasi",
    "lapangan",
    "proyeksi",
  ],
  "/pengguna": ["daftar", "matriks"],
  "/peta": ["peta", "neraca", "rute", "optimasi", "pemerataan", "kandidat"],
  "/prediksi": ["proyeksi", "komoditas", "simulasi", "model", "evaluasi"],
  "/profil": ["profil", "ganti-password", "mfa", "passkey", "keamanan", "aktivitas"],
  "/sumber-data": ["kesehatan", "pipeline"],
} as const;

/** Satu segmen opsional. Segmen dibaca berurutan; yang tidak cocok dilewati ke segmen berikutnya. */
interface Segmen {
  nama: string;
  /** Nilai yang sah; di path ditulis huruf kecil dengan tanda hubung (`KRITIS` → `kritis`). */
  nilai?: readonly string[];
  /** Nilai yang tidak ditulis di path (tab pertama). */
  bawaan?: string;
  /** Keadaan saat nilai bawaan tetap ditulis, karena segmen kosong berarti hal lain. */
  tanpaBawaan?: (nilai: NilaiSegmen) => boolean;
  /** Bentuk nilai bebas (kode atau ID). */
  pola?: RegExp;
  /** Nama parameter query lama, urut prioritas. */
  kueri: readonly string[];
  /** Nilai query lama → nilai segmen, bila tidak sama. */
  dariKueri?: (nilai: string) => string;
  /** Objek yang sedang dibuka: dilepas saat pengguna berpindah tab. */
  objek?: true;
}

const tab = (dasar: keyof typeof TAB_HALAMAN): Segmen => ({
  nama: "tab",
  nilai: TAB_HALAMAN[dasar],
  bawaan: TAB_HALAMAN[dasar][0],
  kueri: ["tab"],
});

/** ID objek selalu memuat angka (`101`, `EWS-0901`, UUID), jadi tidak tertukar dengan nama tab. */
const ID = /^(?=.*\d)[\w.:-]{1,100}$/;
const KODE_WILAYAH = /^\d{4}$/;

const ATURAN: Record<string, readonly Segmen[]> = {
  ...Object.fromEntries(
    (Object.keys(TAB_HALAMAN) as (keyof typeof TAB_HALAMAN)[]).map((d) => [
      d,
      [tab(d)],
    ]),
  ),
  "/audit": [
    { nama: "entitas", pola: /^[A-Za-z][\w-]{0,99}$/, kueri: ["entitas"] },
    { nama: "entitas_id", pola: /^.{1,200}$/, kueri: ["entitas_id"] },
  ],
  "/data/harga": [
    {
      nama: "status",
      nilai: [
        "semua",
        "DRAF",
        "DIAJUKAN",
        "DIVALIDASI",
        "DIPUBLIKASI",
        "DITOLAK",
        "KONFLIK",
      ],
      bawaan: "semua",
      kueri: ["status"],
    },
  ],
  "/data/indikator": [
    tab("/data/indikator"),
    // `sumber:kunci`, mis. BPS:ntp.
    { nama: "id", pola: /^[^:]+:.+$/, kueri: ["id"], objek: true },
  ],
  "/data/kalender": [
    tab("/data/kalender"),
    { nama: "id", pola: ID, kueri: ["id"], objek: true },
  ],
  "/ews": [
    tab("/ews"),
    {
      nama: "tingkat",
      nilai: ["KRITIS", "SIAGA", "WASPADA", "INFO"],
      kueri: ["severity"],
    },
    { nama: "id", pola: ID, kueri: ["id"], objek: true },
  ],
  "/intervensi": [
    {
      nama: "siklus",
      nilai: ["normal", "tekanan", "surplus"],
      kueri: ["siklus"],
    },
    tab("/intervensi"),
  ],
  "/peta": [
    tab("/peta"),
    { nama: "wilayah", pola: KODE_WILAYAH, kueri: ["wilayah"] },
  ],
  "/policy-brief": [
    {
      nama: "aksi",
      nilai: ["susun"],
      kueri: ["susun"],
      dariKueri: (v) => (v ? "susun" : ""),
    },
    { nama: "id", pola: ID, kueri: ["id"], objek: true },
  ],
  "/prediksi": [
    tab("/prediksi"),
    {
      nama: "komoditas",
      // Huruf besar, jadi tidak tertukar dengan nama tab: `CBM-KRT`, `BWM`.
      pola: /^[A-Z][A-Z0-9]*(-[A-Z0-9]+)*$/,
      bawaan: "CBM-KRT",
      // Di tab Evaluasi, tanpa komoditas berarti semua komoditas, jadi pilihan cabai harus tertulis.
      tanpaBawaan: (n) => n.tab === "evaluasi",
      kueri: ["komoditas"],
    },
    {
      nama: "kabupaten",
      pola: KODE_WILAYAH,
      bawaan: "1171",
      kueri: ["kabupaten", "wilayah"],
    },
  ],
};

export type NilaiSegmen = Record<string, string | undefined>;

const slug = (nilai: string) => nilai.toLowerCase().replace(/_/g, "-");

/** Titik dua sah di dalam segmen path, jadi `BPS:ntp` tidak perlu tampil sebagai `BPS%3Antp`. */
const sandi = (nilai: string) =>
  encodeURIComponent(nilai).replace(/%3A/gi, ":");

function urai(segmen: string): string | null {
  try {
    return decodeURIComponent(segmen);
  } catch {
    return null;
  }
}

const bawaanDari = (s: Segmen, nilai: NilaiSegmen) =>
  s.tanpaBawaan?.(nilai) ? undefined : s.bawaan;

const sah = (s: Segmen, nilai: string) =>
  s.nilai ? s.nilai.includes(nilai) : s.pola!.test(nilai);

/** Halaman dasar sebuah path (`/ews/kritis` → `/ews`), atau path itu sendiri bila bukan halaman bersegmen. */
export function dasarHalaman(pathname: string): string {
  for (const dasar of Object.keys(ATURAN))
    if (pathname === dasar || pathname.startsWith(`${dasar}/`)) return dasar;
  return pathname;
}

/** Nilai tiap segmen path, atau null bila ada segmen yang tidak dikenal (halaman menjawab 404). */
export function bacaSegmen(
  dasar: string,
  segmen: readonly string[] = [],
): NilaiSegmen | null {
  const hasil: NilaiSegmen = {};
  let i = 0;
  for (const s of ATURAN[dasar] ?? []) {
    if (i >= segmen.length) break;
    const teks = urai(segmen[i]);
    if (teks === null) return null;
    const cocok = s.nilai
      ? s.nilai.find((v) => slug(v) === teks)
      : s.pola!.test(teks)
        ? teks
        : undefined;
    if (cocok === undefined) continue;
    hasil[s.nama] = cocok;
    i++;
  }
  return i === segmen.length ? hasil : null;
}

/** Seperti `bacaSegmen`, langsung dari pathname. */
export function bacaPath(pathname: string): NilaiSegmen | null {
  const dasar = dasarHalaman(pathname);
  return bacaSegmen(
    dasar,
    pathname.slice(dasar.length).split("/").filter(Boolean),
  );
}

/** Path halaman untuk nilai segmen tertentu. Nilai bawaan, kosong, atau tidak sah tidak ditulis. */
export function hrefHalaman(dasar: string, nilai: NilaiSegmen = {}): string {
  let path = dasar;
  for (const s of ATURAN[dasar] ?? []) {
    const v = nilai[s.nama];
    if (!v || v === bawaanDari(s, nilai) || !sah(s, v)) continue;
    path += `/${s.nilai ? slug(v) : sandi(v)}`;
  }
  return path;
}

/** Path setelah sebagian segmennya diubah. Berpindah tab menutup objek yang sedang dibuka. */
export function ubahPath(pathname: string, ubahan: NilaiSegmen): string {
  const dasar = dasarHalaman(pathname);
  const nilai = { ...bacaPath(pathname) };
  if ("tab" in ubahan)
    for (const s of ATURAN[dasar] ?? []) if (s.objek) delete nilai[s.nama];
  return hrefHalaman(dasar, { ...nilai, ...ubahan });
}

/**
 * Tujuan untuk URL bentuk lama (`/crawler?tab=siklus`) atau yang menulis nilai bawaan (`/crawler/monitoring`);
 * null bila URL sudah benar. Tautan di email, notifikasi, dan penanda buku lama tetap terbuka lewat sini.
 * Parameter lain dipertahankan, nilai lama yang tidak sah dibuang.
 */
export function alihkanUrlLama(
  pathname: string,
  search: string,
): string | null {
  const dasar = dasarHalaman(pathname);
  const aturan = ATURAN[dasar];
  if (!aturan) return null;
  const path = bacaPath(pathname);
  if (!path) return null;

  const q = new URLSearchParams(search);
  const nilai: NilaiSegmen = { ...path };
  let berubah = aturan.some((s) => {
    const bawaan = bawaanDari(s, path);
    return bawaan !== undefined && path[s.nama] === bawaan;
  });
  for (const s of aturan) {
    for (const kunci of s.kueri) {
      const lama = q.get(kunci);
      if (lama === null) continue;
      // `entitas_id` tanpa `entitas` tidak punya bentuk path; tetap saringan query.
      if (s.nama === "entitas_id" && !nilai.entitas) continue;
      berubah = true;
      q.delete(kunci);
      const v = s.dariKueri ? s.dariKueri(lama) : lama;
      if (!nilai[s.nama] && sah(s, v)) nilai[s.nama] = v;
    }
  }
  if (!berubah) return null;
  const sisa = q.toString();
  const tujuan = hrefHalaman(dasar, nilai);
  return sisa ? `${tujuan}?${sisa}` : tujuan;
}
