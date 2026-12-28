import type { NextRequest } from "next/server";
import { responsBatasLaju, tanggapiGalatApi } from "@/lib/bff/galat-auth";
import {
  passkeyApi,
  simpanTantangan,
  ukurBatasPasskey,
} from "@/lib/bff/passkey-api";
import { jsonResponse } from "@/lib/bff/security-headers";

/** Tantangan untuk ditandatangani perangkat. Sama untuk siapa pun: tidak membocorkan akun mana yang terdaftar. */
export async function POST(request: NextRequest) {
  const batas = ukurBatasPasskey(request);
  if (!batas.diizinkan) return responsBatasLaju(batas.tungguDetik, "passkey");
  try {
    const { tantangan, opsi } = await passkeyApi.mulaiMasuk();
    const response = jsonResponse({ opsi });
    simpanTantangan(response, tantangan);
    return response;
  } catch (error) {
    return tanggapiGalatApi(error, "passkey");
  }
}
