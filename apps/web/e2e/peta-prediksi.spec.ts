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
  // Neraca resmi kosong: peta memakai perkiraan per komoditas, dan mengatakannya.
  await expect(page.getByText(/Perkiraan, bukan neraca resmi/)).toBeVisible();
  await expect(page.getByRole("list", { name: "Legenda perkiraan neraca" })).toBeVisible();
  await expect(page.getByText(/^[+−][\d.]+,\d ton$/).first()).toBeVisible();
  await tungguTenang(page);
  await page.screenshot({ path: info.outputPath("peta-neraca.png") });
  await page.getByRole("combobox", { name: "Komoditas neraca di peta" }).click();
  await page.getByRole("option", { name: "Bawang merah" }).click();
  await expect(page.getByText("Bawang merah, perkiraan ton per bulan")).toBeVisible();
});

test("neraca kosong: tab Neraca, Rute, dan Optimasi terisi perkiraan yang berlabel", async ({
  page,
}, info) => {
  await masukSebagai(page, "manajerData");
  await buka(page, "/peta?tab=neraca");
  await tungguTenang(page);
  const neraca = page.getByRole("region", { name: "Neraca pasokan" });
  test.skip(
    !(await neraca.getByText(/Perkiraan, bukan neraca resmi/).isVisible()),
    "Neraca terisi atau seri konsumsi belum ada",
  );
  await expect(neraca.getByText("Konsumsi rumah tangga").first()).toBeVisible();
  await page.screenshot({ path: info.outputPath("tab-neraca.png") });

  await buka(page, "/peta?tab=rute");
  await tungguTenang(page);
  await expect(page.getByText(/belum menjadi usulan sampai rencananya disimpan/)).toBeVisible();
  await expect(page.getByText("Perkiraan", { exact: true }).first()).toBeVisible();
  await page.screenshot({ path: info.outputPath("tab-rute.png") });

  await buka(page, "/peta?tab=optimasi");
  await expect(page.getByRole("list", { name: "Rute dalam rencana" })).toBeVisible({ timeout: 15_000 });
  await tungguTenang(page);
  await page.screenshot({ path: info.outputPath("tab-optimasi.png") });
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
