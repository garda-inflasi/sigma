/**
 * Penerus rute admin yang dipanggil peramban (audit trail dan data master langsung). API hanya menerima rute
 * admin bila disertai `X-Client-Key`, dan kunci itu tidak boleh sampai ke peramban, jadi panggilannya lewat sini.
 * Jawaban API diteruskan apa adanya; izin tetap diperiksa API.
 */

import "server-only";

import { NextResponse, type NextRequest } from "next/server";
import { API_BASE, headerKlien, headerKunciKlien } from "./api-client";
import { handleRouteError, requireSession } from "./handler";
import { applySecurityHeaders, errorResponse } from "./security-headers";

/** Hanya awalan ini yang diteruskan; rute admin lain punya handler sendiri. */
const AWALAN = [["audit"], ["master", "langsung"]];

const HEADER_MASUK = ["accept", "content-type", "idempotency-key", "x-garda-data-env"];
const HEADER_KELUAR = [
  "content-type",
  "content-disposition",
  "retry-after",
  "x-export-rows",
  "x-export-truncated",
  "x-total-count",
];

export async function teruskanAdmin(request: NextRequest, jalur: string[]): Promise<NextResponse> {
  const dikenal = AWALAN.some((awalan) => awalan.every((bagian, i) => jalur[i] === bagian));
  // Segmen titik dirapikan fetch menjadi rute lain di luar awalan.
  if (!dikenal || jalur.some((bagian) => bagian === "." || bagian === "..")) {
    return errorResponse("Rute tidak ditemukan.", 404);
  }

  const membaca = request.method === "GET";
  const session = await requireSession(request, { csrf: !membaca });
  if (session.error) return session.error;

  const headers = new Headers({ ...(await headerKlien()), ...headerKunciKlien() });
  for (const nama of HEADER_MASUK) {
    const nilai = request.headers.get(nama);
    if (nilai) headers.set(nama, nilai);
  }
  headers.set("Authorization", `Bearer ${session.accessToken}`);

  try {
    const alamat = `${API_BASE}/${jalur.map(encodeURIComponent).join("/")}${request.nextUrl.search}`;
    const res = await fetch(alamat, {
      method: request.method,
      headers,
      body: membaca ? undefined : await request.text(),
      cache: "no-store",
    });
    const response = new NextResponse(res.body, { status: res.status });
    for (const nama of HEADER_KELUAR) {
      const nilai = res.headers.get(nama);
      if (nilai) response.headers.set(nama, nilai);
    }
    response.headers.set("Cache-Control", "private, no-store");
    return applySecurityHeaders(response);
  } catch (error) {
    return handleRouteError(error);
  }
}
