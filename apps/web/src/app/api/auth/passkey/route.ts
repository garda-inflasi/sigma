import type { NextRequest } from "next/server";
import { handleRouteError, requireSession } from "@/lib/bff/handler";
import { passkeyApi } from "@/lib/bff/passkey-api";
import { jsonResponse } from "@/lib/bff/security-headers";

/** GET /api/auth/passkey — perangkat yang terdaftar di akun sendiri. */
export async function GET(request: NextRequest) {
  const session = await requireSession(request);
  if (session.error) return session.error;
  try {
    return jsonResponse(await passkeyApi.daftar(session.accessToken));
  } catch (error) {
    return handleRouteError(error);
  }
}
