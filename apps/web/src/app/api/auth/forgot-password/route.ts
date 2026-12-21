import { NextRequest } from "next/server";
import { authApi } from "@/lib/bff/api-client";
import { responsBatasLaju } from "@/lib/bff/galat-auth";
import { getRateLimitKey, ukurBatasLaju } from "@/lib/bff/rate-limit";
import { jsonResponse, errorResponse } from "@/lib/bff/security-headers";
import { safeEmail } from "@/lib/validation/owasp";

export async function POST(request: NextRequest) {
  // Rate limiting
  const batas = ukurBatasLaju(getRateLimitKey(request), 3, 60_000);
  if (!batas.diizinkan) return responsBatasLaju(batas.tungguDetik, "lupa");

  try {
    const body = await request.json();
    const { email } = body;

    if (!email) {
      return errorResponse("Email wajib diisi.", 400);
    }

    const parsedEmail = typeof email === "string" ? safeEmail.safeParse(email) : null;
    // Always return success for syntactically valid or unknown emails to prevent enumeration;
    // skip upstream call if email fails OWASP syntax/character validation.
    if (parsedEmail?.success) {
      await authApi.forgotPassword({ email: parsedEmail.data }).catch(() => {});
    }

    return jsonResponse({
      message:
        "Jika email terdaftar, tautan reset password akan dikirim.",
    });
  } catch {
    return jsonResponse({
      message:
        "Jika email terdaftar, tautan reset password akan dikirim.",
    });
  }
}
