/**
 * Next.js Middleware — penjagaan rute di edge dan header keamanan.
 *
 * Keputusan akses (login, kedaluwarsa, wajib ganti kata sandi, izin per rute)
 * ada di `decideEdge` (lib/rbac/edge-guard.ts, murni dan teruji). Middleware ini
 * hanya menerjemahkannya menjadi respons. Klaim JWT dibaca tanpa verifikasi tanda
 * tangan (edge tidak memegang rahasia): ini lapisan UX, API Go tetap otoritatif.
 *
 * Catatan: Next.js 16 menamai ulang konvensi ini menjadi `proxy.ts`; berkas ini
 * masih berfungsi (deprecated). Ganti nama bersamaan dengan upgrade runtime Node.
 */

import { NextResponse } from "next/server";
import type { NextRequest } from "next/server";
import {
  ACCESS_COOKIE,
  REFRESH_COOKIE,
  RESUME_COOKIE,
} from "@/lib/bff/cookie-policy";
import { HEADER_NONCE, nonceBaru, susunCsp } from "@/lib/keamanan/csp";
import { alihkanUrlLama } from "@/lib/rute/halaman";
import { decideEdge, type EdgeDecision } from "@/lib/rbac/edge-guard";

/** Meneruskan permintaan; halaman mendapat CSP dengan nonce baru, yang juga dibaca Next.js dari header permintaan. */
function lanjutkan(request: NextRequest): NextResponse {
  if (request.nextUrl.pathname.startsWith("/api/")) return NextResponse.next();
  const nonce = nonceBaru();
  const csp = susunCsp(nonce);
  const headers = new Headers(request.headers);
  headers.set(HEADER_NONCE, nonce);
  headers.set("Content-Security-Policy", csp);
  const response = NextResponse.next({ request: { headers } });
  response.headers.set("Content-Security-Policy", csp);
  return response;
}

function respond(request: NextRequest, decision: EdgeDecision): NextResponse {
  let response: NextResponse;
  switch (decision.kind) {
    case "redirect": {
      const url = new URL(decision.path, request.url);
      for (const [key, value] of Object.entries(decision.query ?? {})) {
        url.searchParams.set(key, value);
      }
      response = NextResponse.redirect(url);
      break;
    }
    case "json":
      response = NextResponse.json(decision.body, { status: decision.status });
      break;
    default:
      response = lanjutkan(request);
  }
  if ("clearAccessCookie" in decision && decision.clearAccessCookie) {
    response.cookies.delete(ACCESS_COOKIE);
  }
  if ("clearResumeCookie" in decision && decision.clearResumeCookie) {
    response.cookies.delete(RESUME_COOKIE);
  }
  return response;
}

function withSecurityHeaders(
  response: NextResponse,
  pathname: string,
): NextResponse {
  response.headers.set("X-Content-Type-Options", "nosniff");
  response.headers.set("X-Frame-Options", "DENY");
  response.headers.set("X-XSS-Protection", "0");
  response.headers.set("Referrer-Policy", "strict-origin-when-cross-origin");
  if (pathname.startsWith("/api/")) {
    response.headers.set(
      "Content-Security-Policy",
      "default-src 'none'; frame-ancestors 'none'; base-uri 'none'",
    );
  }
  // Strict-Transport-Security sengaja tidak dikirim di sini: edge tidak tahu
  // apakah request datang lewat TLS (Caddy yang mengakhiri TLS) dan HSTS lewat
  // HTTP memaksa browser menaikkan http://localhost ke https://localhost.
  // Caddy mengirim HSTS hanya untuk request HTTPS.
  return response;
}

export function middleware(request: NextRequest) {
  // URL lama ber-query (`/crawler?tab=siklus`) dialihkan sebelum pemeriksaan sesi, supaya `lanjut` sudah memuat path baru.
  const baru = alihkanUrlLama(
    request.nextUrl.pathname,
    request.nextUrl.search,
  );
  if (baru)
    return withSecurityHeaders(
      NextResponse.redirect(new URL(baru, request.url)),
      request.nextUrl.pathname,
    );
  const decision = decideEdge({
    pathname: request.nextUrl.pathname,
    search: request.nextUrl.search,
    accessToken: request.cookies.get(ACCESS_COOKIE)?.value,
    refreshToken: request.cookies.get(REFRESH_COOKIE)?.value,
    pulihBaru: request.cookies.has(RESUME_COOKIE),
    nowSeconds: Math.floor(Date.now() / 1000),
  });
  return withSecurityHeaders(
    respond(request, decision),
    request.nextUrl.pathname,
  );
}

export const config = {
  matcher: [
    /*
     * Cocokkan semua path kecuali:
     * - _next/static, _next/image, favicon.ico
     * - sw.js (service worker), manifest.webmanifest, icons/
     */
    "/((?!_next/static|_next/image|favicon.ico|sw.js|manifest.webmanifest|icons/).*)",
  ],
};
