/** Panggilan BFF ke endpoint passkey API. Tantangannya tidak pernah sampai ke skrip halaman: disimpan di cookie httpOnly. */

import "server-only";

import type { NextResponse } from "next/server";
import type { PasskeyWire } from "@/lib/api/passkey";
import {
  PASSKEY_COOKIE,
  PASSKEY_COOKIE_MAX_AGE,
  type OpsiDaftar,
  type OpsiMasuk,
} from "@/lib/auth/passkey";
import { apiFetch, type LoginResponse } from "./api-client";
import { cookieSecure } from "./cookie-policy";
import { getRateLimitKey, ukurBatasLaju } from "./rate-limit";

interface Awal<T> {
  tantangan: string;
  opsi: T;
}

const pembawa = (token: string) => ({ Authorization: `Bearer ${token}` });
const kirim = (isi: unknown, token?: string): RequestInit => ({
  method: "POST",
  headers: token ? pembawa(token) : undefined,
  body: JSON.stringify(isi),
});

export const passkeyApi = {
  mulaiMasuk: () =>
    apiFetch<Awal<OpsiMasuk>>("/auth/passkey/masuk/mulai", kirim({})),
  masuk: (tantangan: string, kredensial: unknown) =>
    apiFetch<LoginResponse>(
      "/auth/passkey/masuk/selesai",
      kirim({ tantangan, kredensial }),
    ),
  daftar: (token: string) =>
    apiFetch<PasskeyWire[]>("/auth/passkey", { headers: pembawa(token) }),
  hapus: (token: string, id: string) =>
    apiFetch<void>(`/auth/passkey/${encodeURIComponent(id)}`, {
      method: "DELETE",
      headers: pembawa(token),
    }),
  mulaiDaftar: (token: string, password: string) =>
    apiFetch<Awal<OpsiDaftar>>(
      "/auth/passkey/daftar/mulai",
      kirim({ password }, token),
    ),
  simpan: (
    token: string,
    isi: { tantangan: string; kredensial: unknown; nama?: string },
  ) =>
    apiFetch<PasskeyWire>("/auth/passkey/daftar/selesai", kirim(isi, token)),
};

/** Dicek halaman masuk di server pada tiap render; galat berarti tombolnya disembunyikan. */
export async function passkeyAktif(): Promise<boolean> {
  try {
    const status = await apiFetch<{ aktif: boolean }>("/auth/passkey/status", {
      cache: "no-store",
      signal: AbortSignal.timeout(2_500),
    });
    return status.aktif === true;
  } catch {
    return false;
  }
}

/** Dihitung terpisah dari kata sandi: satu kali masuk memakai dua permintaan, dan membatalkan dialognya hal biasa. */
export const ukurBatasPasskey = (request: Request) =>
  ukurBatasLaju(`${getRateLimitKey(request)}:passkey`, 20, 60_000);

function pasang(response: NextResponse, nilai: string, maxAge: number) {
  response.cookies.set(PASSKEY_COOKIE, nilai, {
    httpOnly: true,
    secure: cookieSecure(),
    sameSite: "strict",
    path: "/api/auth",
    maxAge,
  });
}

export const simpanTantangan = (response: NextResponse, tantangan: string) =>
  pasang(response, tantangan, PASSKEY_COOKIE_MAX_AGE);
export const hapusTantangan = (response: NextResponse) =>
  pasang(response, "", 0);
