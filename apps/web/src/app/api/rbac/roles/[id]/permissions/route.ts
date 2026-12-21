import type { NextRequest } from "next/server";
import { handleRouteError, requireSession } from "@/lib/bff/handler";
import { rbacApiServer } from "@/lib/bff/rbac-api";
import { errorResponse, jsonResponse } from "@/lib/bff/security-headers";
import { safeCode } from "@/lib/validation/owasp";

/** PUT /api/rbac/roles/:id/permissions — mengganti seluruh izin satu peran (kunci optimistis `versi`). */
export async function PUT(
  request: NextRequest,
  { params }: { params: Promise<{ id: string }> },
) {
  const session = await requireSession(request, { csrf: true });
  if (session.error) return session.error;

  try {
    const { id } = await params;
    if (!safeCode(48, 2).safeParse(id).success) {
      return errorResponse("ID peran tidak valid.", 400);
    }
    const body = (await request.json()) as {
      permissions?: unknown;
      versi?: unknown;
    };
    const { permissions, versi } = body;
    if (
      !Array.isArray(permissions) ||
      permissions.length > 200 ||
      !permissions.every((p) => typeof p === "string" && safeCode(64, 2).safeParse(p).success)
    ) {
      return errorResponse("Daftar izin wajib berupa larik kode izin yang valid (maksimal 200).", 400);
    }
    if (typeof versi !== "number" || !Number.isInteger(versi) || versi < 1) {
      return errorResponse("Versi peran wajib diisi.", 400);
    }
    const peran = await rbacApiServer.updateRolePermissions(
      session.accessToken,
      id,
      { permissions, versi },
    );
    return jsonResponse(peran);
  } catch (error) {
    return handleRouteError(error);
  }
}
