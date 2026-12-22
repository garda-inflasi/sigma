/**
 * Ekspor proyeksi satu komoditas: unduh CSV dari `GET /v1/prediksi/{kode}/export`
 * (seri riwayat aktual dan jalur proyeksi, dibuat server). Mode mock tidak punya berkas server.
 */

import { API_BASE, ApiError, MODE_MOCK } from "./client";
import { fetchSesi } from "@/lib/auth/sesi-client";

/** Nama berkas unduhan; sama dengan yang dikirim server. */
export function namaBerkasProyeksi(komoditasKode: string): string {
  return `proyeksi_${komoditasKode}.csv`;
}

/** Alamat ekspor; tanpa `kabupaten` server memakai Kota Banda Aceh. */
export function urlEksporProyeksi(
  komoditasKode: string,
  kabupaten?: string,
): string {
  const kab = kabupaten ? `?kabupaten=${encodeURIComponent(kabupaten)}` : "";
  return `${API_BASE}/v1/prediksi/${encodeURIComponent(komoditasKode)}/export${kab}`;
}

/** Mengunduh proyeksi komoditas (14 hari) di kab/kota terpilih dan memicu simpan berkas. */
export async function unduhProyeksiCsv(
  komoditasKode: string,
  kabupaten?: string,
): Promise<void> {
  if (MODE_MOCK)
    throw new Error("Unduhan proyeksi tersedia setelah backend aktif.");
  const res = await fetchSesi(urlEksporProyeksi(komoditasKode, kabupaten), {
    credentials: "include",
    headers: { Accept: "text/csv" },
  });
  if (!res.ok) {
    let pesan = `Unduhan gagal (${res.status})`;
    try {
      const payload = (await res.json()) as { message?: string };
      pesan = payload.message ?? pesan;
    } catch {}
    throw new ApiError(res.status, pesan);
  }
  const url = URL.createObjectURL(await res.blob());
  const a = Object.assign(document.createElement("a"), {
    href: url,
    download: namaBerkasProyeksi(komoditasKode),
  });
  a.click();
  URL.revokeObjectURL(url);
}
