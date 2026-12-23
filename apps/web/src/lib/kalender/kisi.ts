/** Hitungan tanggal Kalender Aceh. Semua tanggal `YYYY-MM-DD` dan dihitung dalam UTC, jadi bebas zona waktu. */

const HARI_MS = 86_400_000;

const ms = (iso: string) => Date.parse(`${iso.slice(0, 10)}T00:00:00Z`);
const iso = (t: number) => new Date(t).toISOString().slice(0, 10);

export const tambahHari = (tanggal: string, n: number) =>
  iso(ms(tanggal) + n * HARI_MS);

/** Jumlah hari dari `a` ke `b` (negatif bila `b` lebih awal). */
export const selisihHari = (a: string, b: string) =>
  Math.round((ms(b) - ms(a)) / HARI_MS);

/** Senin = 0 … Minggu = 6. */
export const hariKe = (tanggal: string) =>
  (new Date(ms(tanggal)).getUTCDay() + 6) % 7;

/** Tanggal yang sama di bulan lain; dipotong ke hari terakhir bila bulannya lebih pendek. */
export function tambahBulan(tanggal: string, n: number): string {
  const [t, b, h] = tanggal.split("-").map(Number);
  const akhir = new Date(Date.UTC(t, b - 1 + n + 1, 0)).getUTCDate();
  return iso(Date.UTC(t, b - 1 + n, Math.min(h, akhir)));
}

/** Minggu-minggu (Senin–Minggu) yang memuat bulan `bulan` (1–12). */
export function kisiBulan(tahun: number, bulan: number): string[][] {
  const awal = iso(Date.UTC(tahun, bulan - 1, 1));
  const akhir = iso(Date.UTC(tahun, bulan, 0));
  const minggu: string[][] = [];
  for (
    let h = tambahHari(awal, -hariKe(awal));
    h <= akhir;
    h = tambahHari(h, 7)
  )
    minggu.push(Array.from({ length: 7 }, (_, i) => tambahHari(h, i)));
  return minggu;
}

/** Rentang tanggal; `tanggal_selesai` null = masih berlangsung. */
export interface Rentang {
  tanggal_mulai: string;
  tanggal_selesai: string | null;
}

export const beririsan = (r: Rentang, dari: string, sampai: string) =>
  r.tanggal_mulai <= sampai &&
  (r.tanggal_selesai === null || r.tanggal_selesai >= dari);

/** Bagian rentang yang jatuh di dalam jendela; null bila tidak beririsan. */
export function potongRentang(
  r: Rentang,
  dari: string,
  sampai: string,
): { dari: string; sampai: string } | null {
  if (!beririsan(r, dari, sampai)) return null;
  return {
    dari: r.tanggal_mulai > dari ? r.tanggal_mulai : dari,
    sampai:
      r.tanggal_selesai !== null && r.tanggal_selesai < sampai
        ? r.tanggal_selesai
        : sampai,
  };
}

export const peristiwaPada = <T extends Rentang>(
  daftar: readonly T[],
  tanggal: string,
): T[] => daftar.filter((p) => beririsan(p, tanggal, tanggal));

/**
 * Tujuan fokus di kisi kalender: panah ±1 hari/±1 minggu, Home/End awal/akhir minggu, PageUp/PageDown bulan.
 * null = tombol lain.
 */
export function pindahFokus(tanggal: string, tombol: string): string | null {
  switch (tombol) {
    case "ArrowLeft":
      return tambahHari(tanggal, -1);
    case "ArrowRight":
      return tambahHari(tanggal, 1);
    case "ArrowUp":
      return tambahHari(tanggal, -7);
    case "ArrowDown":
      return tambahHari(tanggal, 7);
    case "Home":
      return tambahHari(tanggal, -hariKe(tanggal));
    case "End":
      return tambahHari(tanggal, 6 - hariKe(tanggal));
    case "PageUp":
      return tambahBulan(tanggal, -1);
    case "PageDown":
      return tambahBulan(tanggal, 1);
    default:
      return null;
  }
}

/** Letak satu rentang pada linimasa, dalam persen. */
export function letakBatang(
  r: Rentang,
  dari: string,
  sampai: string,
): { kiri: number; lebar: number } | null {
  const p = potongRentang(r, dari, sampai);
  if (!p) return null;
  const total = selisihHari(dari, sampai) + 1;
  return {
    kiri: (selisihHari(dari, p.dari) / total) * 100,
    lebar: ((selisihHari(p.dari, p.sampai) + 1) / total) * 100,
  };
}
