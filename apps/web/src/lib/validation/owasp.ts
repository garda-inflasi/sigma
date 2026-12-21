import { z } from "zod";

/**
 * Helper validasi input OWASP ASVS L2 bersama untuk BFF Route Handlers & form klien.
 * Menolak byte NUL, karakter kontrol ASCII, Unicode bidi override / zero-width,
 * CRLF pada single-line, serta tag HTML/skema skrip berbahaya pada field teks biasa.
 */

const UNSAFE_UNICODE_RE = /[\u200B-\u200F\u202A-\u202E\u2066-\u2069\u2028\u2029\uFEFF]/;
// eslint-disable-next-line no-control-regex
const CONTROL_SINGLE_LINE_RE = /[\x00-\x1F\x7F]/;
// eslint-disable-next-line no-control-regex
const CONTROL_MULTILINE_RE = /[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]/;
const DANGEROUS_SCHEME_RE = /(?:javascript|vbscript):|data:(?:text\/html|image\/svg\+xml)/i;
const DANGEROUS_HTML_RE = /<(?:script|iframe|object|embed|svg)\b|on(?:error|load)\s*=/i;
const SAFE_NAME_RE = /^[\p{L}\p{N}\s.,\-'()&/]+$/u;
const SAFE_CODE_RE = /^[A-Za-z0-9._-]+$/;
const SAFE_EMAIL_RE = /^[a-z0-9._+-]+@[a-z0-9.-]+\.[a-z]{2,}$/;
const SAFE_ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/;
const SAFE_UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const CSV_FORMULA_PREFIX_RE = /^\s*[=+\-@\t\r]/;

export function hasUnsafeChars(value: string, allowMultiline = false): boolean {
  if (UNSAFE_UNICODE_RE.test(value)) return true;
  return allowMultiline ? CONTROL_MULTILINE_RE.test(value) : CONTROL_SINGLE_LINE_RE.test(value);
}

export function hasMarkupOrScript(value: string): boolean {
  return value.includes("<") || value.includes(">") || DANGEROUS_SCHEME_RE.test(value);
}

export function hasCsvFormulaPrefix(value: string): boolean {
  return CSV_FORMULA_PREFIX_RE.test(value);
}

/** Netralkan awalan formula spreadsheet (CWE-1236) dan hapus karakter tersembunyi/NUL. */
export function sanitizeCsvCell(raw: string): string {
  const cleaned = raw.replace(/\0/g, "").replace(/[\u200B-\u200F\u202A-\u202E\u2066-\u2069\u2028\u2029\uFEFF]/g, "");
  return /^[=+\-@\t\r]/.test(cleaned) ? `'${cleaned}` : cleaned;
}

export function safeSingleLine(max: number, min = 1, label = "Input") {
  return z
    .string()
    .transform((v) => v.trim())
    .refine((v) => !hasUnsafeChars(v, false), {
      message: `${label} mengandung karakter kontrol/baris baru/Unicode yang tidak diizinkan`,
    })
    .refine((v) => !hasMarkupOrScript(v), {
      message: `${label} tidak boleh mengandung tag HTML atau skema skrip`,
    })
    .refine((v) => v.length >= min, {
      message: `${label} minimal ${min} karakter`,
    })
    .refine((v) => v.length <= max, {
      message: `${label} maksimal ${max} karakter`,
    });
}

export function safeMultiline(max: number, min = 0, label = "Teks", allowMarkdownAngles = false) {
  return z
    .string()
    .transform((v) => v.trim())
    .refine((v) => !hasUnsafeChars(v, true), {
      message: `${label} mengandung karakter kontrol/Unicode yang tidak diizinkan`,
    })
    .refine(
      (v) =>
        allowMarkdownAngles
          ? !DANGEROUS_HTML_RE.test(v) && !DANGEROUS_SCHEME_RE.test(v)
          : !hasMarkupOrScript(v),
      {
        message: `${label} mengandung tag HTML atau skrip yang tidak diizinkan`,
      },
    )
    .refine((v) => v.length >= min, {
      message: `${label} minimal ${min} karakter`,
    })
    .refine((v) => v.length <= max, {
      message: `${label} maksimal ${max} karakter`,
    });
}

export function safeName(max = 120, label = "Nama") {
  return safeSingleLine(max, 1, label).refine((v) => SAFE_NAME_RE.test(v), {
    message: `${label} hanya boleh berisi huruf, angka, spasi, dan tanda baca umum`,
  });
}

export function safeCode(max = 64, min = 1, label = "Kode") {
  return safeSingleLine(max, min, label).refine(
    (v) => SAFE_CODE_RE.test(v) && !v.includes(".."),
    {
      message: `${label} hanya boleh berisi huruf, angka, titik, garis bawah, atau tanda hubung`,
    },
  );
}

export const safeEmail = z
  .string()
  .transform((v) => v.trim().toLowerCase())
  .refine((v) => !hasUnsafeChars(v, false) && !hasMarkupOrScript(v), {
    message: "Email mengandung karakter tidak diizinkan",
  })
  .refine((v) => v.length > 0 && v.length <= 254 && !v.includes("..") && SAFE_EMAIL_RE.test(v), {
    message: "Format email tidak valid",
  });

export const safePhoneE164 = z
  .string()
  .transform((v) => v.trim().replace(/[\s-]/g, ""))
  .refine((v) => !hasUnsafeChars(v, false), {
    message: "Nomor telepon mengandung karakter tidak diizinkan",
  })
  .refine((v) => /^\+?\d{8,15}$/.test(v), {
    message: "Nomor telepon harus berisi 8 hingga 15 digit (opsional awalan '+')",
  });

export function safePositiveInt(max = 1_000_000_000, label = "Angka") {
  return z
    .number()
    .int(`${label} harus berupa bilangan bulat`)
    .min(1, `${label} minimal 1`)
    .max(max, `${label} maksimal ${max}`);
}

export const safePriceIdr = z
  .number()
  .finite("Harga harus berupa angka valid")
  .int("Harga harus berupa bilangan bulat Rupiah")
  .min(100, "Harga minimal Rp 100")
  .max(50_000_000, "Harga maksimal Rp 50.000.000");

export const safeDateIso = z
  .string()
  .transform((v) => v.trim())
  .refine((v) => !hasUnsafeChars(v, false) && SAFE_ISO_DATE_RE.test(v), {
    message: "Tanggal harus berformat YYYY-MM-DD",
  })
  .refine((v) => {
    const d = new Date(`${v}T00:00:00Z`);
    return !Number.isNaN(d.getTime()) && d.toISOString().slice(0, 10) === v;
  }, "Tanggal kalender tidak valid");

export const safeUuid = z
  .string()
  .transform((v) => v.trim().toLowerCase())
  .refine((v) => !hasUnsafeChars(v, false) && SAFE_UUID_RE.test(v), {
    message: "Format UUID tidak valid",
  });

export function safeHttpUrl(httpsOnly = false, label = "URL") {
  return z
    .string()
    .transform((v) => v.trim())
    .refine((v) => !hasUnsafeChars(v, false) && !v.includes("<") && !v.includes(">"), {
      message: `${label} mengandung karakter tidak diizinkan`,
    })
    .refine((v) => v.length > 0 && v.length <= 2048, {
      message: `${label} wajib diisi dan maksimal 2048 karakter`,
    })
    .refine((v) => {
      try {
        const u = new URL(v);
        if (u.username || u.password) return false;
        return httpsOnly ? u.protocol === "https:" : u.protocol === "https:" || u.protocol === "http:";
      } catch {
        return false;
      }
    }, `${label} harus berupa URL ${httpsOnly ? "HTTPS" : "HTTP/HTTPS"} valid tanpa kredensial tertanam`);
}
