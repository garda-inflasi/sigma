import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

/** Tab Inflasi: angka BPS per kota sejak 2019, prediksi yang ditandai, dan ringkasan yang menunjuk ke sana. Hanya membaca. */
test("inflasi per kota, tahun, dan prediksi tampil", async ({ page }, info) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/eksekutif");
  await tungguTenang(page);
  await page.screenshot({
    path: info.outputPath("ringkasan.png"),
    fullPage: true,
  });
  await page
    .getByRole("button", { name: "Lihat inflasi per kota sejak 2019" })
    .click();
  await expect(page).toHaveURL(/tab=inflasi/);

  const kartu = page.getByRole("list", { name: "Inflasi terbaru per wilayah" });
  await expect(kartu.getByRole("listitem")).toHaveCount(6);
  await kartu.getByRole("button", { name: /Banda Aceh/ }).click();
  await expect(
    page.getByRole("heading", { name: /^Prediksi .*Banda Aceh/ }),
  ).toBeVisible();
  await tungguTenang(page);
  await page.screenshot({ path: info.outputPath("atas.png") });

  const tabel = page.getByRole("table");
  await tabel.scrollIntoViewIfNeeded();
  await expect(tabel.getByRole("row")).toHaveCount(8);
  await page.screenshot({ path: info.outputPath("tabel-2026.png") });
  await page.getByRole("tab", { name: "2019" }).click();
  await expect(
    tabel
      .getByRole("row", { name: /Banda Aceh/ })
      .getByRole("cell")
      .last(),
  ).toHaveText(/\d/);
  await expect(
    tabel
      .getByRole("row", { name: /Aceh Tengah/ })
      .getByRole("cell")
      .last(),
  ).toHaveText("–");
  await page.screenshot({ path: info.outputPath("tabel-2019.png") });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => window.scrollTo(0, 0));
  await tungguTenang(page);
  await page.screenshot({
    path: info.outputPath("ponsel.png"),
    fullPage: true,
  });
  const lebih = await page.evaluate(
    () => document.documentElement.scrollWidth - window.innerWidth,
  );
  expect(lebih).toBeLessThanOrEqual(0);
});
