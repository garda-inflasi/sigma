import type { NextRequest } from "next/server";
import { userApi } from "@/lib/bff/api-client";
import { handleRouteError, requireSession } from "@/lib/bff/handler";
import { errorResponse, jsonResponse } from "@/lib/bff/security-headers";
import { hasMarkupOrScript, hasUnsafeChars, safeEmail } from "@/lib/validation/owasp";

export async function GET(
  request: NextRequest,
  { params }: { params: Promise<{ id: string }> }
) {
  const session = await requireSession(request);
  if (session.error) return session.error;

  try {
    const { id } = await params;
    const user = await userApi.get(session.accessToken, id);
    return jsonResponse(user);
  } catch (error) {
    return handleRouteError(error);
  }
}

export async function PATCH(
  request: NextRequest,
  { params }: { params: Promise<{ id: string }> }
) {
  const session = await requireSession(request, { csrf: true });
  if (session.error) return session.error;

  try {
    const { id } = await params;
    const body = (await request.json()) as Record<string, unknown>;
    if (!body || typeof body !== "object" || Array.isArray(body)) {
      return errorResponse("Badan permintaan tidak valid.", 400);
    }
    for (const k of ["nama", "lembaga", "peran", "lapis", "status", "kabupaten_kode", "telepon"] as const) {
      const v = body[k];
      if (typeof v === "string" && (hasUnsafeChars(v) || hasMarkupOrScript(v))) {
        return errorResponse(`Field ${k} mengandung karakter tidak diizinkan.`, 400);
      }
    }
    if (typeof body.email === "string" && !safeEmail.safeParse(body.email).success) {
      return errorResponse("Format email tidak valid.", 400);
    }
    const user = await userApi.update(session.accessToken, id, body);
    return jsonResponse(user);
  } catch (error) {
    return handleRouteError(error);
  }
}

export async function DELETE(
  request: NextRequest,
  { params }: { params: Promise<{ id: string }> }
) {
  const session = await requireSession(request, { csrf: true });
  if (session.error) return session.error;

  try {
    const { id } = await params;
    const result = await userApi.remove(session.accessToken, id);
    return jsonResponse(result);
  } catch (error) {
    return handleRouteError(error);
  }
}