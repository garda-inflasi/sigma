/**
 * Klien HTTP ke backend Go (REST, JSON, ISO 8601). Sesi via cookie httpOnly
 * yang diterbitkan layanan auth (SSO + MFA). Tanpa NEXT_PUBLIC_API_BASE_URL → mode mock.
 */
import { fetchSesi } from "@/lib/auth/sesi-client";
import { getLingkunganData, useUi, type LingkunganData } from "@/lib/stores/ui-store";
import type { LampiranMlResponse } from "./ml-prod";

export const API_BASE = process.env.NEXT_PUBLIC_API_BASE_URL ?? "";
/** Rute admin yang butuh kunci klien, jadi lewat BFF (`lib/bff/admin-api.ts`) dan bukan langsung ke API. */
export const ADMIN_BASE = "/api/admin";
export const MODE_MOCK = !API_BASE;
export const HEADER_DATA_ENV = "X-Garda-Data-Env";

export class ApiError extends Error {
  constructor(public status: number, message: string, public payload?: unknown) {
    super(message);
  }
}

export interface ApiEnvelope<T> {
  data: T;
  ml?: LampiranMlResponse;
  dataEnv?: LingkunganData;
}

/** Mengirim permintaan ber-sesi; jawaban selain 2xx menjadi `ApiError`. */
async function mintaApi(
  path: string,
  init: RequestInit & { idempotencyKey?: string },
  base = API_BASE,
): Promise<Response> {
  const { idempotencyKey, headers, ...rest } = init;
  const isFormData = typeof FormData !== "undefined" && rest.body instanceof FormData;
  const envAktif = getLingkunganData();
  // 401 karena access token habis/dicabut → refresh senyap lalu ulangi sekali (lihat sesi-client).
  // Init berupa fungsi: token CSRF dibaca ulang saat permintaan diulang setelah refresh.
  const res = await fetchSesi(`${base}${path}`, () => ({
    credentials: "include",
    ...rest,
    headers: {
      Accept: "application/json",
      [HEADER_DATA_ENV]: envAktif,
      ...(isFormData ? {} : { "Content-Type": "application/json" }),
      ...(idempotencyKey ? { "Idempotency-Key": idempotencyKey } : {}),
      ...headerCsrf(rest.method),
      ...headers,
    },
  }));
  if (!res.ok) {
    let payload: unknown;
    try {
      payload = await res.json();
    } catch {}
    // API Rust menjawab galat sebagai Problem Details (RFC 9457): alasannya di `detail`, tanpa `message`.
    const { message, detail } = (payload ?? {}) as { message?: string; detail?: string };
    throw new ApiError(res.status, message ?? detail ?? `Permintaan gagal (${res.status})`, payload);
  }
  return res;
}

async function kirimApi<T>(
  path: string,
  init: RequestInit & { idempotencyKey?: string },
  base = API_BASE,
): Promise<ApiEnvelope<T> & { res: Response }> {
  const res = await mintaApi(path, init, base);
  if (res.status === 204) return { data: undefined as T, res };
  const body = (await res.json()) as unknown;
  // Backend Go membungkus semua respons sebagai { code, message, data?, ml?, data_env? }.
  // Envelope di-unwrap di satu tempat ini agar pemanggil menerima payload & lampiran ml meskipun data di-omit.
  if (body && typeof body === "object" && "code" in body && ("data" in body || "ml" in body)) {
    const envBody = body as {
      data?: T;
      ml?: LampiranMlResponse;
      data_env?: LingkunganData;
    };
    if (envBody.ml) {
      useUi.getState().setMlInfo({
        tersedia: envBody.ml.tersedia,
        cycleId: envBody.ml.siklus?.cycle_id,
        cycleTimestamp: envBody.ml.siklus?.cycle_timestamp,
        dataUtama: envBody.ml.data_utama,
        alasan: envBody.ml.alasan,
      });
    }
    return {
      data: envBody.data as T,
      ml: envBody.ml,
      dataEnv: envBody.data_env,
      res,
    };
  }
  return { data: body as T, res };
}

export async function apiFetch<T>(path: string, init: RequestInit & { idempotencyKey?: string } = {}): Promise<T> {
  return (await kirimApi<T>(path, init)).data;
}

/** Isi berkas gambar dari API. */
export async function apiFetchGambar(path: string): Promise<Blob> {
  return (await mintaApi(path, { headers: { Accept: "image/*" } })).blob();
}

/** Seperti `apiFetch`, untuk rute admin yang diteruskan BFF. */
export async function adminFetch<T>(path: string, init: RequestInit = {}): Promise<T> {
  return (await kirimApi<T>(path, init, ADMIN_BASE)).data;
}

/** Memuat respons lengkap termasuk lampiran `ml` (hasil training) bila dikirim backend. */
export async function apiFetchEnvelope<T>(
  path: string,
  init: RequestInit & { idempotencyKey?: string } = {},
): Promise<ApiEnvelope<T>> {
  const { data, ml, dataEnv } = await kirimApi<T>(path, init);
  return { data, ml, dataEnv };
}

/** Jumlah seluruh baris dari header `X-Total-Count`; null bila header tidak ada atau bukan bilangan bulat tak negatif. */
export function bacaTotal(headers: Pick<Headers, "get">): number | null {
  const mentah = headers.get("X-Total-Count");
  if (mentah === null || !/^\d+$/.test(mentah.trim())) return null;
  const n = Number(mentah);
  return Number.isSafeInteger(n) ? n : null;
}

/** Daftar yang dipaginasi server: isi satu halaman beserta total dari `X-Total-Count` (null bila tidak dikirim). */
export async function apiFetchHalaman<T>(path: string, init: RequestInit = {}): Promise<{ data: T[]; total: number | null }> {
  const { data, res } = await kirimApi<T[]>(path, init);
  return { data: data ?? [], total: bacaTotal(res.headers) };
}

/**
 * Klien ke BFF (Route Handlers di origin yang sama). Selalu memakai path
 * relatif sehingga cookie sesi httpOnly ikut terkirim, dan menyertakan
 * header `x-csrf-token` untuk permintaan yang mengubah state.
 */
export async function bffFetch<T>(path: string, init: RequestInit = {}): Promise<T> {
  // Init berupa fungsi: token CSRF dibaca ulang saat permintaan diulang setelah refresh.
  const res = await fetchSesi(path, () => ({
    credentials: "same-origin",
    ...init,
    headers: {
      Accept: "application/json",
      "Content-Type": "application/json",
      ...headerCsrf(init.method),
      ...init.headers,
    },
  }));

  if (!res.ok) {
    let payload: unknown;
    try {
      payload = await res.json();
    } catch {}
    const msg =
      (payload as { message?: string } | undefined)?.message ??
      `Permintaan gagal (${res.status})`;
    throw new ApiError(res.status, msg, payload);
  }

  return res.status === 204 ? (undefined as T) : ((await res.json()) as T);
}

/** Header CSRF untuk permintaan yang mengubah data; BFF maupun API menolak (403) penulisan ber-cookie tanpanya. */
function headerCsrf(method = "GET"): Record<string, string> {
  return ["GET", "HEAD"].includes(method.toUpperCase()) ? {} : { "x-csrf-token": readCsrfToken() };
}

/** Membaca token CSRF dari cookie non-httpOnly (pola double-submit). */
function readCsrfToken(): string {
  if (typeof document === "undefined") return "";
  const match = document.cookie.match(/(?:^|;\s*)garda_csrf=([^;]+)/);
  return match ? decodeURIComponent(match[1]) : "";
}

/** Latensi buatan di mode mock agar skeleton shimmer & transisi dapat ditinjau. */
export function mockDelay<T>(value: T | (() => T), min = 380, max = 900): Promise<T> {
  const ms = min + Math.random() * (max - min);
  // Galat yang dilempar fungsi mock (mis. ApiError 404) menolak promise-nya, bukan menjadi galat tak tertangkap di timer.
  return new Promise((resolve, reject) =>
    setTimeout(() => {
      try {
        resolve(typeof value === "function" ? (value as () => T)() : value);
      } catch (err) {
        reject(err);
      }
    }, ms),
  );
}
