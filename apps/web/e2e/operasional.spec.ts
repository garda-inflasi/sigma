/**
 * /operasional selama petugas dan gudang belum mencatat apa pun: kartu, tab Pasokan, dan tab Validasi memakai data
 * resmi yang berlabel. Dilewati bila basis data uji sudah memuat entri petugas.
 */
import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

test("tanpa entri petugas: kartu, Pasokan, dan Validasi memakai data resmi berlabel", async ({
  page,
}, info) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/operasional");
  const kartu = page.getByRole("list", { name: "Indikator operasional" });
  await expect(kartu).toBeVisible();
  await tungguTenang(page);
  test.skip(
    !(await kartu.getByText(/^Harga resmi \d/).isVisible()),
    "Sudah ada entri petugas atau belum ada harga resmi",
  );
  await expect(kartu.getByText("Harga SP2KP dan PIHPS cocok")).toBeVisible();
  await expect(kartu.getByText("Belum ada stok yang dicatat")).toBeVisible();
  await expect(kartu.getByText("0,0%")).toHaveCount(0);
  // Nilai akhir, sebab teksnya menghitung naik.
  const cocok = await kartu
    .getByRole("listitem")
    .filter({ hasText: "Harga SP2KP dan PIHPS cocok" })
    .locator("[aria-label$='%']")
    .getAttribute("aria-label");
  expect(cocok).toMatch(/^\d+,\d%$/);
  await page.screenshot({ path: info.outputPath("ringkasan.png") });

  await buka(page, "/operasional?tab=pasokan");
  await tungguTenang(page);
  await expect(page.getByText(/Perkiraan, bukan neraca resmi/)).toBeVisible();
  await expect(page.getByText(/Produksi ±/).first()).toBeVisible();
  await expect(page.getByText("Usulan rute, belum disimpan")).toBeVisible();
  await page.screenshot({ path: info.outputPath("pasokan.png") });

  await buka(page, "/operasional?tab=validasi");
  await tungguTenang(page);
  await expect(page.getByText("Antrean validasi kosong")).toBeVisible();
  await expect(page.getByRole("columnheader", { name: "PIHPS" })).toBeVisible();
  await page.screenshot({ path: info.outputPath("validasi.png") });

  await buka(page, "/operasional?tab=pasokan&kabupaten_kode=1171");
  await tungguTenang(page);
  await expect(page.getByText(/Produksi ±/).first()).toBeVisible();
  await page.screenshot({ path: info.outputPath("pasokan-1171.png") });
});
