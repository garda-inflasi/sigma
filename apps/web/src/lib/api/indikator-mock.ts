/**
 * Data contoh katalog indikator, jadwal data, dan makro eksekutif, berbentuk persis seperti kontrak API (snake_case).
 * Dipakai mode mock (tanpa backend) dan oleh tes sebagai fixture kontrak.
 */
import type { FilterIndikator } from "./indikator";

type Obj = Record<string, unknown>;

/** Objek `Jadwal` kontrak dengan nilai bawaan VALID; `sisip` menimpa field tertentu. */
export function jadwalKontrak(sisip: Obj = {}): Obj {
  return {
    status: "VALID",
    wajib_tarik: false,
    periode_terakhir: "2026-11-01",
    tarik_terakhir: "2026-12-22T05:40:17Z",
    status_tarik_terakhir: "FRESH",
    tarik_berhasil_terakhir: "2026-12-22T05:40:17Z",
    periode_berikutnya: "2026-12-01",
    perkiraan_rilis_berikutnya: "2027-01-05",
    berlaku_sampai: "2027-01-05",
    tarik_ulang_pada: "2027-01-05",
    jadwal_rilis: "Bulanan, sekitar tanggal 5 bulan berikutnya",
    rekomendasi:
      "Data masih berlaku. Tarik berikutnya ±5 Jan 2027 saat periode Desember 2026 terbit.",
    sla_hari: 35,
    ...sisip,
  };
}

const JADWAL_JATUH_TEMPO = jadwalKontrak({
  status: "JATUH_TEMPO",
  wajib_tarik: true,
  periode_terakhir: "2026-10-01",
  periode_berikutnya: "2026-11-01",
  perkiraan_rilis_berikutnya: "2026-12-05",
  berlaku_sampai: "2026-12-05",
  tarik_ulang_pada: "2026-12-22",
  tarik_terakhir: "2026-12-01T23:00:00Z",
  tarik_berhasil_terakhir: "2026-12-01T23:00:00Z",
  rekomendasi:
    "Periode November 2026 seharusnya terbit ±5 Des 2026 tetapi belum ada di sumber; tarik ulang harian sampai muncul.",
});

const JADWAL_TIDAK_AKTIF = jadwalKontrak({
  status: "TIDAK_AKTIF",
  wajib_tarik: false,
  periode_terakhir: null,
  status_tarik_terakhir: "SKIPPED",
  tarik_berhasil_terakhir: null,
  periode_berikutnya: null,
  perkiraan_rilis_berikutnya: null,
  berlaku_sampai: null,
  tarik_ulang_pada: null,
  jadwal_rilis: null,
  rekomendasi:
    "Isi variabel BPS untuk persentase pengeluaran makanan di konfigurasi crawler.",
  sla_hari: null,
});

const JADWAL_TAHUNAN_PDRB = jadwalKontrak({
  periode_terakhir: "2025-01-01",
  periode_berikutnya: "2026-01-01",
  perkiraan_rilis_berikutnya: "2027-08-31",
  berlaku_sampai: "2027-08-31",
  tarik_ulang_pada: "2027-08-31",
  jadwal_rilis: "Tahunan, tahun Y terbit sekitar 31 Agustus Y+1",
  rekomendasi: "Data 2025 masih berlaku sampai ±31 Agu 2027.",
  sla_hari: 180,
});

/** Indikator BPS NTP: bulanan, provinsi + nasional, perubahan PERSEN. */
export const INDIKATOR_NTP: Obj = {
  id: "BPS:ntp",
  sumber: "BPS",
  dataset: "bps_pertanian",
  kunci: "ntp",
  indikator: "nilai_tukar_petani",
  nama: "Nilai Tukar Petani (NTP, 2018=100)",
  kategori: "PERTANIAN",
  satuan: "indeks",
  frekuensi: "BULANAN",
  tabel_sumber: {
    domain: "0000",
    var_id: "1741",
    turvar: "6",
    judul: "Nilai Tukar Petani Menurut Provinsi (2018=100)",
    url: "https://www.bps.go.id/id/statistics-table/2/MTc0MSMy/nilai-tukar-petani.html",
  },
  cakupan_wilayah: ["0000", "11"],
  jumlah_wilayah: 2,
  jumlah_observasi: 46,
  periode_awal: "2025-01-01",
  periode_terakhir: "2026-11-01",
  nilai_terakhir: {
    wilayah_kode: "11",
    wilayah_nama: "Provinsi Aceh",
    periode: "2026-11-01",
    nilai: 128.92,
    nilai_sebelumnya: 128.9,
    perubahan: 0.02,
    jenis_perubahan: "PERSEN",
  },
  jadwal: jadwalKontrak(),
};

/** Inflasi y-on-y: satuan persen, perubahan POIN, jatuh tempo (wajib tarik). */
export const INDIKATOR_INFLASI_YOY: Obj = {
  id: "BPS:inflasi_yoy",
  sumber: "BPS",
  dataset: "bps_inflasi",
  kunci: "inflasi_yoy",
  indikator: "inflasi_year_on_year",
  nama: "Inflasi tahunan (y-on-y)",
  kategori: "INFLASI_HARGA",
  satuan: "persen",
  frekuensi: "BULANAN",
  tabel_sumber: {
    domain: "1100",
    var_id: "563",
    turvar: null,
    judul: "Inflasi Year on Year (y-on-y) Menurut Kab/Kota IHK",
    url: "https://aceh.bps.go.id/id/statistics-table/2/NTYzIzI=/inflasi-y-on-y.html",
  },
  cakupan_wilayah: ["11", "1171", "1173", "1174", "1106", "1114"],
  jumlah_wilayah: 6,
  jumlah_observasi: 132,
  periode_awal: "2025-01-01",
  periode_terakhir: "2026-10-01",
  nilai_terakhir: {
    wilayah_kode: "11",
    wilayah_nama: "Provinsi Aceh",
    periode: "2026-10-01",
    nilai: 2.31,
    nilai_sebelumnya: 2.19,
    perubahan: 0.12,
    jenis_perubahan: "POIN",
  },
  jadwal: JADWAL_JATUH_TEMPO,
};

/** PDRB ADHB: tahunan, hanya kab/kota (tanpa baris provinsi). */
export const INDIKATOR_PDRB_ADHB: Obj = {
  id: "BPS:pdrb_adhb",
  sumber: "BPS",
  dataset: "bps_neraca",
  kunci: "pdrb_adhb",
  indikator: "pdrb_atas_dasar_harga_berlaku",
  nama: "PDRB atas dasar harga berlaku",
  kategori: "EKONOMI_REGIONAL",
  satuan: "miliar Rp",
  frekuensi: "TAHUNAN",
  tabel_sumber: {
    domain: "1100",
    var_id: "52",
    turvar: null,
    judul: "PDRB Atas Dasar Harga Berlaku Menurut Kabupaten/Kota",
    url: "https://aceh.bps.go.id/id/statistics-table/2/NTIjMg==/pdrb-adhb.html",
  },
  cakupan_wilayah: ["1171", "1101"],
  jumlah_wilayah: 2,
  jumlah_observasi: 4,
  periode_awal: "2024-01-01",
  periode_terakhir: "2025-01-01",
  nilai_terakhir: {
    wilayah_kode: "1171",
    wilayah_nama: "Kota Banda Aceh",
    periode: "2025-01-01",
    nilai: 24567.81,
    nilai_sebelumnya: 23120.4,
    perubahan: 6.26,
    jenis_perubahan: "PERSEN",
  },
  jadwal: JADWAL_TAHUNAN_PDRB,
};

/** Indikator yang dilewati crawler (variabel belum diisi): tanpa nilai. */
export const INDIKATOR_PENGELUARAN_MAKANAN: Obj = {
  id: "BPS:pengeluaran_makanan",
  sumber: "BPS",
  dataset: "bps_konsumsi_pendapatan",
  kunci: "pengeluaran_makanan",
  indikator: "persentase_pengeluaran_makanan",
  nama: "Persentase pengeluaran makanan",
  kategori: "KONSUMSI",
  satuan: "persen",
  frekuensi: "TAHUNAN",
  tabel_sumber: null,
  cakupan_wilayah: [],
  jumlah_wilayah: 0,
  jumlah_observasi: 0,
  periode_awal: null,
  periode_terakhir: null,
  nilai_terakhir: null,
  jadwal: JADWAL_TIDAK_AKTIF,
};

/** Tabel web BPS: `tabel_sumber` hanya judul dan URL. */
export const INDIKATOR_TABEL_WEB: Obj = {
  id: "BPS_TABLES:luas_panen_padi_luas_panen",
  sumber: "BPS_TABLES",
  dataset: "luas_panen_padi",
  kunci: "luas_panen_padi_luas_panen",
  indikator: "luas_panen",
  nama: "Luas Panen Padi Menurut Kabupaten/Kota",
  kategori: "PERTANIAN",
  satuan: "hektar",
  frekuensi: "TAHUNAN",
  tabel_sumber: {
    domain: null,
    var_id: null,
    turvar: null,
    judul: "Luas Panen Padi Menurut Kabupaten/Kota (Hektar)",
    url: "https://aceh.bps.go.id/id/statistics-table/2/MTE1IzI=/luas-panen-padi.html",
  },
  cakupan_wilayah: ["11"],
  jumlah_wilayah: 1,
  jumlah_observasi: 2,
  periode_awal: "2024-01-01",
  periode_terakhir: "2025-01-01",
  nilai_terakhir: {
    wilayah_kode: "11",
    wilayah_nama: "Provinsi Aceh",
    periode: "2025-01-01",
    nilai: 271_000,
    nilai_sebelumnya: 255_000,
    perubahan: 6.27,
    jenis_perubahan: "PERSEN",
  },
  jadwal: jadwalKontrak({
    status: "KEDALUWARSA",
    wajib_tarik: true,
    periode_terakhir: "2025-01-01",
    tarik_terakhir: "2026-04-02T23:00:00Z",
    tarik_berhasil_terakhir: "2026-04-02T23:00:00Z",
    periode_berikutnya: "2026-01-01",
    perkiraan_rilis_berikutnya: "2027-06-29",
    berlaku_sampai: "2026-09-29",
    tarik_ulang_pada: "2026-12-22",
    jadwal_rilis: "Tahunan",
    rekomendasi:
      "Tarik berhasil terakhir lebih tua dari 180 hari; tarik ulang sekarang.",
    sla_hari: 180,
  }),
};

export const INDIKATOR_KONTRAK: readonly Obj[] = [
  INDIKATOR_INFLASI_YOY,
  INDIKATOR_NTP,
  INDIKATOR_PDRB_ADHB,
  INDIKATOR_PENGELUARAN_MAKANAN,
  INDIKATOR_TABEL_WEB,
];

/** Ringkasan per status dari daftar indikator (bentuk kontrak). */
export function ringkasanKontrak(
  items: readonly Obj[],
  kunciTotal: "indikator" | "dataset",
): Obj {
  const hitung = (s: string) =>
    items.filter((i) => (i.jadwal as Obj).status === s).length;
  return {
    [kunciTotal]: items.length,
    valid: hitung("VALID"),
    menunggu_sumber: hitung("MENUNGGU_SUMBER"),
    jatuh_tempo: hitung("JATUH_TEMPO"),
    kedaluwarsa: hitung("KEDALUWARSA"),
    gagal: hitung("GAGAL"),
    tidak_aktif: hitung("TIDAK_AKTIF"),
    belum_ada_data: hitung("BELUM_ADA_DATA"),
    wajib_tarik: items.filter((i) => (i.jadwal as Obj).wajib_tarik === true)
      .length,
  };
}

export function mockDaftarIndikator(filter: FilterIndikator = {}): Obj {
  const q = filter.q?.trim().toLowerCase();
  const items = INDIKATOR_KONTRAK.filter(
    (i) =>
      (!filter.sumber || i.sumber === filter.sumber) &&
      (!filter.kategori || i.kategori === filter.kategori) &&
      (!filter.status || (i.jadwal as Obj).status === filter.status) &&
      (!q || `${i.nama} ${i.kunci}`.toLowerCase().includes(q)),
  );
  return {
    dihitung_pada: "2026-12-22T06:00:00Z",
    ringkasan: ringkasanKontrak(items, "indikator"),
    items,
  };
}

/** Seri bulanan naik `n` titik berakhir di `akhir` (YYYY-MM). */
function seriBulanan(akhir: string, n: number, awal: number, langkah: number) {
  const [th, bl] = akhir.split("-").map(Number);
  return Array.from({ length: n }, (_, i) => {
    const d = new Date(Date.UTC(th, bl - 1 - (n - 1 - i), 1));
    return {
      periode: d.toISOString().slice(0, 10),
      nilai: Math.round((awal + langkah * i + Math.sin(i) * 0.4) * 100) / 100,
    };
  });
}

export function mockDetailIndikator(id: string): Obj {
  const dasar = INDIKATOR_KONTRAK.find((i) => i.id === id) ?? INDIKATOR_NTP;
  const seri =
    dasar.id === INDIKATOR_NTP.id
      ? [
          {
            wilayah_kode: "11",
            wilayah_nama: "Provinsi Aceh",
            titik: seriBulanan("2026-11", 23, 121.82, 0.3),
          },
          {
            wilayah_kode: "0000",
            wilayah_nama: "Indonesia",
            titik: seriBulanan("2026-11", 23, 116.4, 0.3),
          },
        ]
      : (dasar.cakupan_wilayah as string[]).map((kode, i) => ({
          wilayah_kode: kode,
          wilayah_nama: kode === "11" ? "Provinsi Aceh" : `Wilayah ${kode}`,
          titik: seriBulanan("2026-10", 6, 2 + i * 0.2, 0.05),
        }));
  return {
    ...dasar,
    deskripsi:
      dasar.id === INDIKATOR_NTP.id
        ? "Rasio indeks harga yang diterima petani terhadap indeks harga yang dibayar petani (2018=100)."
        : null,
    seri,
    riwayat_tarik: [
      {
        run_id: "BPS-20261222-0540",
        mulai: "2026-12-22T05:40:17Z",
        status: "FRESH",
        jumlah_baru: 2,
        pesan: "2 titik baru",
      },
      {
        run_id: "BPS-20261221-2300",
        mulai: "2026-12-21T23:00:00Z",
        status: "SKIPPED_DUPLICATE",
        jumlah_baru: 0,
        pesan: "data identik",
      },
      {
        run_id: "BPS-20261220-2300",
        mulai: "2026-12-20T23:00:00Z",
        status: "ERROR",
        jumlah_baru: 0,
        pesan: "HTTP 503 dari WebAPI BPS",
      },
    ],
  };
}

export const BARIS_JADWAL_KONTRAK: readonly Obj[] = [
  {
    sumber: "BPS",
    dataset: "bps_inflasi",
    nama: "Inflasi & IHK (BPS WebAPI)",
    frekuensi: "BULANAN",
    jumlah_indikator: 4,
    jadwal: JADWAL_JATUH_TEMPO,
  },
  {
    sumber: "SP2KP",
    dataset: "harga_konsumen",
    nama: "Harga konsumen SP2KP",
    frekuensi: "HARIAN",
    jumlah_indikator: 0,
    jadwal: jadwalKontrak({
      status: "GAGAL",
      wajib_tarik: true,
      periode_terakhir: "2026-12-19",
      tarik_terakhir: "2026-12-22T00:05:00Z",
      status_tarik_terakhir: "ERROR",
      tarik_berhasil_terakhir: "2026-12-20T00:05:00Z",
      periode_berikutnya: "2026-12-20",
      perkiraan_rilis_berikutnya: "2026-12-21",
      berlaku_sampai: "2026-12-21",
      tarik_ulang_pada: "2026-12-22",
      jadwal_rilis: "Harian",
      rekomendasi: "Run terakhir gagal (HTTP 504); tarik ulang sekarang.",
      sla_hari: 2,
    }),
  },
  {
    sumber: "BPS",
    dataset: "bps_pertanian",
    nama: "NTP & produksi padi (BPS WebAPI)",
    frekuensi: "BULANAN",
    jumlah_indikator: 2,
    jadwal: jadwalKontrak(),
  },
  {
    sumber: "PIHPS",
    dataset: "harga_harian",
    nama: "Harga pangan harian PIHPS",
    frekuensi: "HARIAN",
    jumlah_indikator: 0,
    jadwal: jadwalKontrak({
      status: "MENUNGGU_SUMBER",
      periode_terakhir: "2026-12-19",
      periode_berikutnya: "2026-12-20",
      perkiraan_rilis_berikutnya: "2026-12-21",
      berlaku_sampai: "2026-12-21",
      tarik_ulang_pada: "2026-12-23",
      jadwal_rilis: "Harian, H+1",
      rekomendasi:
        "Sudah ditarik setelah perkiraan rilis; periode 20 Des 2026 belum ada di sumber. Coba lagi besok.",
      sla_hari: 2,
    }),
  },
  {
    sumber: "BPS",
    dataset: "bps_konsumsi_pendapatan",
    nama: "Konsumsi & pendapatan (BPS WebAPI)",
    frekuensi: "TAHUNAN",
    jumlah_indikator: 2,
    jadwal: JADWAL_TIDAK_AKTIF,
  },
  {
    sumber: "LAPANGAN",
    dataset: "entri_lapangan",
    nama: "Entri harga lapangan",
    frekuensi: "HARIAN",
    jumlah_indikator: 0,
    jadwal: jadwalKontrak({
      periode_terakhir: "2026-12-22",
      periode_berikutnya: null,
      perkiraan_rilis_berikutnya: null,
      berlaku_sampai: "2026-12-24",
      tarik_ulang_pada: null,
      jadwal_rilis: "Sinkron tiap jam (tidak terjadwal)",
      rekomendasi: "Disinkronkan otomatis tiap jam.",
      sla_hari: 2,
    }),
  },
];

export function mockJadwalData(): Obj {
  return {
    dihitung_pada: "2026-12-22T06:00:00Z",
    ringkasan: ringkasanKontrak(BARIS_JADWAL_KONTRAK, "dataset"),
    items: BARIS_JADWAL_KONTRAK,
  };
}

const TREN_INFLASI = seriBulanan("2026-10", 24, 1.4, 0.04);

export function mockMakroEksekutif(): Obj {
  return {
    dihitung_pada: "2026-12-22T06:00:00Z",
    kelompok: [
      {
        kategori: "INFLASI_HARGA",
        judul: "Inflasi & harga",
        indikator: [
          {
            id: "BPS:inflasi_yoy",
            nama: "Inflasi tahunan (y-on-y)",
            satuan: "persen",
            frekuensi: "BULANAN",
            wilayah_kode: "11",
            periode: "2026-10-01",
            nilai: 2.31,
            nilai_sebelumnya: 2.19,
            perubahan: 0.12,
            jenis_perubahan: "POIN",
            agregat: null,
            pembanding: {
              wilayah_kode: "0000",
              nama: "Indonesia",
              periode: "2026-10-01",
              nilai: 1.71,
            },
            tren: TREN_INFLASI,
            per_wilayah: [
              {
                wilayah_kode: "1174",
                wilayah_nama: "Kota Langsa",
                periode: "2026-10-01",
                nilai: 3.12,
              },
              {
                wilayah_kode: "1171",
                wilayah_nama: "Kota Banda Aceh",
                periode: "2026-10-01",
                nilai: 2.45,
              },
              {
                wilayah_kode: "1173",
                wilayah_nama: "Kota Lhokseumawe",
                periode: "2026-10-01",
                nilai: 1.98,
              },
            ],
            jadwal: JADWAL_JATUH_TEMPO,
          },
        ],
      },
      {
        kategori: "PERTANIAN",
        judul: "Pertanian & pangan",
        indikator: [
          {
            id: "BPS:ntp",
            nama: "Nilai Tukar Petani (NTP, 2018=100)",
            satuan: "indeks",
            frekuensi: "BULANAN",
            wilayah_kode: "11",
            periode: "2026-11-01",
            nilai: 128.92,
            nilai_sebelumnya: 128.9,
            perubahan: 0.02,
            jenis_perubahan: "PERSEN",
            agregat: null,
            pembanding: {
              wilayah_kode: "0000",
              nama: "Indonesia",
              periode: "2026-11-01",
              nilai: 123.1,
            },
            tren: seriBulanan("2026-11", 23, 121.82, 0.3),
            per_wilayah: [],
            jadwal: jadwalKontrak(),
          },
        ],
      },
      {
        kategori: "EKONOMI_REGIONAL",
        judul: "Ekonomi regional",
        indikator: [
          {
            id: "BPS:pdrb_adhb",
            nama: "PDRB atas dasar harga berlaku",
            satuan: "miliar Rp",
            frekuensi: "TAHUNAN",
            wilayah_kode: "11",
            periode: "2025-01-01",
            nilai: 251_340.5,
            nilai_sebelumnya: 238_110.2,
            perubahan: 5.56,
            jenis_perubahan: "PERSEN",
            agregat: "JUMLAH_KABKOTA",
            pembanding: null,
            tren: [
              { periode: "2023-01-01", nilai: 225_400.1 },
              { periode: "2024-01-01", nilai: 238_110.2 },
              { periode: "2025-01-01", nilai: 251_340.5 },
            ],
            per_wilayah: [
              {
                wilayah_kode: "1171",
                wilayah_nama: "Kota Banda Aceh",
                periode: "2025-01-01",
                nilai: 24_567.81,
              },
              {
                wilayah_kode: "1101",
                wilayah_nama: "Kabupaten Simeulue",
                periode: "2025-01-01",
                nilai: 3_120.4,
              },
            ],
            jadwal: JADWAL_TAHUNAN_PDRB,
          },
        ],
      },
    ],
    catatan: [
      "PDRB provinsi = jumlah 23 kab/kota (BPS tidak menerbitkan baris provinsi di tabel ini).",
    ],
  };
}
