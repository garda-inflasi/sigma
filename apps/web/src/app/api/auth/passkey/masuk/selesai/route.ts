import type { NextRequest } from "next/server";
import { PASSKEY_COOKIE } from "@/lib/auth/passkey";
import {
  responsBatasLaju,
  responsGalat,
  susunJawabanGalat,
  tanggapiGalatApi,
} from "@/lib/bff/galat-auth";
import {
  hapusTantangan,
  passkeyApi,
  ukurBatasPasskey,
} from "@/lib/bff/passkey-api";
import { validateRedirectUrl } from "@/lib/bff/safe-redirect";
import { errorResponse, jsonResponse } from "@/lib/bff/security-headers";
import {
  adalahSesi,
  attachSession,
  tujuanSesi,
} from "@/lib/bff/session-response";

/** Menukar tanda tangan perangkat dengan sesi penuh. Sidik jari sudah mencakup langkah kedua, jadi tidak ada OTP. */
export async function POST(request: NextRequest) {
  const batas = ukurBatasPasskey(request);
  if (!batas.diizinkan) return responsBatasLaju(batas.tungguDetik, "passkey");

  const isi = (await request.json().catch(() => null)) as {
    kredensial?: unknown;
    redirect?: unknown;
  } | null;
  const tantangan = request.cookies.get(PASSKEY_COOKIE)?.value;
  if (!isi?.kredensial || !tantangan) {
    return responsGalat(
      susunJawabanGalat(
        { status: 400, pesan: "Waktu masuk habis. Coba lagi." },
        "passkey",
      ),
    );
  }
  try {
    const hasil = await passkeyApi.masuk(tantangan, isi.kredensial);
    if (!adalahSesi(hasil))
      return errorResponse("Kesalahan server internal.", 500);
    const tujuan =
      validateRedirectUrl(
        typeof isi.redirect === "string" ? isi.redirect : null,
      ) ?? "/";
    const response = jsonResponse({ tujuan: tujuanSesi(hasil, tujuan) });
    await attachSession(response, hasil);
    hapusTantangan(response);
    return response;
  } catch (error) {
    const response = tanggapiGalatApi(error, "passkey");
    hapusTantangan(response);
    return response;
  }
}
