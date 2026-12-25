/**
 * Fixture bersama uji e2e.
 *
 * Login lewat API Go langsung lalu menanam cookie sesi, bukan lewat form: form BFF dibatasi
 * 5 percobaan per menit per IP sehingga suite berisi banyak peran akan tertahan. Alur form
 * sendiri diuji di auth.spec.ts.
 *
 * Fixture `galat` aktif otomatis di setiap tes: respons API >= 400, exception JS, dan
 * console.error menggagalkan tes kecuali diizinkan lewat `galat.izinkan(pola)`.
 */
import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  test as base,
  expect,
  request,
  type APIRequestContext,
  type Page,
} from "@playwright/test";

export { expect };

/** Kata sandi seluruh akun seed demo (apps/api/internal/auth/seeder/demo.go). */
export const SANDI_DEMO = process.env.E2E_PASSWORD ?? "Garda2024!";

export const BASE_URL = process.env.E2E_BASE_URL ?? "http://localhost:8090";

/** Akun seed demo per peran. */
export const AKUN = {
  superadmin: "superadmin@gardainflasi.id",
  strategisFmipa: "strategis.fmipa@gardainflasi.id",
  strategisBps: "strategis.bps@gardainflasi.id",
  strategisBi: "strategis.bi@gardainflasi.id",
  strategisDjpb: "strategis.djpb@gardainflasi.id",
  manajerProgram: "manajer.program@gardainflasi.id",
  manajerData: "manajer.data@gardainflasi.id",
  manajerKebijakan: "manajer.kebijakan@gardainflasi.id",
  manajerPembiayaan: "manajer.pembiayaan@gardainflasi.id",
  manajerRisiko: "manajer.risiko@gardainflasi.id",
  manajerMutu: "manajer.mutu@gardainflasi.id",
  koordinator: "koordinator.lapangan@gardainflasi.id",
  agregator: "agregator.data@gardainflasi.id",
  mahasiswa: "mahasiswa.1@gardainflasi.id",
  mfa: "mfa@gardainflasi.id",
} as const;

export type Akun = keyof typeof AKUN;

type Sesi = { accessToken: string; refreshToken: string };

const emailDari = (akun: Akun | string) =>
  akun in AKUN ? AKUN[akun as Akun] : akun;

/**
 * Petunjuk saat login langsung ke API Go ditolak 429: API membatasi percobaan auth per IP
 * (AUTH_RATE_LIMIT_PER_MENIT, bawaan 10/menit) dan e2e login ke sana ratusan kali per putaran. Stack demo
 * (`make docker/demo/up`) menyetelnya tinggi; stack lain tidak.
 */
export const PETUNJUK_BATAS_LAJU =
  "API menolak karena batas laju auth per IP (429 RATE_LIMITED). e2e butuh AUTH_RATE_LIMIT_PER_MENIT tinggi: nyalakan stack lewat `make docker/demo/up` (lihat README, bagian Tes).";

/** Masuk ke API Go dan mengembalikan token sesi. Gagal bila akun meminta OTP. */
export async function sesiApi(
  akun: Akun | string,
  sandi = SANDI_DEMO,
): Promise<Sesi> {
  const res = await fetch(`${BASE_URL}/api/v1/auth/login`, {
    method: "POST",
    headers: { "Content-Type": "application/json", Origin: BASE_URL },
    body: JSON.stringify({ email: emailDari(akun), password: sandi }),
  });
  const body = (await res.json().catch(() => ({}))) as {
    data?: { access_token?: string; refresh_token?: string };
  };
  if (!res.ok || !body.data?.access_token) {
    throw new Error(
      `Login ${emailDari(akun)} gagal (${res.status}): ${JSON.stringify(body).slice(0, 200)}${
        res.status === 429 ? ` — ${PETUNJUK_BATAS_LAJU}` : ""
      }`,
    );
  }
  return {
    accessToken: body.data.access_token,
    refreshToken: body.data.refresh_token ?? "",
  };
}

/** Menanam cookie sesi (akses, refresh, CSRF) di konteks browser halaman ini. */
export async function masukSebagai(
  page: Page,
  akun: Akun | string,
): Promise<void> {
  const { accessToken, refreshToken } = await sesiApi(akun);
  const cookies = [
    { name: "garda_access", value: accessToken, url: BASE_URL },
    {
      name: "garda_csrf",
      value: randomBytes(32).toString("hex"),
      url: BASE_URL,
    },
  ];
  if (refreshToken)
    cookies.push({ name: "garda_refresh", value: refreshToken, url: BASE_URL });
  await page.context().clearCookies();
  await page.context().addCookies(cookies);
}

/** Rute admin API menuntut kunci ini bila `ADMIN_CLIENT_KEY` server terisi. */
export const KUNCI_ADMIN: Record<string, string> = process.env.E2E_ADMIN_CLIENT_KEY
  ? { "X-Client-Key": process.env.E2E_ADMIN_CLIENT_KEY }
  : {};

/**
 * Klien API Go (`/api/v1/…`) sebagai akun tertentu, untuk menyiapkan atau membersihkan data uji.
 * `sandi` hanya perlu diisi untuk akun uji sementara yang kata sandinya bukan `SANDI_DEMO`.
 */
export async function apiSebagai(
  akun: Akun | string,
  sandi = SANDI_DEMO,
): Promise<APIRequestContext> {
  const { accessToken } = await sesiApi(akun, sandi);
  return request.newContext({
    baseURL: `${BASE_URL}/api/v1/`,
    extraHTTPHeaders: {
      Authorization: `Bearer ${accessToken}`,
      Origin: BASE_URL,
      ...KUNCI_ADMIN,
    },
  });
}

/**
 * Menjalankan SQL di Postgres stack Docker (container `E2E_PG_CONTAINER`, bawaan garda-postgres)
 * dan mengembalikan keluaran baris tanpa format. Hanya untuk membersihkan data yang dibuat tes
 * dan tidak punya endpoint hapus; jangan dipakai untuk menyiapkan keadaan yang bisa dibuat lewat API.
 */
export function jalankanSql(sql: string): string {
  const container = process.env.E2E_PG_CONTAINER ?? "garda-postgres";
  return execFileSync(
    "docker",
    [
      "exec",
      "-i",
      container,
      "sh",
      "-c",
      'psql -U "$POSTGRES_USER" -d "$POSTGRES_DB" -v ON_ERROR_STOP=1 -tA',
    ],
    { input: sql, encoding: "utf8" },
  ).trim();
}

/**
 * Memilih sumber data seperti pemilih ruang kerja, sebelum halaman pertama dibuka. `staging` menampilkan baris DEMO;
 * `prod` menyembunyikannya dan memakai hasil ML. Spec yang bergantung pada salah satunya harus memanggil ini: bawaannya
 * mengikuti `NEXT_PUBLIC_DEFAULT_DATA_ENV` saat build, jadi berbeda antara stack demo dan build biasa.
 */
export async function pakaiData(
  page: Page,
  lingkunganData: "staging" | "prod",
): Promise<void> {
  await page.addInitScript((env) => {
    localStorage.setItem(
      "garda-ui",
      JSON.stringify({
        state: { sidebarCollapsed: false, lingkunganData: env },
        version: 1,
      }),
    );
  }, lingkunganData);
}

/** Membuka halaman dan memastikan tidak dialihkan ke /masuk atau /akses-ditolak. */
export async function buka(page: Page, path: string): Promise<void> {
  await page.goto(path, { waitUntil: "domcontentloaded" });
  await expect(page, `${path} dialihkan`).not.toHaveURL(
    /\/(masuk|akses-ditolak)(\?|$)/,
  );
}

/**
 * Menunggu sampai tidak ada request yang berjalan selama 500 ms. `networkidle` bawaan tidak
 * bisa dipakai karena koneksi SSE /ews/stream selalu terbuka.
 */
export async function tungguTenang(
  page: Page,
  batasMs = 15_000,
): Promise<void> {
  const berjalan = new Set<unknown>();
  const abaikan = (url: string) => url.includes("/ews/stream");
  const mulai = (req: { url(): string }) =>
    !abaikan(req.url()) && berjalan.add(req);
  const selesai = (req: unknown) => berjalan.delete(req);
  page.on("request", mulai);
  page.on("requestfinished", selesai);
  page.on("requestfailed", selesai);
  try {
    const akhir = Date.now() + batasMs;
    let tenangSejak = Date.now();
    while (Date.now() < akhir) {
      await page.waitForTimeout(100);
      if (berjalan.size > 0) tenangSejak = Date.now();
      else if (Date.now() - tenangSejak >= 500) return;
    }
  } finally {
    page.off("request", mulai);
    page.off("requestfinished", selesai);
    page.off("requestfailed", selesai);
  }
}

export class PantauGalat {
  private readonly galat: string[] = [];
  private readonly izin: RegExp[] = [];

  constructor(page: Page) {
    page.on("response", (res) => {
      const url = res.url().replace(BASE_URL, "");
      if (url.startsWith("/api/") && res.status() >= 400)
        this.catat(`${res.status()} ${res.request().method()} ${url}`);
    });
    // Form tidak boleh dikirim browser secara native (docs/FORM.md): navigasi dokumen POST/PUT ke aplikasi
    // berarti halaman dimuat dari hasil kiriman form, dan me-reload-nya memicu "Confirm Form Resubmission".
    // Navigasi di origin lain (mis. halaman masuk IdP tiruan) tidak dihitung.
    page.on("request", (req) => {
      if (req.isNavigationRequest() && req.method() !== "GET" && req.url().startsWith(BASE_URL))
        this.catat(`navigasi ${req.method()} ${req.url().replace(BASE_URL, "")} (kiriman form native)`);
    });
    page.on("pageerror", (err) => this.catat(`pageerror: ${err.message}`));
    page.on("console", (msg) => {
      if (msg.type() === "error") this.catat(`console: ${msg.text()}`);
    });
  }

  /** Mengizinkan galat yang memang diharapkan tes (mis. 403 untuk peran tanpa izin). */
  izinkan(pola: RegExp): void {
    this.izin.push(pola);
  }

  daftar(): string[] {
    return this.galat.filter((g) => !this.izin.some((p) => p.test(g)));
  }

  private catat(pesan: string): void {
    this.galat.push(pesan.slice(0, 300));
  }
}

export const test = base.extend<{ galat: PantauGalat }>({
  galat: [
    async ({ page }, use) => {
      const pantau = new PantauGalat(page);
      // Toast alert KRITIS (ada di seed demo) bertahan sampai ditindaklanjuti; biarkan klik tes menembusnya.
      await page.addInitScript(() => {
        document.addEventListener("DOMContentLoaded", () => {
          const gaya = document.createElement("style");
          gaya.textContent =
            'li:has([data-testid="toast-kritis"]), li:has([data-testid="toast-kritis"]) * { pointer-events: none !important; }';
          document.head.append(gaya);
        });
      });
      await use(pantau);
      expect(pantau.daftar(), "galat API/JS selama tes").toEqual([]);
    },
    { auto: true },
  ],
});
