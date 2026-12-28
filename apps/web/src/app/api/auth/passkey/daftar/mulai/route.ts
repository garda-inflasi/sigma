import type { NextRequest } from "next/server";
import { handleRouteError, requireSession } from "@/lib/bff/handler";
import { passkeyApi, simpanTantangan } from "@/lib/bff/passkey-api";
import { errorResponse, jsonResponse } from "@/lib/bff/security-headers";

/** Memulai pendaftaran perangkat ini setelah konfirmasi kata sandi. */
export async function POST(request: NextRequest) {
  const session = await requireSession(request, { csrf: true });
  if (session.error) return session.error;
  try {
    const { password } = (await request.json()) as { password?: unknown };
    if (typeof password !== "string" || !password)
      return errorResponse("Kata sandi wajib diisi.", 400);
    const { tantangan, opsi } = await passkeyApi.mulaiDaftar(
      session.accessToken,
      password,
    );
    const response = jsonResponse({ opsi });
    simpanTantangan(response, tantangan);
    return response;
  } catch (error) {
    return handleRouteError(error);
  }
}
