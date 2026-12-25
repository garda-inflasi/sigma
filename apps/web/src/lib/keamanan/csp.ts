/** Header permintaan yang membawa nonce dari middleware ke layout akar. */
export const HEADER_NONCE = "x-nonce";

const PENYIMPANAN_FOTO = "https://*.r2.cloudflarestorage.com";

/**
 * Content-Security-Policy untuk halaman. Skrip inline hanya jalan dengan nonce permintaan ini; Next.js membaca nonce
 * dari header yang sama dan memasangnya pada skripnya sendiri. Gaya inline tetap diizinkan karena Leaflet, Recharts, dan
 * Motion menulis atribut `style`, yang tidak bisa diberi nonce.
 */
export function susunCsp(
  nonce: string,
  pengembangan = process.env.NODE_ENV === "development",
): string {
  return [
    "default-src 'self'",
    // `next dev` memakai eval dan WebSocket; build produksi tidak.
    `script-src 'self' 'nonce-${nonce}'${pengembangan ? " 'unsafe-eval'" : ""}`,
    "style-src 'self' 'unsafe-inline'",
    `img-src 'self' data: blob: https://tile.openstreetmap.org ${PENYIMPANAN_FOTO}`,
    "font-src 'self' data:",
    `connect-src 'self' ${PENYIMPANAN_FOTO}${pengembangan ? " ws:" : ""}`,
    "worker-src 'self' blob:",
    "manifest-src 'self'",
    "form-action 'self'",
    "frame-ancestors 'none'",
    "object-src 'none'",
    "base-uri 'self'",
  ].join("; ");
}

/** 128 bit acak per permintaan. */
export function nonceBaru(): string {
  return btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))));
}
