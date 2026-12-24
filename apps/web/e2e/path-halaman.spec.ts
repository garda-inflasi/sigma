import { KABUPATEN, KOMODITAS } from "../src/lib/data/reference";
import { TAB_HALAMAN, hrefHalaman } from "../src/lib/rute/halaman";
import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

/** Tab, status, dan objek ada di path; URL lama ber-query dialihkan. Hanya membaca. */

test("setiap tab setiap halaman terbuka langsung dari path-nya", async ({
  page,
  galat,
}) => {
  test.setTimeout(120_000);
  await masukSebagai(page, "superadmin");
  // Yang diuji hanya path → tab. Data tidak diminta: 60 halaman beruntun melewati batas laju API (429).
  galat.izinkan(/503|401/);
  await page.route("**/api/v1/**", (r) =>
    r.request().url().endsWith("/stream")
      ? r.continue()
      : r.fulfill({ status: 503, json: { code: "503", message: "uji path" } }),
  );
  for (const [dasar, daftar] of Object.entries(TAB_HALAMAN))
    for (const [i, tab] of daftar.entries()) {
      // Tab ini hanya ada bila hasil training tersedia; diuji dengan data asli di bawah.
      if (dasar === "/operasional" && tab === "proyeksi") continue;
      const path = hrefHalaman(dasar, { tab });
      const res = await page.goto(path, { waitUntil: "domcontentloaded" });
      expect(res?.status(), path).toBe(200);
      const tablist = page
        .getByRole("tablist")
        .filter({ has: page.locator('[role=tab][aria-selected="true"]') })
        .first();
      await expect(tablist, path).toBeVisible();
      expect(new URL(page.url()).pathname, path).toBe(path);
      // Tab pertama hanya terpilih pada path dasar; tab lain tidak boleh jatuh ke tab pertama.
      const pertama = tablist.getByRole("tab").first();
      if (i === 0) await expect(pertama, path).toHaveAttribute("aria-selected", "true");
      else await expect(pertama, path).toHaveAttribute("aria-selected", "false");
    }
});

test("URL lama dialihkan, segmen tak dikenal 404", async ({ page, galat }) => {
  galat.izinkan(/401/);
  await masukSebagai(page, "superadmin");
  for (const [lama, baru] of [
    ["/crawler?tab=siklus", "/crawler/siklus"],
    ["/operasional?tab=harga&kabupaten_kode=1171", "/operasional/harga?kabupaten_kode=1171"],
    ["/data/harga?status=DIAJUKAN", "/data/harga/diajukan"],
    ["/ews?severity=KRITIS", "/ews/kritis"],
    ["/data/indikator?id=BPS%3Antp", "/data/indikator/BPS:ntp"],
    ["/intervensi?siklus=surplus&tab=tabel", "/intervensi/surplus/tabel"],
    ["/peta?wilayah=1106&tab=neraca", "/peta/neraca/1106"],
    ["/audit?entitas=pengguna&entitas_id=u-1", "/audit/pengguna/u-1"],
    ["/policy-brief?susun=1", "/policy-brief/susun"],
  ]) {
    const res = await page.goto(lama, { waitUntil: "domcontentloaded" });
    expect(res?.status(), lama).toBe(200);
    const u = new URL(page.url());
    expect(u.pathname + u.search, lama).toBe(baru);
  }
  for (const path of ["/crawler/tidak-ada", "/ews/kritis/x", "/profil/admin"]) {
    expect((await page.request.get(path)).status(), path).toBe(404);
  }
});

test("pindah tab tidak memuat ulang halaman; muat ulang, kembali, dan sidebar tetap benar", async ({
  page,
}) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/crawler");
  await tungguTenang(page);
  const terpilih = page.locator('main [role=tab][aria-selected="true"]').first();
  const awal = await terpilih.textContent();
  // Penanda di DOM: hilang bila halaman dipasang ulang.
  await page.locator("main > *").first().evaluate((el) => (el.id = "penanda"));
  await page.getByRole("tablist").first().getByRole("tab").nth(1).click();
  await expect(page).toHaveURL(/\/crawler\/siklus$/);
  await expect(page.locator("#penanda")).toHaveCount(1);
  await expect(terpilih).not.toHaveText(awal!);
  await page.reload();
  await expect(page).toHaveURL(/\/crawler\/siklus$/);
  await expect(terpilih).not.toHaveText(awal!);

  // Sidebar ke halaman dasar, lalu tombol kembali.
  await page.locator('aside a[href="/crawler"], nav a[href="/crawler"]').first().click();
  await expect(page).toHaveURL(/\/crawler$/);
  await expect(terpilih).toHaveText(awal!);
  await page.goBack();
  await expect(page).toHaveURL(/\/crawler\/siklus$/);
  await expect(terpilih).not.toHaveText(awal!);
});

test("filter dan tab operasional tidak saling menghapus", async ({ page }) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/operasional?kabupaten_kode=1171");
  await page.getByRole("tab", { name: /^Harga/ }).click();
  await expect(page).toHaveURL(/\/operasional\/harga\?kabupaten_kode=1171$/);
  await page.getByRole("button", { name: /Reset/ }).first().click();
  await expect(page).toHaveURL(/\/operasional\/harga$/);
});

test("peta: pilihan wilayah masuk path dan ikut saat pindah tab", async ({
  page,
}) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/peta/1106");
  await tungguTenang(page);
  await page.getByRole("tab", { name: /Neraca/ }).first().click();
  await expect(page).toHaveURL(/\/peta\/neraca\/1106$/);
});

test("peta panas membuka prediksi untuk komoditas dan daerah yang diklik", async ({
  page,
}) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/operasional/harga");
  await tungguTenang(page);
  const sel = page
    .locator("section", { hasText: "Peta panas harga" })
    .getByRole("button", { name: /^.+, .+: [+−-]?\d/ })
    .nth(5);
  const [, nama, daerah] = (await sel.getAttribute("aria-label"))!.match(
    /^(.+), (.+): /,
  )!;
  const komoditas = KOMODITAS.find((k) => k.nama === nama)!.kode;
  const kabupaten = KABUPATEN.find((k) => k.nama === daerah)!.kode;
  await sel.click();
  await expect(page).toHaveURL(
    hrefHalaman("/prediksi", { komoditas, kabupaten }),
  );
  await tungguTenang(page);
});

test("tab yang menunggu data asli juga terbuka dari path-nya", async ({
  page,
}) => {
  await masukSebagai(page, "superadmin");
  for (const path of ["/operasional/proyeksi", "/eksekutif/proyeksi"]) {
    await buka(page, path);
    await expect(
      page.getByRole("tab", { name: /^Proyeksi/ }).first(),
    ).toHaveAttribute("aria-selected", "true");
  }
});

test("komponen data: detail, brief, dan prediksi mengikuti path", async ({
  page,
}, info) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/data/indikator/BPS:ntp");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/\/data\/indikator$/);

  await buka(page, "/policy-brief/susun");
  await expect(page.getByRole("dialog")).toContainText("Draf policy brief");
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/\/policy-brief$/);

  await buka(page, "/prediksi/CBR-RWT/1174");
  await tungguTenang(page);
  await expect(page.getByRole("combobox").first()).toBeVisible();
  await page.screenshot({ path: info.outputPath("prediksi.png") });
  await page.getByRole("tab", { name: /Simulasi/ }).click();
  await expect(page).toHaveURL(/\/prediksi\/simulasi\/CBR-RWT\/1174$/);
});

test("menyegarkan data server setelah pindah tab tidak memuat ulang halaman", async ({
  page,
  galat,
}) => {
  galat.izinkan(/401/);
  await masukSebagai(page, "superadmin");
  await buka(page, "/profil/mfa");
  await tungguTenang(page);
  await page.getByRole("tab", { name: "Edit Profil" }).click();
  await expect(page).toHaveURL(/\/profil$/);
  await page.evaluate(() => ((window as { penanda?: number }).penanda = 1));
  // Penyimpanannya dipalsukan; yang diuji adalah router.refresh() sesudahnya.
  await page.route("**/api/auth/me", async (r) => {
    if (r.request().method() !== "PATCH") return r.continue();
    const { user } = await (await page.request.get("/api/auth/me")).json();
    return r.fulfill({ json: { user: { ...user, nama: "Nama Uji" } } });
  });
  const segar = page.waitForResponse(
    (r) => r.request().headers()["rsc"] === "1" && r.url().includes("/profil"),
  );
  await page.getByLabel(/^Nama/).first().fill("Nama Uji");
  await page.getByRole("button", { name: /^Simpan/ }).click();
  expect((await segar).ok()).toBe(true);
  await tungguTenang(page);
  await expect(page).toHaveURL(/\/profil$/);
  await expect(page.getByRole("tab", { name: "Edit Profil" })).toHaveAttribute("aria-selected", "true");
  expect(
    await page.evaluate(() => (window as { penanda?: number }).penanda),
    "halaman tidak dimuat ulang",
  ).toBe(1);
});
