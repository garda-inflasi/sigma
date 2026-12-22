/**
 * Membaca berkas impor data resmi di browser: CSV (koma atau titik koma, kutip, baris baru di dalam sel, BOM) dan
 * XLSX (lembar pertama, lewat `read-excel-file`) menjadi baris `{ kolom: teks }`. Header dinormalkan sama seperti
 * API (trim, huruf kecil, spasi/tanda hubung → `_`). Tidak memvalidasi isi sel: itu tugas API.
 */

/** Satu baris data: nama kolom ternormal → teks sel (sudah di-trim; sel kosong = ""). */
export type BarisBerkas = Record<string, string>;

/** Batas API per impor. */
export const MAKS_BARIS_IMPOR = 5000;
/** Batas ukuran berkas yang dibaca di browser. */
export const MAKS_BYTE_BERKAS = 5 * 1024 * 1024;
/** Batas badan permintaan API (JSON). */
export const MAKS_BYTE_PERMINTAAN = 2 * 1024 * 1024;

const BOM = "\uFEFF";
const ANGKA_ID = new Intl.NumberFormat("id-ID");

/** Galat berkas yang pesannya aman ditampilkan apa adanya ke pengguna. */
export class GalatBerkas extends Error {}

/** `" Wilayah Kode "` → `wilayah_kode`; `"Inflasi-YoY"` → `inflasi_yoy`. */
export function normalisasiHeader(header: string): string {
  return header
    .replace(/[\u200B-\u200D\uFEFF]/g, "")
    .trim()
    .toLowerCase()
    .replace(/[\s-]+/g, "_");
}

/** Pemisah kolom CSV dari baris pertama (di luar kutip): titik koma bila lebih banyak dari koma, selain itu koma. */
export function deteksiPemisah(teks: string): "," | ";" {
  let koma = 0;
  let titikKoma = 0;
  let kutip = false;
  for (const c of teks) {
    if (c === '"') kutip = !kutip;
    else if (kutip) continue;
    else if (c === "\n" || c === "\r") break;
    else if (c === ",") koma++;
    else if (c === ";") titikKoma++;
  }
  return titikKoma > koma ? ";" : ",";
}

/**
 * Mengurai teks CSV menjadi matriks sel (belum di-trim). Mendukung BOM, baris `sep=;` dari Excel, CRLF/LF/CR, sel
 * berkutip dengan `""` sebagai kutip literal dan baris baru di dalamnya. Kutip yang tidak ditutup adalah galat.
 */
export function uraiCsv(teks: string, pemisah?: "," | ";"): string[][] {
  let s = teks.startsWith(BOM) ? teks.slice(1) : teks;
  const arahan = /^sep=([,;])[ \t]*(\r\n|\n|\r)/i.exec(s);
  if (arahan) {
    pemisah ??= arahan[1] as "," | ";";
    s = s.slice(arahan[0].length);
  }
  const sep = pemisah ?? deteksiPemisah(s);
  const matriks: string[][] = [];
  let rekaman: string[] = [];
  let sel = "";
  let kutip = false;
  let barisKutip = 0;

  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (kutip) {
      if (c !== '"') sel += c;
      else if (s[i + 1] === '"') {
        sel += '"';
        i++;
      } else kutip = false;
    } else if (c === '"' && sel.trim() === "") {
      sel = "";
      kutip = true;
      barisKutip = matriks.length + 1;
    } else if (c === sep) {
      rekaman.push(sel);
      sel = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && s[i + 1] === "\n") i++;
      rekaman.push(sel);
      matriks.push(rekaman);
      rekaman = [];
      sel = "";
    } else {
      sel += c;
    }
  }
  if (kutip) {
    throw new GalatBerkas(
      `Tanda kutip (") yang dibuka pada baris ${barisKutip} tidak ditutup. Periksa sel yang berisi tanda kutip.`,
    );
  }
  if (sel !== "" || rekaman.length > 0) {
    rekaman.push(sel);
    matriks.push(rekaman);
  }
  return matriks;
}

/** Nilai sel XLSX dari `read-excel-file` (angka dibaca sebagai teks lewat `parseNumber`). */
export type SelXlsx = string | number | boolean | Date | null | undefined;

/**
 * Angka XLSX disimpan dengan presisi biner penuh (`0.30000000000000004`); Excel menampilkannya dengan 15 digit
 * bermakna. Teks angka yang lebih panjang dirapikan ke 15 digit seperti yang terlihat di spreadsheet.
 */
export function rapikanAngkaXlsx(teks: string): string {
  if (!/^-?\d+(\.\d+)?(e[+-]?\d+)?$/i.test(teks)) return teks;
  const digit = teks
    .replace(/^-/, "")
    .replace(/e.*$/i, "")
    .replace(".", "")
    .replace(/^0+/, "");
  if (digit.length <= 15 && !/e/i.test(teks)) return teks;
  const n = Number(Number(teks).toPrecision(15));
  if (!Number.isFinite(n)) return teks;
  const hasil = String(n);
  // Angka sangat besar/kecil ditulis JS dengan eksponen; biarkan API yang menilai teks aslinya.
  return /e/i.test(hasil) ? teks : hasil;
}

/** Sel XLSX → teks: tanggal → `YYYY-MM-DD` (UTC, seperti yang dibaca dari berkas), angka → teksnya. */
export function selXlsxKeTeks(v: SelXlsx): string {
  if (v === null || v === undefined) return "";
  if (v instanceof Date)
    return Number.isNaN(v.getTime()) ? "" : v.toISOString().slice(0, 10);
  if (typeof v === "boolean") return v ? "TRUE" : "FALSE";
  if (typeof v === "number")
    return Number.isFinite(v) ? rapikanAngkaXlsx(String(v)) : "";
  return rapikanAngkaXlsx(v.trim());
}

/** Membaca lembar pertama XLSX menjadi matriks teks. Pustaka dimuat saat dibutuhkan saja. */
export async function bacaXlsx(berkas: Blob): Promise<string[][]> {
  const { readSheet } = await import("read-excel-file/browser");
  let data: SelXlsx[][];
  try {
    // Tanpa worker: CSP aplikasi tidak mengizinkan worker dari blob:. Angka tetap teks agar tidak kehilangan presisi.
    data = await readSheet(berkas, {
      parseNumber: (teks: string) => teks,
      worker: false,
    });
  } catch {
    throw new GalatBerkas(
      "Berkas XLSX tidak dapat dibaca. Pastikan formatnya .xlsx (bukan .xls lama) dan tidak dikunci kata sandi.",
    );
  }
  return data.map((baris) => baris.map(selXlsxKeTeks));
}

export interface SpesifikasiKolom {
  wajib: readonly string[];
  opsional: readonly string[];
}

export type HasilBacaBerkas =
  | {
      ok: true;
      namaBerkas: string;
      baris: BarisBerkas[];
      /** Kolom di berkas yang tidak dikenal jenis ini; tidak dikirim. */
      kolomDiabaikan: string[];
    }
  | { ok: false; pesan: string };

const kosong = (rekaman: readonly string[]) =>
  rekaman.every((c) => c.trim() === "");

/**
 * Matriks sel → baris berkunci kolom. Baris 1 wajib header (nomor baris API: baris data pertama = 2), jadi baris
 * kosong di tengah tetap dikirim agar nomornya cocok dengan spreadsheet; hanya baris kosong di akhir yang dibuang.
 */
export function susunBaris(
  matriks: readonly (readonly string[])[],
  spek: SpesifikasiKolom,
):
  | { ok: true; baris: BarisBerkas[]; kolomDiabaikan: string[] }
  | { ok: false; pesan: string } {
  if (matriks.length === 0 || kosong(matriks[0])) {
    return {
      ok: false,
      pesan:
        "Baris 1 harus berisi nama kolom (header). Unduh templat untuk melihat formatnya.",
    };
  }
  const header = matriks[0].map(normalisasiHeader);
  const terisi = header.filter(Boolean);
  const ganda = [...new Set(terisi.filter((h, i) => terisi.indexOf(h) !== i))];
  if (ganda.length > 0)
    return { ok: false, pesan: `Kolom ganda di header: ${ganda.join(", ")}.` };

  const kurang = spek.wajib.filter((k) => !header.includes(k));
  if (kurang.length > 0) {
    return {
      ok: false,
      pesan: `Kolom wajib tidak ada: ${kurang.join(", ")}. Header terbaca: ${terisi.join(", ") || "(kosong)"}.`,
    };
  }

  let akhir = matriks.length;
  while (akhir > 1 && kosong(matriks[akhir - 1])) akhir--;
  const data = matriks.slice(1, akhir);
  if (data.length === 0)
    return {
      ok: false,
      pesan: "Berkas tidak berisi baris data di bawah header.",
    };
  if (data.length > MAKS_BARIS_IMPOR) {
    return {
      ok: false,
      pesan: `Berkas berisi ${ANGKA_ID.format(data.length)} baris data; maksimal ${ANGKA_ID.format(MAKS_BARIS_IMPOR)} baris per impor. Pecah menjadi beberapa berkas.`,
    };
  }

  const dikenal = [...spek.wajib, ...spek.opsional];
  const indeks = dikenal
    .map((k) => [k, header.indexOf(k)] as const)
    .filter(([, i]) => i >= 0);
  const baris = data.map((rekaman) =>
    Object.fromEntries(indeks.map(([k, i]) => [k, (rekaman[i] ?? "").trim()])),
  );
  return {
    ok: true,
    baris,
    kolomDiabaikan: terisi.filter((h) => !dikenal.includes(h)),
  };
}

/** Jenis berkas dari namanya; null bila tidak didukung. */
export function jenisBerkas(nama: string): "csv" | "xlsx" | null {
  const m = /\.(csv|xlsx)$/i.exec(nama.trim());
  return m ? (m[1].toLowerCase() as "csv" | "xlsx") : null;
}

/** Membaca berkas pilihan pengguna sampai menjadi baris siap kirim, atau pesan yang menjelaskan masalahnya. */
export async function bacaBerkasImpor(
  berkas: File,
  spek: SpesifikasiKolom,
): Promise<HasilBacaBerkas> {
  const jenis = jenisBerkas(berkas.name);
  if (!jenis) {
    return {
      ok: false,
      pesan: /\.xls$/i.test(berkas.name)
        ? "Format .xls lama tidak didukung. Simpan ulang sebagai .xlsx atau CSV."
        : "Pilih berkas .csv atau .xlsx.",
    };
  }
  if (berkas.size === 0) return { ok: false, pesan: "Berkas kosong." };
  if (berkas.size > MAKS_BYTE_BERKAS) {
    return {
      ok: false,
      pesan: `Berkas terlalu besar (maksimal ${MAKS_BYTE_BERKAS / 1024 / 1024} MB).`,
    };
  }
  try {
    const matriks =
      jenis === "csv" ? uraiCsv(await berkas.text()) : await bacaXlsx(berkas);
    const hasil = susunBaris(matriks, spek);
    return hasil.ok ? { ...hasil, namaBerkas: berkas.name } : hasil;
  } catch (err) {
    return {
      ok: false,
      pesan:
        err instanceof GalatBerkas
          ? err.message
          : "Berkas tidak dapat dibaca. Simpan ulang sebagai CSV UTF-8 atau .xlsx.",
    };
  }
}

/** Ukuran badan JSON dalam byte (UTF-8), untuk dicek terhadap batas API sebelum dikirim. */
export function ukuranJson(nilai: unknown): number {
  return new TextEncoder().encode(JSON.stringify(nilai)).length;
}

/**
 * Templat CSV satu jenis: header dan satu baris contoh, pemisah titik koma dan BOM supaya terbuka per kolom di
 * Excel berlokal Indonesia (desimal koma diterima API).
 */
export function templatCsv(
  kolom: readonly string[],
  contoh: Readonly<Record<string, string>>,
): string {
  const esc = (v: string) =>
    /[;"\r\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v;
  return `${BOM}${kolom.map(esc).join(";")}\r\n${kolom.map((k) => esc(contoh[k] ?? "")).join(";")}\r\n`;
}
