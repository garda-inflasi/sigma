/** Pembuat data uji Kalender Aceh; hanya diimpor berkas tes. Isinya sengaja bukan peristiwa sungguhan. */
import type { Peristiwa, PeristiwaDetail } from "@/lib/api/kalender";

export const contohPeristiwa = (sisip: Partial<Peristiwa> = {}): Peristiwa => ({
  id: "p-1",
  kode: "UJI-2026",
  seri_kode: "UJI",
  nama: "Peristiwa uji",
  deskripsi: "",
  kategori: "TRADISI",
  hari_libur: false,
  tanggal_mulai: "2026-12-10",
  tanggal_selesai: "2026-12-11",
  tanggal_hijriah: null,
  kepastian: "DITETAPKAN",
  diketahui_pada: "2026-01-01",
  cakupan: "PROVINSI",
  kabupaten: [],
  komoditas: [],
  regulasi: null,
  url_sumber: null,
  catatan: "",
  status: "DISETUJUI",
  versi: 3,
  asal: "MANUAL",
  menggantikan_id: null,
  revisi_terbuka_id: null,
  diajukan_oleh: null,
  diajukan_pada: null,
  diputuskan_oleh: null,
  diputuskan_pada: null,
  alasan: null,
  dibuat_pada: "2026-01-01T00:00:00Z",
  diperbarui_pada: "2026-01-01T00:00:00Z",
  bencana: null,
  ...sisip,
});

export const contohDetail = (
  sisip: Partial<PeristiwaDetail> = {},
): PeristiwaDetail => ({
  ...contohPeristiwa(),
  sebelumnya: null,
  fase: [],
  gangguan_jalan: [],
  siklus_ml: { jumlah: 0, terakhir: null },
  ...sisip,
});
