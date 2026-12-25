/**
 * `/lapangan/*` ditutup di web selama menunggu aplikasi mobile (bawaan, tanpa `LAPANGAN_WEB=aktif`).
 * Stack demo membukanya untuk spec lapangan lain, jadi spec ini hanya jalan dengan `E2E_LAPANGAN=tutup`.
 */
import { apiSebagai, buka, expect, masukSebagai, test, type Akun } from "./fixtures";

test.skip(process.env.E2E_LAPANGAN !== "tutup", "stack ini membuka /lapangan (LAPANGAN_WEB=aktif)");

const PERAN: Akun[] = ["koordinator", "agregator", "mahasiswa"];

for (const peran of PERAN) {
  test(`halaman lapangan ditutup untuk ${peran}, API tetap melayani`, async ({ page }) => {
    await masukSebagai(page, peran);
    for (const path of ["/lapangan/input", "/lapangan/tugas", "/lapangan/riwayat"]) {
      await buka(page, path);
      await expect(page.getByRole("heading", { name: "Input lapangan pindah ke aplikasi mobile" })).toBeVisible();
      await expect(page.getByRole("navigation", { name: "Navigasi lapangan" })).toHaveCount(0);
    }
    const api = await apiSebagai(peran);
    expect((await api.get("lapangan/tugas/saya")).status()).toBe(200);
    await api.dispose();
  });
}

test("menu konsol tidak lagi menautkan ke lapangan", async ({ page }) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/operasional");
  await expect(page.getByRole("navigation").first()).toBeVisible();
  await expect(page.locator('a[href^="/lapangan"]')).toHaveCount(0);
});
