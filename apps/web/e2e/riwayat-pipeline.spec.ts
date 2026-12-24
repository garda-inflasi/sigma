import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

/** Modal pola dan riwayat pelatihan di /crawler: terbaru di atas, filter dijalankan di server. Hanya membaca. */
test("riwayat latih dan crawl dapat disaring, terbaru di atas", async ({ page }, info) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/crawler");
  await tungguTenang(page);
  await expect(page.getByRole("button", { name: /Pola & riwayat latih/i })).toHaveCount(0);
  await page.getByRole("button", { name: /^Aksi lain/ }).click();
  await expect(page.getByRole("menuitem", { name: "Backfill riwayat" })).toBeVisible();
  await page.screenshot({ path: info.outputPath("menu.png") });
  await page.getByRole("menuitem", { name: "Pola & Riwayat Latih" }).click();
  const modal = page.getByRole("dialog", { name: "Pola dan riwayat pelatihan ML" });
  await expect(modal.getByRole("region", { name: "Pola training" }).getByRole("listitem")).toHaveCount(6);
  const baris = modal.locator("tbody tr");
  await expect(baris.first()).toContainText("Latih ML");
  await page.screenshot({ path: info.outputPath("latih.png") });

  await modal.getByRole("combobox", { name: "Jenis" }).click();
  await page.getByRole("option", { name: "Crawl data" }).click();
  await expect(baris.first()).toContainText("Crawl");
  await modal.getByRole("combobox", { name: "Sumber" }).click();
  await page.getByRole("option", { name: "SP2KP", exact: true }).click();
  await expect(baris.first()).toContainText("Crawl SP2KP");
  await expect(modal.locator("tbody tr", { hasNotText: "SP2KP" })).toHaveCount(0);

  // Urutan server: waktu selesai menurun.
  const hasil = await page.evaluate(async () => {
    const r = await fetch("/api/v1/ml/riwayat?limit=100");
    return (await r.json()).data.items.map((i: { mulai: string; selesai: string | null }) =>
      Date.parse(i.selesai ?? i.mulai),
    );
  });
  expect(hasil.length).toBeGreaterThan(0);
  expect(hasil).toEqual([...hasil].sort((a, b) => b - a));
  await page.screenshot({ path: info.outputPath("crawl.png") });
});
