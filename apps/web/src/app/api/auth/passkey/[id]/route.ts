import type { NextRequest } from "next/server";
import { handleRouteError, requireSession } from "@/lib/bff/handler";
import { passkeyApi } from "@/lib/bff/passkey-api";
import { jsonResponse } from "@/lib/bff/security-headers";

/** DELETE /api/auth/passkey/:id — perangkat itu tidak bisa dipakai masuk lagi. */
export async function DELETE(
  request: NextRequest,
  { params }: { params: Promise<{ id: string }> },
) {
  const session = await requireSession(request, { csrf: true });
  if (session.error) return session.error;
  try {
    await passkeyApi.hapus(session.accessToken, (await params).id);
    return jsonResponse({ success: true });
  } catch (error) {
    return handleRouteError(error);
  }
}
