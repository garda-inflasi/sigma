import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

/** Penampil dataset memperlihatkan tahun data yang tersimpan, termasuk hasil backfill. Hanya membaca. */
test("dataset SP2KP dan DJPK menampilkan data 2024 dan 2025", async ({ page }, info) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/crawler");
  await tungguTenang(page);
  await page.getByRole("button", { name: /Jelajahi Semua Dataset/ }).first().click();
  const modal = page.getByRole("dialog", { name: /Dataset crawler/ });
  for (const sumber of ["DJPK", "SP2KP"]) {
    await modal.getByRole("combobox", { name: "Pilih sumber" }).click();
    await page.getByRole("option", { name: sumber, exact: true }).click();
    const tahun = modal.getByRole("group", { name: "Tahun data tersimpan" });
    await expect(tahun.getByRole("button", { name: /^2025/ })).toBeVisible();
    await tahun.getByRole("button", { name: /^2024/ }).click();
    await expect(modal.getByRole("combobox", { name: "Pilih run" })).toContainText("2024");
    // Isi tabel harus milik sumber ini; baris sumber sebelumnya tidak boleh tersisa selama berkas dimuat.
    const lain = sumber === "SP2KP" ? "DJPK" : "SP2KP";
    await expect(modal.locator("tbody tr", { hasText: lain })).toHaveCount(0, { timeout: 500 });
    await expect(modal.locator("tbody tr", { hasText: sumber }).first()).toBeVisible();
    await expect(modal.locator("tbody tr").first()).toContainText("2024");
    await page.screenshot({ path: info.outputPath(`${sumber}.png`) });
  }
});
