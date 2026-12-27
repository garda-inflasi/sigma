import type { Severity, Siklus } from "@/lib/design/tokens";
import type { IkonKomoditas } from "./reference";

export type TipeHarga = "PRODUSEN" | "KONSUMEN";
export type Kualitas = "PREMIUM" | "MEDIUM" | "ASALAN";
export type StatusEntri =
  "DRAF" | "DIAJUKAN" | "DIVALIDASI" | "DIPUBLIKASI" | "DITOLAK" | "KONFLIK";

export interface EntriHarga {
  /** ID BIGINT dari API, string angka tak bermakna ("1024"); dipakai untuk tautan dan aksi massal. */
  id: string;
  /** Kode tampilan (ID lama, mis. HRG-D00-00-01-K); kosong untuk entri baru. Teks untuk manusia: `kode ?? id`. */
  kode?: string;
  komoditasKode: string;
  komoditasNama: string;
  pasarId: string;
  pasarNama: string;
  kabupatenKode: string;
  wilayah: string;
  tipe: TipeHarga;
  harga: number;
  satuan: string;
  kualitas: Kualitas;
  petugasId: string;
  petugasNama: string;
  dicatatPada: string;
  status: StatusEntri;
  deviasiPct: number; // terhadap median 7 hari
  skorAnomali: number; // 0..1
  adaFoto: boolean;
  dalamGeofence: boolean;
  /** Terisi untuk entri DITOLAK; terlihat oleh petugas pencatat. */
  alasanPenolakan?: string;
}

/** Aksi yang menghasilkan satu versi isi entri harga (tabel entri_harga_versi). */
export type AksiVersiHarga =
  | "INPUT"
  | "AJUKAN"
  | "VALIDASI"
  | "PUBLIKASI"
  | "TOLAK"
  | "KEMBALIKAN"
  | "UBAH"
  | "MIGRASI";

/** Satu versi isi entri harga: siapa, kapan, status dan harga saat itu, dan kolom yang berubah. */
export interface VersiEntriHarga {
  versi: number;
  aksi: AksiVersiHarga;
  status: StatusEntri;
  harga: number;
  /** Kosong bila pelakunya tidak diketahui (versi migrasi, atau perubahan langsung di basis data). */
  olehNama?: string;
  waktu: string;
  /** Nama kolom entri_harga yang berubah dibanding versi sebelumnya (tanpa kolom waktu). */
  perubahan: string[];
}

/** Tahap validasi, publikasi, atau penolakan pada jejak entri. */
export interface TahapLineageHarga {
  olehNama?: string;
  pada?: string;
  /** Hanya pada penolakan. */
  alasan?: string;
}

/** Jejak asal satu entri harga (PRD §1.4), untuk panel detail validasi harga. */
export interface LineageHarga {
  petugasNama?: string;
  /** Waktu harga diamati menurut perangkat petugas. */
  dicatatPada: string;
  /** Waktu server menerima entri; jauh sesudah dicatatPada berarti kiriman terlambat. */
  diterimaPada: string;
  sumber: string;
  kodePedagang?: string;
  /** Judul tugas lapangan yang dipenuhi entri; kosong bila tidak berasal dari tugas. */
  tugas: string[];
  /** Bendera cek otomatis yang menyala, dengan label siap tampil. */
  bendera: string[];
  skorAnomali: number;
  deviasiPct: number;
  validasi?: TahapLineageHarga;
  publikasi?: TahapLineageHarga;
  penolakan?: TahapLineageHarga;
  versiTerkini: number;
  /** Terlama lebih dulu. */
  versi: VersiEntriHarga[];
  /** Kode aksi audit trail yang menyebut entri ini, tanpa duplikat, urut menurut kemunculan pertama. */
  aksiAudit: string[];
}

export type JenisEws =
  | "LONJAKAN_HARGA"
  | "KELANGKAAN_STOK"
  | "ANOMALI_CUACA"
  | "OVER_SUPPLY"
  | "ANOMALI_DATA"
  | "DEVIASI_PREDIKSI"
  | "GANGGUAN_LOGISTIK";
export type StatusEws = "BARU" | "DIAKUI" | "DIESKALASI" | "SELESAI";

export interface EwsAlert {
  id: string;
  /** Kode tampilan (mis. EWS-0901); alias tautan lama. Teks untuk manusia memakai `kode ?? id`. */
  kode?: string;
  severity: Severity;
  jenis: JenisEws;
  judul: string;
  komoditasKode?: string;
  komoditasNama?: string;
  kabupatenKode: string;
  wilayah: string;
  nilai: number;
  /** "poin": bobot gangguan jalan (tutup total 2, terbatas 1). */
  satuanNilai: "%" | "mm" | "ton" | "poin";
  pesan: string;
  waktu: string;
  status: StatusEws;
  skorDampak: number;
  sumber: string;
}

export interface KpiOperasional {
  id: string;
  label: string;
  /** null = belum pernah ada datanya; sebabnya di `keteranganDelta`. */
  nilai: number | null;
  format: "angka" | "persen" | "rupiah";
  delta: number;
  keteranganDelta: string;
  tren: number[];
  tone: "data" | "normal" | "waspada" | "defisit" | "surplus";
  href: string;
}

export interface SelHeatmap {
  komoditasKode: string;
  kabupatenKode: string;
  delta: number;
  harga: number;
  /** LAPANGAN = entri tervalidasi; EKSTERNAL = hasil ingestion bagi sel yang belum punya data lapangan. */
  sumber: "LAPANGAN" | "EKSTERNAL";
  /** Penerbit harga EKSTERNAL; perubahan selalu dihitung di dalam satu penerbit. */
  sumberResmi?: string | null;
  /** Tanggal harga, YYYY-MM-DD. */
  tanggal?: string;
  /** Perubahan 30 hari: angka yang sama dengan Ringkasan Dewan Pengarah dan peta wilayah. */
  perubahan30Hari?: number | null;
}

export type Prioritas = "TINGGI" | "SEDANG" | "RENDAH";

export interface KartuIntervensi {
  id: string;
  /** Kode tampilan (mis. INT-301); alias URL lama. Teks untuk manusia memakai `kode ?? id`. */
  kode?: string;
  siklus: Siklus;
  tahap: string;
  judul: string;
  komoditasKode: string;
  kabupatenKode: string;
  prioritas: Prioritas;
  penanggungJawab: { nama: string; inisial: string }[];
  tenggat: string;
  rekomendasiAi: boolean;
  progres: { selesai: number; total: number };
  /** Versi kartu di server (optimistic locking); dikirim saat memindahkan kartu. */
  versi: number;
  /** Kartu sudah dieskalasi ke Dewan Pengarah. */
  dieskalasi: boolean;
  /** Rincian untuk lembar detail; tidak ada pada data mock. */
  deskripsi?: string;
  ewsAlertId?: string;
  /** Kode tampilan alert pemicu (mis. EWS-1000). */
  ewsAlertKode?: string;
  dibuatPada?: string;
  selesaiPada?: string;
}

export interface StokColdStorage {
  /** ID BIGINT lot (string desimal). Teks untuk manusia memakai `kode ?? id`. */
  id: string;
  /** Kode tampilan lot (STK-000042, atau ID lama pada data migrasi); kosong bila tidak ada. */
  kode?: string | null;
  fasilitasId: string;
  fasilitasNama: string;
  komoditasKode: string;
  komoditasNama: string;
  /** Ikon komoditas bila sudah diketahui; bila kosong ditelusuri dari `komoditasKode`. */
  ikon?: IkonKomoditas;
  volumeTon: number;
  masuk: string;
  sisaShelfLifeHari: number;
  /** Pecahan 0–1. */
  risikoFoodLoss: number;
  pemilik: string;
  /** Lot yang ditandai untuk disalurkan lebih dulu; kosong pada data lama/mock. */
  status?: "AKTIF" | "PRIORITAS_JUAL";
}

export interface FasilitasColdStorage {
  /** UUID fasilitas. Teks untuk manusia memakai `kode ?? id`. */
  id: string;
  /** Kode tampilan fasilitas (CS-01), juga alias di URL API; kosong bila tidak ada. */
  kode?: string | null;
  nama: string;
  wilayah: string;
  kabupatenKode: string;
  kapasitasTon: number;
  terisiTon: number;
  suhuTargetC: number;
  /** Kosong bila fasilitas belum memiliki telemetri (mis. berstatus rencana). */
  suhuAktualC: number | null;
  status: "OPERASIONAL" | "PERAWATAN" | "RENCANA";
  lat: number;
  lng: number;
  /** Batas alarm suhu efektif dan status alarm dari backend; kosong pada data mock. */
  batasMinC?: number;
  batasMaksC?: number;
  alarmSuhu?: boolean;
  /** Waktu pembacaan suhu terakhir. */
  telemetriPada?: string | null;
}

/** Satu pembacaan pada riwayat suhu fasilitas. */
export interface TitikSuhu {
  waktu: string;
  suhuC: number;
  kelembapanPct: number | null;
  /** SENSOR, MANUAL, atau DEMO; kosong pada data mock. */
  sumber?: string;
  diLuarRentang: boolean;
}

/** Satu baris buku besar stok. */
export interface TransaksiStok {
  /** ID BIGINT transaksi (string desimal). */
  id: string;
  /** Hanya terisi pada data migrasi dan demo (TRX-...). */
  kode?: string | null;
  lotId: string;
  lotBaruId: string | null;
  jenis: "MASUK" | "KELUAR" | "PINDAH";
  volumeTon: number;
  komoditasNama: string;
  fasilitasAsalId: string | null;
  /** Kode tampilan fasilitas asal/tujuan (CS-01); tampilkan `kode ?? id`. */
  fasilitasAsalKode?: string | null;
  fasilitasTujuanId: string | null;
  fasilitasTujuanKode?: string | null;
  olehNama: string | null;
  waktu: string;
  alasan: string;
}

/** Data halaman detail satu fasilitas. */
export interface DetailFasilitas {
  fasilitas: FasilitasColdStorage;
  telemetri: TitikSuhu[];
  stok: StokColdStorage[];
  transaksi: TransaksiStok[];
}

/** Halaman stok yang sedang ditampilkan. */
export interface HalamanStok {
  page: number;
  limit: number;
  /** Jumlah lot yang cocok dengan filter (semua halaman). */
  total: number;
  totalPages: number;
  /** Total volume seluruh hasil filter (semua halaman). */
  volumeHasilTon: number;
}

/** Agregat seluruh stok; tidak terpengaruh filter tabel. */
export interface RingkasanStok {
  totalLot: number;
  totalVolumeTon: number;
  risikoTinggiLot: number;
  risikoTinggiTon: number;
  /** Lot dengan risiko di atas nilai ini (pecahan 0–1) dihitung berisiko tinggi. */
  ambangRisikoTinggi: number;
}

/** Data satu layar Cold storage & food loss. */
export interface ColdStorageView {
  fasilitas: FasilitasColdStorage[];
  stok: StokColdStorage[];
  halaman: HalamanStok;
  ringkasan: RingkasanStok;
}

export interface SumberData {
  /** UUID sumber (identitas di URL API dan kunci rujukan). */
  id: string;
  /** Kode tampilan (ID lama, mis. SRC-BI): teks untuk manusia; juga alias `id` di rute API. */
  kode: string;
  nama: string;
  penyedia: string;
  jenis: "API" | "SCRAPER";
  cakupan: string;
  jadwal: string;
  /** Waktu eksekusi terakhir; null bila sumber belum pernah dijalankan. */
  terakhir: string | null;
  /** NONAKTIF: sengaja tidak dijalankan (opsional, atau kuncinya belum diisi); alasannya di `keterangan`. */
  status:
    "BELUM_AKTIF" | "SEHAT" | "TERTUNDA" | "GAGAL" | "DIJEDA" | "NONAKTIF";
  /** Persen 0-100; null bila belum ada eksekusi untuk dihitung. */
  keberhasilan7h: number | null;
  latensiMs: number;
  /** Benar bila sumber punya konektor ingestion (tombol "Jalankan sekarang"). */
  bisaDijalankan: boolean;
  /** Alasan status, mis. pesan galat dataset atau sebab sumber dilewati. */
  keterangan?: string;
  /** Tanggal data terbaru yang diterbitkan sumber (YYYY-MM-DD); null bila belum ada. */
  dataTerakhir?: string | null;
  /** Hasil crawl terakhir per dataset, dijumlahkan. */
  crawl?: {
    dataset: number;
    segar: number;
    duplikat: number;
    dilewati: number;
    gagal: number;
    barisBaru: number;
  };
}

/** Isi lapisan medallion dan mutu data (persen 0-100, null bila belum ada bahan untuk menghitung). */
export interface PipelineSumber {
  bronze: number;
  silver: number;
  gold: number;
  /** Benar bila hitungan memuat eksekusi contoh (data demo). */
  demo: boolean;
  mutu: {
    kelengkapan: number | null;
    akurasi: number | null;
    ketepatanWaktu: number | null;
    konsistensi: number | null;
  };
  /** Hasil crawl 7 hari terakhir per status (jumlah dataset-run) dan baris barunya. */
  crawl7h?: {
    segar: number;
    duplikat: number;
    diteruskan: number;
    dilewati: number;
    gagal: number;
    barisBaru: number;
  };
  /** Arsip Parquet di S3/R2. */
  arsip?: { dataset: number; terakhir: string | null };
  dataTerakhir?: string | null;
}

export type StatusEksekusi =
  "BERJALAN" | "SUKSES" | "SEBAGIAN" | "GAGAL" | "DILEWATI";

/** Satu run ingestion sebuah sumber (riwayat eksekusi). */
export interface EksekusiSumber {
  /** ID BIGINT eksekusi, string desimal. */
  id: string;
  pemicu: "JADWAL" | "MANUAL" | "CLI" | "DEMO" | "BACKFILL";
  status: StatusEksekusi;
  mulai: string;
  selesai: string | null;
  durasiMs: number | null;
  latensiMs: number | null;
  dokumen: number;
  barisDiambil: number;
  barisDitolak: number;
  galat: string | null;
  /** Alias sumber yang belum dipetakan ke master, dengan jumlah baris. */
  takTerpetakan: { alias: string; baris: number }[];
  /** Alasan baris ditolak karena nilai tidak valid, dengan jumlah baris. */
  tidakValid: { alasan: string; baris: number }[];
  /** Dataset yang datanya sama dengan yang sudah tersimpan. */
  duplikat?: number;
  /** Dataset yang sengaja dilewati, dan sebab pertamanya. */
  dilewati?: number;
  alasan?: string | null;
}

/** Cuplikan payload mentah (bronze) yang terakhir diambil. */
export interface SampelSumber {
  /** ID BIGINT data mentah, string desimal. */
  id: string;
  kunci: string;
  diambilPada: string;
  ukuran: number;
  cuplikan: string;
}

export interface PenggunaRow {
  id: string;
  nama: string;
  email: string;
  role: import("@/lib/rbac/roles").Role;
  lembaga: string;
  wilayah: string;
  status: "AKTIF" | "NONAKTIF" | "MENUNGGU";
  mfa: boolean;
  terakhirMasuk: string;
  /** Akhir kunci login (ISO 8601) bila akun sedang terkunci karena percobaan gagal berulang; kosong bila tidak. */
  terkunciSampai?: string;
  /** Waktu akun dibuat (ISO 8601); kosong pada data mock. */
  dibuatPada?: string;
}

export interface AuditRow {
  id: string;
  waktu: string;
  aktor: string;
  peran: string;
  aksi: string;
  entitas: string;
  entitasId: string;
  hasil: "BERHASIL" | "GAGAL" | "DITOLAK";
  ip: string;
}

/** Satu bidang yang berbeda antara keadaan sebelum dan sesudah aksi. */
export interface AuditPerubahan {
  path: string;
  jenis: "DITAMBAH" | "DIUBAH" | "DIHAPUS";
  sebelum?: unknown;
  sesudah?: unknown;
}

/** Entri audit lengkap (`GET /v1/audit/:id`). */
export interface AuditDetail extends AuditRow {
  userAgent: string;
  correlationId: string;
  email: string;
  metadata?: Record<string, unknown>;
  perubahan: AuditPerubahan[];
}

/** Hasil satu verifikasi rantai hash audit: VALID utuh, RUSAK terdeteksi perubahan, GAGAL verifikasinya sendiri galat. */
export type AuditIntegritasStatus = "VALID" | "RUSAK" | "GAGAL";

/** Baris pertama yang ditemukan melanggar rantai hash. */
export interface AuditMasalah {
  id: string;
  /** ISI_BERUBAH | RANTAI_PUTUS | ARSIP_TIDAK_COCOK; nilai yang belum dikenal diteruskan apa adanya. */
  jenis: string;
  keterangan: string;
}

/** Satu putaran verifikasi rantai hash (terjadwal atau manual). */
export interface AuditVerifikasi {
  id: string;
  mulai: string;
  selesai?: string;
  pemicu: "JADWAL" | "MANUAL";
  status: AuditIntegritasStatus;
  jumlahBaris: number;
  jumlahMasalah: number;
  idAwal?: string;
  idAkhir?: string;
  /** Hash SHA-256 baris terakhir yang diverifikasi (64 heksadesimal). */
  hashAkhir?: string;
  masalahPertama?: AuditMasalah;
  /** Pesan galat untuk status GAGAL. */
  keterangan?: string;
}

/** Partisi bulanan tabel audit yang masih aktif. */
export interface AuditPartisi {
  nama: string;
  dari: string;
  sampai: string;
  /** Perkiraan perencana kueri; kosong bila tabel belum pernah dianalisis. */
  perkiraanBaris?: number;
}

/** Partisi lama yang sudah dipindahkan ke berkas arsip (cold storage). */
export interface AuditArsip {
  id: string;
  partisi: string;
  dari: string;
  sampai: string;
  jumlahBaris: number;
  idPertama: string;
  idTerakhir: string;
  berkas: string;
  sha256: string;
  diarsipkanPada: string;
}

/** Status integritas audit trail (`GET /v1/audit/integritas`). */
export interface AuditIntegritas {
  /** Kosong bila verifikasi belum pernah berjalan. */
  verifikasiTerakhir: AuditVerifikasi | null;
  /** Terbaru dulu. */
  partisi: AuditPartisi[];
  /** Terbaru dulu; biasanya kosong. */
  arsip: AuditArsip[];
}

export interface PolicyBrief {
  /** UUID brief. Tautan memakai id; teks untuk manusia memakai `kode ?? id`. */
  id: string;
  /** Kode tampilan PB-YYYY-MM (satu brief per periode); juga diterima API sebagai alias id. */
  kode?: string;
  periode: string;
  judul: string;
  /** DIPROSES = draf sedang disusun di server; GAGAL = penyusunan gagal dan dapat diulang. */
  status:
    "DIPROSES" | "GAGAL" | "DRAF" | "TELAAH" | "DISETUJUI" | "DIDISTRIBUSIKAN";
  disusunOleh: string;
  diperbarui: string;
  jumlahRekomendasi: number;
  halaman: number;
  /** Ada pada brief dari API; mode mock tidak mengisinya. */
  ringkasan?: string;
  /** Asal narasi (LLM, templat, atau data demo) dan label yang wajib tampil bersama isinya. */
  sumberNarasi?: "LLM" | "TEMPLAT" | "DEMO";
  labelDraf?: string;
}

export interface TugasLapangan {
  /** ID BIGINT dari API, string angka tak bermakna ("42"); dipakai untuk tautan dan aksi massal. */
  id: string;
  /** Kode tampilan (ID lama, mis. TGS-mahasiswa_1-1); kosong untuk tugas baru. Teks untuk manusia: `kode ?? id`. */
  kode?: string;
  judul: string;
  pasarId: string;
  pasarNama: string;
  komoditas: string[];
  tenggat: string;
  status: "BELUM" | "BERJALAN" | "SELESAI" | "TERLAMBAT";
  target: number;
  terisi: number;
  tipe: TipeHarga;
}

export interface MasterKomoditasRow {
  id: string;
  kode: string;
  nama: string;
  kategori: string;
  satuan: string;
  hargaAcuan: number;
  pilot: boolean;
  shelfLifeHari: number;
  versi: number;
  status: "AKTIF" | "MENUNGGU_PERSETUJUAN" | "DIARSIPKAN";
}

export interface MasterWilayahRow {
  id: string;
  kode: string;
  /** Label ringkas, mis. "Kab. Aceh Besar" atau "Kota Langsa". */
  nama: string;
  ibukota: string;
  lat: number;
  lng: number;
}

export interface MasterPasarRow {
  id: string;
  kode?: string;
  nama: string;
  /** Label kabupaten/kota pemilik pasar. */
  kabupaten: string;
  kabupatenKode: string;
  lat: number;
  lng: number;
  radiusMeter: number;
  aktif: boolean;
  kecamatanKode: string | null;
  kecamatanNama: string | null;
  versi: number;
}

/**
 * Asal angka dashboard eksekutif; "DEMO" = data contoh, bukan angka resmi. `DINAS` = Dinas Pangan / Distanbun Aceh,
 * `BPKA` = Badan Pengelolaan Keuangan Aceh (keduanya masuk lewat impor data resmi).
 */
export type SumberAngka =
  /** Produksi tahunan BPS dibagi dua belas, selama neraca pangan resmi belum diimpor. */
  | "PERKIRAAN"
  | "BPS"
  | "BI"
  | "DJPB"
  | "BAPANAS"
  | "DINAS"
  | "BPKA"
  | "DEMO";

/** Satu layar eksekutif. Blok null = datanya belum ada (fiskal juga null tanpa izin `fiskal.lihat`). */
export interface RingkasanEksekutif {
  /** Benar bila ada angka contoh di salah satu blok; UI wajib menampilkan label demo. */
  demo: boolean;
  inflasi: {
    /** Bulan data, ISO lokal (siang hari agar aman dari pergeseran zona waktu). */
    periode: string;
    sumber: SumberAngka;
    /** Waktu angka masuk ke sistem (ISO), untuk label "data per tanggal/jam". */
    diimporPada: string;
    /** y-on-y atau y-to-d dihitung dari IHK BPS karena BPS belum mengisi tabelnya. */
    turunan?: boolean;
    yoy: number;
    mtm: number;
    ytd: number;
    sasaran: { bawah: number; atas: number };
    seri: { bulan: string; yoy: number }[];
    penyumbang: { nama: string; andil: number }[];
  } | null;
  neraca: {
    periode: string;
    sumber: SumberAngka;
    items: {
      komoditasKode: string;
      nama: string;
      produksi: number;
      kebutuhan: number;
    }[];
  } | null;
  fiskal: {
    sumber: SumberAngka;
    pagu: number;
    realisasi: number;
    skor: number;
    status: "MEMADAI" | "TERBATAS" | "KRITIS";
    perTanggal: string;
    instrumen: { nama: string; pagu: number; realisasi: number }[];
  } | null;
  ews: Record<Severity, number>;
  intervensi: Record<Siklus, { aktif: number; selesai: number }>;
  siklusDominan: Siklus;
  /** Daerah yang harus segera diperbaiki, urut prioritas. Tidak ada pada API lama. */
  prioritas?: PrioritasDaerah[];
  /** Kondisi 23 kabupaten/kota untuk peta dewan pengarah. Tidak ada pada API lama. */
  daerah?: DaerahEksekutif[];
  /** Estimasi dampak paket pemerataan: kab/kota → provinsi → andil nasional. */
  dampakAgregat?: DampakAgregat | null;
  /** Ringkasan aliran redistribusi surplus → defisit. */
  pemerataanRingkas?: PemerataanRingkas | null;
  /** Angka terbit BPS dan DJPK, ditampilkan selama neraca atau ruang fiskal resmi kosong. */
  perkiraan?: PerkiraanEksekutif;
}

/** Produksi beras dibanding konsumsi rumah tangga; bukan neraca resmi. */
export interface PerkiraanBeras {
  tahun: number;
  produksiGkgTon: number;
  produksiBerasTon: number;
  konsumsiKgPerKapitaMinggu: number;
  penduduk: number;
  tahunPenduduk: number;
  konsumsiRumahTanggaTon: number;
  /** Produksi dibagi konsumsi rumah tangga. */
  rasio: number;
  faktorBeras: number;
}

export interface ApbdRingkas {
  tahun: number;
  ruangFiskalPct: number | null;
  serapanBelanjaPct: number | null;
  /** Bulan pertama angka serapan ini muncul; DJPK mengulang laporan terakhir sampai ada yang baru. */
  serapanSejak: string | null;
  perKabupaten: {
    kode: string;
    nama: string;
    ruangFiskalPct: number | null;
    serapanBelanjaPct: number | null;
  }[];
}

export interface PerkiraanEksekutif {
  beras: PerkiraanBeras | null;
  apbd: ApbdRingkas | null;
}

// ── Pemerataan inflasi antardaerah (analisis tetangga) ───────────────

/** `TANPA_DATA`: neraca pasokan belum diisi, jadi statusnya tidak diketahui (bukan "seimbang"). */
export type StatusNeracaDaerah =
  | "SURPLUS"
  | "SEIMBANG"
  | "DEFISIT"
  | "TANPA_DATA";
/** Peran spasial kab/kota menurut Moran's I lokal dan neraca. */
export type KategoriSpasial =
  "EPICENTER" | "TERDAMPAK_RAMBATAN" | "PENYANGGA_SURPLUS" | "NETRAL";
export type ModaAliran = "DARAT" | "LAUT" | "CAMPURAN";
export type JenisLangkahPemerataan =
  | "REDISTRIBUSI"
  | "COLD_STORAGE"
  | "OPERASI_PASAR"
  | "SUBSIDI_ONGKOS"
  | "MITIGASI";
/** Asal angka inflasi daerah: resmi BPS (kota IHK) atau proksi dari harga pangan harian. */
export type MetodeInflasiDaerah = "BPS_RESMI" | "PROKSI_HARGA_PANGAN";

/** Satu aliran redistribusi dari kab/kota surplus ke kab/kota defisit. */
export interface AliranPemerataan {
  asalKode: string;
  asalNama: string;
  tujuanKode: string;
  tujuanNama: string;
  komoditasKode: string;
  komoditasNama: string;
  volumeTon: number;
  jarakKm: number;
  jamTempuh: number;
  biayaRp: number;
  moda: ModaAliran;
  /** Kode kab/kota yang dilalui, dari asal sampai tujuan. */
  jalur: string[];
  /** Garis GeoJSON `[lng, lat]`; kosong bila geometri belum tersedia. */
  koordinat: [number, number][];
}

export interface PrioritasDaerah {
  prioritas: number;
  kabupatenKode: string;
  kabupatenNama: string;
  komoditasKode: string;
  komoditasNama: string;
  tekananInflasiPct: number;
  statusNeraca: StatusNeracaDaerah;
  penyebabUtama: string;
  aksiRekomendasi: string;
  targetPenurunanInflasiPct: number | null;
  estimasiBiayaIntervensi: number | null;
}

export interface DaerahEksekutif {
  kode: string;
  nama: string;
  lat: number;
  lng: number;
  inflasiMtmPct: number | null;
  inflasiYoyPct: number | null;
  andilProvinsiPct: number | null;
  statusNeraca: StatusNeracaDaerah;
  surplusDefisitTon: number;
  komoditasPemicu: string[];
  penyebabRingkas: string[];
  /** 0..100. */
  skorRisiko: number;
  kategoriSpasial: KategoriSpasial;
  metode: MetodeInflasiDaerah;
}

export interface DampakAgregat {
  penurunanInflasiKabPp: { kode: string; pp: number }[];
  penurunanInflasiProvinsiPp: number;
  andilNasionalBps: number;
  asumsi: string[];
}

export interface PemerataanRingkas {
  aliranTeratas: AliranPemerataan[];
  totalVolumeTon: number;
  totalBiayaRp: number;
}

export interface TetanggaPemerataan {
  kode: string;
  nama: string;
  jenis: "DARAT" | "LAUT";
  jamTempuh: number;
  bobot: number;
  statusNeraca: StatusNeracaDaerah;
}

export interface WilayahPemerataan {
  kode: string;
  nama: string;
  lat: number;
  lng: number;
  tekananPct: number;
  inflasiMtmPct: number | null;
  inflasiYoyPct: number | null;
  z: number;
  lagZ: number;
  moranILokal: number;
  kategori: KategoriSpasial;
  skorRambatan: number;
  statusNeraca: StatusNeracaDaerah;
  surplusDefisitTon: number;
  komoditasPemicu: string[];
  penyebab: { kelompok: string; ringkasan: string; bobot: number }[];
  tetangga: TetanggaPemerataan[];
}

export interface LangkahPemerataan {
  jenis: JenisLangkahPemerataan;
  judul: string;
  rincian: string;
  volumeTon: number | null;
  asalKode: string | null;
  jamTempuh: number | null;
  biayaRp: number | null;
}

export interface PaketPemerataan {
  kabupatenKode: string;
  kabupatenNama: string;
  komoditasKode: string;
  komoditasNama: string;
  prioritas: number;
  langkah: LangkahPemerataan[];
  estimasi: { penurunanHargaPct: number; penurunanInflasiKabPp: number };
}

/** Input skenario simulasi pemerataan (semua opsional). */
export interface SkenarioPemerataan {
  komoditasKode?: string;
  /** 0..1. */
  efektivitas?: number;
  maksJamTempuh?: number;
  penyesuaian?: { kabupatenKode: string; ton: number }[];
  gangguanTambahan?: string[];
}

export interface AnalisisPemerataan {
  periode: string;
  dibuatPada: string;
  /** Keterangan metode per aspek (tekanan, bobot wilayah, bobot komoditas, elastisitas). */
  metode: { kunci: string; nilai: string }[];
  asumsi: string[];
  moranGlobal: {
    nilai: number;
    z: number;
    pKira: number;
    interpretasi: string;
  } | null;
  wilayah: WilayahPemerataan[];
  aliran: AliranPemerataan[];
  paket: PaketPemerataan[];
  dampak: {
    perKabupaten: { kode: string; penurunanInflasiPp: number }[];
    provinsiPp: number;
    nasionalBps: number;
    catatan: string;
  };
  /** Hanya pada hasil simulasi: input yang benar-benar dipakai server. */
  skenario?: SkenarioPemerataan | null;
}

export interface FaktorXai {
  nama: string;
  kontribusi: number; // poin persen terhadap perubahan harga proyeksi
  detail: string;
}

export interface ProyeksiXai {
  komoditasKode: string;
  nama: string;
  horizonHari: number;
  /** Null bila harga nyata terakhir belum tercatat, begitu pula `interval` dan `hargaKini`. */
  perubahanPct: number | null;
  interval: [number, number] | null;
  hargaKini: number | null;
  seri: {
    tanggal: string;
    aktual?: number;
    proyeksi?: number;
    rentang?: [number, number];
  }[];
  faktor: FaktorXai[];
  narasi: string;
  model: { nama: string; versi: string; mape: number | null; dilatih: string };
  rekomendasi: string[];
  /** True bila proyeksi berasal dari data contoh seed, bukan model sungguhan. */
  demo?: boolean;
}
