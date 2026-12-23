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

  await expect(horizon.getByRole("button", { name: "30 hari" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByText(/deret harga memakai model/)).toBeVisible();
  // Daftar wilayah harus terbaca, tidak tergencet panel sinyal di bawahnya.
  const daftar = page.locator("section").filter({ has: page.getByRole("heading", { name: "Wilayah", exact: true }) });
  expect((await daftar.boundingBox())!.height).toBeGreaterThan(200);
  await page.screenshot({ path: info.outputPath("peta-30.png") });

  await horizon.getByRole("button", { name: "7 hari" }).click();
  await expect(page.getByText(/, 7 hari ke depan/)).toBeVisible();
  await tungguTenang(page);
  await page.screenshot({ path: info.outputPath("peta-7.png") });

  await page.getByRole("button", { name: "Neraca pasokan" }).click();
  await expect(page.getByText(/Neraca pasokan belum diisi/)).toBeVisible();
});

test("dashboard: peta operasional dan peta Daerah memuat prediksi, tab Neraca memuat angka terbit", async ({
  page,
}, info) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/operasional");
  await tungguTenang(page);
  test.skip(
    !(await page.getByText(/Prediksi perubahan harga terbesar, 30 hari/).isVisible()),
    "Neraca terisi atau belum ada siklus ML",
  );
  await expect(page.getByText("Status wilayah belum lengkap")).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("operasional.png") });

  await buka(page, "/eksekutif?tab=daerah");
  await tungguTenang(page);
  await expect(page.getByRole("list", { name: "Legenda prediksi harga" })).toBeVisible();
  // Peta OpenStreetMap yang sama dengan /peta: 23 batas daerah di atas peta dasar, dengan isian tipis.
  const peta = page.getByRole("region", { name: "Peta Provinsi Aceh" });
  await expect(peta.getByText("OpenStreetMap")).toBeVisible();
  const batas = peta.locator("path.leaflet-interactive");
  await expect(batas).toHaveCount(23);
  expect(Number(await batas.first().getAttribute("fill-opacity"))).toBeLessThan(0.3);
  await expect(page.getByText("Seimbang", { exact: true })).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("daerah.png") });

  await buka(page, "/eksekutif?tab=neraca");
  await tungguTenang(page);
  await expect(page.getByRole("region", { name: "Perkiraan beras" })).toBeVisible();
  await expect(page.getByRole("region", { name: "APBD" })).toBeVisible();
  await page.screenshot({ path: info.outputPath("neraca.png") });

  await buka(page, "/command-center");
  await tungguTenang(page);
  await expect(page.getByText(/Prediksi perubahan harga 30 hari/)).toBeVisible();
  await page.screenshot({ path: info.outputPath("command-center.png") });
});
