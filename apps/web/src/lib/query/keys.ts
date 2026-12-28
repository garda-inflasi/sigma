import type { FilterRiwayat } from "@/lib/api/riwayat-pipeline";
import type { AuditFilter } from "@/lib/api/audit";
import type { FilterOperasional, SaringanOperasional } from "@/lib/api/dashboard";
import type { HargaParams, UkuranFoto } from "@/lib/api/harga";
import type { ColdStorageParams } from "@/lib/api/cold-storage-query";
import type { ParamDaftarDataset, SaringPratinjau } from "@/lib/api/crawler-dataset";
import type { FilterIndikator } from "@/lib/api/indikator";
import type { FilterKalender } from "@/lib/api/kalender";
import type { KecamatanParams, PedagangParams } from "@/lib/api/master";
import type { PerubahanParams } from "@/lib/api/master-perubahan";
import { getLingkunganData } from "@/lib/stores/ui-store";

const env = () => getLingkunganData();

/** Pabrik query key — hierarkis agar invalidasi dapat dilakukan per domain, dan terpisah per `lingkunganData` (`staging` vs `prod`). */
export const qk = {
  siklus: () => ["siklus", env()] as const,
  operasional: {
    all: ["operasional"] as const,
    // Filter dibersihkan pemanggil (bersihkanFilter) supaya filter yang sama maknanya berbagi cache.
    kpi: (filter: FilterOperasional = {}) => ["operasional", "kpi", filter, env()] as const,
    heatmap: (filter: FilterOperasional = {}) => ["operasional", "heatmap", filter, env()] as const,
    aktivitas: () => ["operasional", "aktivitas", env()] as const,
    petugas: (kabupatenKode = "") => ["operasional", "petugas", kabupatenKode, env()] as const,
    stok: (saringan: SaringanOperasional = {}) => ["operasional", "stok", saringan, env()] as const,
    produsen: (saringan: SaringanOperasional = {}) => ["operasional", "produsen", saringan, env()] as const,
    logistik: (saringan: SaringanOperasional = {}) => ["operasional", "logistik", saringan, env()] as const,
    pembanding: () => ["operasional", "pembanding-harga", env()] as const,
    cuaca: () => ["operasional", "cuaca", env()] as const,
    marker: () => ["operasional", "marker", env()] as const,
    tren: (kode: string, kab: string) =>
      ["operasional", "tren", kode, kab, env()] as const,
  },
  eksekutif: {
    /** Akar seluruh query eksekutif (semua lingkungan data); dipakai invalidasi setelah impor data resmi. */
    all: () => ["eksekutif"] as const,
    ringkasan: () => ["eksekutif", "ringkasan", env()] as const,
    /** Indikator makro BPS (tab Makro); akarnya dipakai invalidasi setelah tarik ulang sumber. */
    makroAll: () => ["eksekutif", "makro"] as const,
    makro: () => ["eksekutif", "makro", env()] as const,
    /** Di bawah akar makro supaya ikut dimuat ulang setelah tarik ulang sumber. */
    inflasi: () => ["eksekutif", "makro", "inflasi", env()] as const,
    xaiAll: () => ["eksekutif", "xai"] as const,
    xai: (kode: string, kabupaten?: string) =>
      kabupaten
        ? (["eksekutif", "xai", kode, env(), kabupaten] as const)
        : (["eksekutif", "xai", kode, env()] as const),
  },
  spasial: {
    rute: () => ["spasial", "rute", env()] as const,
    kandidat: () => ["spasial", "kandidat", env()] as const,
    geometri: (zoom: number) => ["spasial", "geometri", zoom, env()] as const,
    neraca: (komoditas: string) => ["spasial", "neraca", komoditas, env()] as const,
    riwayat: () => ["spasial", "riwayat", env()] as const,
    titikDesa: (jenis?: string) => ["spasial", "titik-desa", jenis ?? "ALL", env()] as const,
    jarak: (params: Record<string, unknown>) => ["spasial", "jarak", params, env()] as const,
    gangguanJalan: (aktif?: boolean) =>
      ["spasial", "gangguan-jalan", aktif === undefined ? "all" : String(aktif), env()] as const,
    pemerataan: (komoditas = "", periode = "") =>
      ["spasial", "pemerataan", komoditas, periode, env()] as const,
  },
  prediksi: {
    all: () => ["prediksi"] as const,
    ringkasan: (kabupaten?: string) =>
      kabupaten
        ? (["prediksi", "ringkasan", env(), kabupaten] as const)
        : (["prediksi", "ringkasan", env()] as const),
    model: () => ["prediksi", "model", env()] as const,
    ml: () => ["prediksi", "ml", env()] as const,
    statusEvaluasi: () => ["prediksi", "status-evaluasi", env()] as const,
    evaluasiAll: () => ["prediksi", "evaluasi"] as const,
    evaluasi: (komoditas: string | null) => ["prediksi", "evaluasi", env(), komoditas] as const,
  },
  harga: {
    all: () => ["harga"] as const,
    list: (params: HargaParams = {}) => ["harga", "list", params, env()] as const,
    saya: () => ["harga", "saya", env()] as const,
    detail: (id: string) => ["harga", "detail", id, env()] as const,
    foto: (id: string, ukuran: UkuranFoto) => ["harga", "foto", id, ukuran, env()] as const,
    riwayat: (id: string) => ["harga", "riwayat", id, env()] as const,
    lineage: (id: string) => ["harga", "lineage", id, env()] as const,
    ringkasan: (hari: number) => ["harga", "ringkasan", hari, env()] as const,
  },
  ews: {
    all: () => ["ews"] as const,
    list: () => ["ews", "list", env()] as const,
    kritisBaru: () => ["ews", "kritis-baru", env()] as const,
    detail: (id: string) => ["ews", "detail", id, env()] as const,
    riwayat: (id: string) => ["ews", "riwayat", id, env()] as const,
    aturan: () => ["ews", "aturan", env()] as const,
    preferensi: () => ["ews", "preferensi", env()] as const,
  },
  intervensi: {
    list: () => ["intervensi", "list", env()] as const,
    persetujuan: () => ["intervensi", "persetujuan", env()] as const,
    tahap: () => ["intervensi", "tahap", env()] as const,
    alur: () => ["intervensi", "alur", env()] as const,
    riwayat: (id: string) => ["intervensi", "riwayat", id, env()] as const,
  },
  coldStorage: {
    all: () => ["cold-storage"] as const,
    list: (params: ColdStorageParams) =>
      ["cold-storage", "list", params, env()] as const,
    detail: (id: string) => ["cold-storage", "detail", id, env()] as const,
  },
  sumber: {
    list: () => ["sumber-data", env()] as const,
    detail: (id: string) => ["sumber-data", "detail", id, env()] as const,
    pipeline: () => ["sumber-data", "pipeline", env()] as const,
    eksekusi: (id: string) => ["sumber-data", "eksekusi", id, env()] as const,
    sampel: (id: string) => ["sumber-data", "sampel", id, env()] as const,
  },
  crawler: {
    freshness: () => ["crawler", "freshness", env()] as const,
    cycles: (limit = 24) => ["crawler", "cycles", limit, env()] as const,
    jobs: () => ["crawler", "jobs", env()] as const,
    /** Riwayat pelatihan ML dan crawl. */
    riwayat: (filter: FilterRiwayat, page: number) => ["crawler", "riwayat", filter, page, env()] as const,
    /** Dataset viewer: daftar run berarsip Parquet dan pratinjau isi satu run. */
    datasets: (params: ParamDaftarDataset = {}) => ["crawler", "datasets", params, env()] as const,
    pratinjau: (runId: string, saring: SaringPratinjau, page: number, limit: number) =>
      ["crawler", "datasets", "pratinjau", runId, saring, page, limit, env()] as const,
  },
  /** Katalog indikator dan jadwal & validitas data; akar `all` disegarkan setelah tarik ulang sumber. */
  indikator: {
    all: () => ["indikator"] as const,
    daftar: (filter: FilterIndikator = {}) => ["indikator", "daftar", filter, env()] as const,
    detail: (id: string) => ["indikator", "detail", id, env()] as const,
    jadwal: () => ["indikator", "jadwal", env()] as const,
  },
  /** Kalender Aceh; akar `all` disegarkan setelah setiap perubahan. */
  kalender: {
    all: () => ["kalender"] as const,
    daftar: (filter: FilterKalender) => ["kalender", "daftar", filter, env()] as const,
    detail: (id: string) => ["kalender", "detail", id, env()] as const,
    riwayat: (id: string) => ["kalender", "riwayat", id, env()] as const,
    regulasi: () => ["kalender", "regulasi", env()] as const,
    bencana: () => ["kalender", "bencana", env()] as const,
    kelengkapan: (tahun: number) => ["kalender", "kelengkapan", tahun, env()] as const,
    dampak: (seri: string) => ["kalender", "dampak", seri, env()] as const,
  },
  /** Impor data resmi (CSV/XLSX): status per jenis, terpisah per lingkungan data. */
  imporData: {
    all: () => ["impor-data"] as const,
    ringkasan: () => ["impor-data", "ringkasan", env()] as const,
  },
  kpi: {
    list: () => ["kpi", "list", env()] as const,
    riwayat: (kode: string) => ["kpi", "riwayat", kode, env()] as const,
  },
  pengguna: {
    all: () => ["pengguna"] as const,
    list: (search?: string) => ["pengguna", "list", search ?? ""] as const,
    halaman: (kunci: string) => ["pengguna", "halaman", kunci] as const,
    detail: (id: string) => ["pengguna", "detail", id] as const,
    riwayatPeran: (id: string) => ["pengguna", "riwayat-peran", id] as const,
  },
  rbac: { katalog: () => ["rbac", "katalog"] as const },
  sesi: { aktif: () => ["sesi", "aktif"] as const },
  passkey: () => ["passkey"] as const,
  /** Profil sendiri (GET /api/auth/me): data diri dan status MFA; dipakai semua tab /profil. */
  profil: {
    saya: () => ["profil", "saya"] as const,
    aktivitas: (filter: unknown) => ["profil", "aktivitas", filter] as const,
    riwayatSesi: (status: string) => ["profil", "riwayat-sesi", status] as const,
  },
  audit: {
    list: (filter: AuditFilter) => ["audit", "list", filter] as const,
    detail: (id: string) => ["audit", "detail", id] as const,
    integritas: () => ["audit", "integritas"] as const,
  },
  brief: {
    list: () => ["policy-brief"] as const,
    detail: (id: string) => ["policy-brief", "detail", id] as const,
  },
  tugas: {
    saya: () => ["tugas", "saya"] as const,
    kelola: () => ["tugas", "kelola"] as const,
    penerima: () => ["tugas", "penerima"] as const,
    detail: (id: string) => ["tugas", "detail", id] as const,
  },
  master: {
    /** Akar seluruh query master; invalidasinya menyegarkan daftar, detail, dan antrean usulan sekaligus. */
    all: () => ["master"] as const,
    komoditas: () => ["master", "komoditas"] as const,
    wilayah: () => ["master", "wilayah"] as const,
    pasar: () => ["master", "pasar"] as const,
    komoditasDetail: (kode: string) =>
      ["master", "komoditas", "detail", kode] as const,
    wilayahDetail: (kode: string) =>
      ["master", "wilayah", "detail", kode] as const,
    pasarDetail: (kode: string) => ["master", "pasar", "detail", kode] as const,
    kecamatan: (params: KecamatanParams) =>
      ["master", "kecamatan", "halaman", params] as const,
    kecamatanKabupaten: (kabupaten: string) =>
      ["master", "kecamatan", "kabupaten", kabupaten] as const,
    kecamatanDetail: (kode: string) =>
      ["master", "kecamatan", "detail", kode] as const,
    satuan: () => ["master", "satuan"] as const,
    pedagang: (params: PedagangParams) =>
      ["master", "pedagang", params] as const,
    perubahan: (params: PerubahanParams) =>
      ["master", "perubahan", "daftar", params] as const,
    perubahanDetail: (id: string) =>
      ["master", "perubahan", "detail", id] as const,
    perubahanMenunggu: () => ["master", "perubahan", "menunggu"] as const,
    lokasiSpasial: (params: unknown) => ["master", "lokasi-spasial", params] as const,
  },
};
