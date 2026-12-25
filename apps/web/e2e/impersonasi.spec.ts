/**
 * Impersonasi lewat browser: kebijakan disimpan admin, masuk sebagai akun lain dari menu akun, hak aksi mengikuti
 * akun sasaran, sesi bertahan saat token disegarkan, dan kembali ke akun asli. Kebijakan semula dipulihkan.
 */
import type { APIRequestContext } from "@playwright/test";
import {
  AKUN,
  apiSebagai,
  buka,
  expect,
  masukSebagai,
  SANDI_DEMO,
  test,
} from "./fixtures";
import { masukApi, tanamSesi, tombolMenuAkun } from "./profil-helpers";

interface Kebijakan {
  versi: number;
  pelaku: unknown[];
  [kunci: string]: unknown;
}

let admin: APIRequestContext;
let semula: Kebijakan;

const baca = async (): Promise<Kebijakan> => {
  const res = await admin.get("admin/impersonation/policy");
  expect(res.status(), await res.text()).toBe(200);
  return ((await res.json()) as { data: Kebijakan }).data;
};

test.beforeAll(async () => {
  admin = await apiSebagai("superadmin");
  semula = await baca();
});

test.afterAll(async () => {
  const kini = await baca();
  const res = await admin.put("admin/impersonation/policy", {
    data: { ...semula, versi: kini.versi },
  });
  expect(res.status(), await res.text()).toBe(200);
  await admin.dispose();
});

test("admin menyimpan kebijakan dari halaman, dan simpanan usang ditolak", async ({
  page,
}) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/impersonasi");
  const durasi = page.locator("#durasi-maks");
  const baru = (await durasi.inputValue()) === "45" ? "50" : "45";
  await durasi.fill(baru);
  await page.getByRole("button", { name: /^Simpan/ }).click();
  await expect
    .poll(async () => (await baca()).durasi_maks_menit)
    .toBe(Number(baru));

  const basi = await admin.put("admin/impersonation/policy", {
    data: { ...semula, versi: semula.versi },
  });
  expect(basi.status()).toBe(409);
  expect(((await basi.json()) as { code: string }).code).toBe(
    "VERSI_KEBIJAKAN_BERUBAH",
  );
});

test("masuk sebagai akun lain, sesi disegarkan, lalu kembali ke akun asli", async ({
  page,
}) => {
  // Cookie seperti produksi: refresh hanya di /api/auth, supaya token baru benar-benar menggantikannya.
  await tanamSesi(
    page.context(),
    await masukApi(AKUN.superadmin, SANDI_DEMO),
  );
  await buka(page, "/profil");
  await tombolMenuAkun(page).click();
  await page.getByRole("menuitem", { name: /Impersonate Role/ }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("radio", { name: /Unit Mutu/ }).click();
  const akun = dialog.getByRole("radio").filter({ hasText: AKUN.manajerMutu });
  if (await akun.count()) await akun.click();
  await dialog.getByLabel(/^Alasan/).fill("Uji e2e impersonasi");
  await dialog.getByRole("button", { name: "Mulai Impersonate" }).click();

  const kembali = page.getByRole("button", { name: "Kembali ke Peran Asal" });
  await expect(kembali).toBeVisible({ timeout: 20_000 });

  const profil = async () => {
    const res = await page.request.get("/api/auth/me");
    expect(res.status()).toBe(200);
    return (await res.json()) as Record<string, unknown>;
  };
  expect(JSON.stringify(await profil())).toContain(AKUN.manajerMutu);

  // Hak admin tidak terbawa.
  const kebijakan = await page.request.get("/api/impersonation/policy");
  expect(kebijakan.status()).toBe(403);

  // Token akses habis: penyegaran tetap menghasilkan sesi impersonasi.
  await page.context().clearCookies({ name: "garda_access" });
  await page.reload();
  await expect(kembali).toBeVisible({ timeout: 20_000 });

  await kembali.click();
  await expect(kembali).toBeHidden({ timeout: 20_000 });
  await expect
    .poll(async () => JSON.stringify(await profil()))
    .toContain(AKUN.superadmin);

  await buka(page, "/impersonasi/riwayat");
  await expect(page.getByText("Dihentikan pelaku").first()).toBeVisible();
});

test("akun tanpa hak tidak melihat menu dan ditolak API", async ({ page }) => {
  await masukSebagai(page, "mahasiswa");
  await buka(page, "/profil");
  await tombolMenuAkun(page).click();
  await expect(page.getByRole("menuitem").first()).toBeVisible();
  await expect(
    page.getByRole("menuitem", { name: /Impersonate Role/ }),
  ).toHaveCount(0);

  const mahasiswa = await apiSebagai("mahasiswa");
  const res = await mahasiswa.post("auth/impersonation/start", {
    data: { target_peran: "MANAJER_MUTU", alasan: "uji" },
  });
  expect(res.status()).toBe(403);
  expect(((await res.json()) as { code: string }).code).toBe(
    "IMPERSONASI_DITOLAK",
  );
  await mahasiswa.dispose();
});
