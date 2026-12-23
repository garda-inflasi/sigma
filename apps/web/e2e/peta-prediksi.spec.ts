/**
 * /peta dengan hasil training: tanpa neraca pasokan, peta diwarnai prediksi model. Dilewati bila siklus ML atau
 * neraca di basis data uji tidak cocok untuk skenario ini.
 */
import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

test("neraca kosong: peta menampilkan prediksi model dan horizonnya dapat diganti", async ({
  page,
}, info) => {
  await masukSebagai(page, "manajerData");
  await buka(page, "/peta");
  await tungguTenang(page);
  const prediksi = page.getByRole("button", { name: "Prediksi harga" });
  const horizon = page.getByRole("group", { name: "Jangka prediksi" });
  test.skip(
    (await prediksi.getAttribute("aria-pressed")) !== "true",
    "Neraca terisi atau belum ada siklus ML",
  );

  await expect(horizon.getByRole("button", { name: "7 hari" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByText(/deret harga memakai model/)).toBeVisible();
  // Daftar wilayah harus terbaca, tidak tergencet panel sinyal di bawahnya.
  const daftar = page.locator("section").filter({ has: page.getByRole("heading", { name: "Wilayah", exact: true }) });
  expect((await daftar.boundingBox())!.height).toBeGreaterThan(200);
  await page.screenshot({ path: info.outputPath("peta-7.png") });

  await horizon.getByRole("button", { name: "30 hari" }).click();
  await expect(page.getByText(/30 hari ke depan/)).toBeVisible();
  await tungguTenang(page);
  await page.screenshot({ path: info.outputPath("peta-30.png") });

  await page.getByRole("button", { name: "Neraca pasokan" }).click();
  await expect(page.getByText(/Neraca pasokan belum diisi/)).toBeVisible();
});
