import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

/** /kpi memuat indikator dari harga resmi dan latih ML, dan menyebut data yang ditunggu indikator lain. Hanya membaca. */
test("indikator data resmi bernilai dan yang kosong menyebut sebabnya", async ({ page }, info) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/kpi");
  await tungguTenang(page);
  for (const nama of ["Volatilitas harga konsumen (CV)", "Disparitas harga antardaerah (CV)", "Kelengkapan harga resmi SP2KP"]) {
    await expect(page.getByRole("button", { name: `Riwayat ${nama}` })).toContainText(/\d/);
    await expect(page.getByRole("button", { name: `Riwayat ${nama}` })).toBeInViewport();
  }
  await expect(page.getByRole("button", { name: "Riwayat Utilisasi cold storage" })).toContainText("Menunggu transaksi stok");
  await page.screenshot({ path: info.outputPath("kpi.png") });
  await page.getByRole("button", { name: "Riwayat Volatilitas harga konsumen (CV)" }).click();
  await expect(page.getByRole("dialog").getByRole("row").nth(12)).toBeVisible();
  await page.screenshot({ path: info.outputPath("riwayat.png") });
});
