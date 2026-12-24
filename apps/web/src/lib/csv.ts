import { hariIniWib } from "@/lib/ml/forecast";
import { sanitizeCsvCell } from "@/lib/validation/owasp";

/** Ekspor CSV di sisi klien (UTF-8 BOM agar terbaca benar di Excel berlokal Indonesia + anti formula injection). */
export function exportCsv<T>(rows: T[], kolom: { header: string; value: (r: T) => string | number | null | undefined }[], namaFile: string) {
  const esc = (v: unknown) => {
    const raw = v == null ? "" : String(v);
    const s = sanitizeCsvCell(raw);
    return /[;"\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
  };
  const lines = [kolom.map((k) => esc(k.header)).join(";"), ...rows.map((r) => kolom.map((k) => esc(k.value(r))).join(";"))];
  const blob = new Blob(["\ufeff" + lines.join("\n")], { type: "text/csv;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = Object.assign(document.createElement("a"), { href: url, download: `${namaFile}-${hariIniWib()}.csv` });
  a.click();
  URL.revokeObjectURL(url);
}
