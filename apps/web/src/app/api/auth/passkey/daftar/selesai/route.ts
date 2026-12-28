import type { NextRequest } from "next/server";
import { PASSKEY_COOKIE } from "@/lib/auth/passkey";
import { handleRouteError, requireSession } from "@/lib/bff/handler";
import { hapusTantangan, passkeyApi } from "@/lib/bff/passkey-api";
import { errorResponse, jsonResponse } from "@/lib/bff/security-headers";

/** Menyimpan kunci publik yang baru dibuat perangkat. */
export async function POST(request: NextRequest) {
  const session = await requireSession(request, { csrf: true });
  if (session.error) return session.error;
  try {
    const { kredensial, nama } = (await request.json()) as {
      kredensial?: unknown;
      nama?: unknown;
    };
    const tantangan = request.cookies.get(PASSKEY_COOKIE)?.value;
    if (!kredensial || !tantangan)
      return errorResponse("Waktu pendaftaran habis. Ulangi dari awal.", 400);
    const passkey = await passkeyApi.simpan(session.accessToken, {
      tantangan,
      kredensial,
      nama: typeof nama === "string" ? nama : undefined,
    });
    const response = jsonResponse(passkey, 201);
    hapusTantangan(response);
    return response;
  } catch (error) {
    const response = handleRouteError(error);
    hapusTantangan(response);
    return response;
  }
}
