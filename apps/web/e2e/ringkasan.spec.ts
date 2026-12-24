import { buka, expect, masukSebagai, test } from "./fixtures";

/** Tab Ringkasan: kartu tanpa angka resmi menyebut alasannya, dan baris data terkini tidak menggeser halaman. */

test("kartu Pendorong terbesar dan Defisit terbesar menyebut keadaan datanya", async ({ page }) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/eksekutif");
  const strip = page.getByRole("list", { name: "Ringkasan keputusan" });
  const pendorong = strip.getByRole("listitem").filter({ hasText: "Pendorong terbesar" });
  await expect(pendorong).toContainText(/Menunggu rilis data andil inflasi BPS|poin ke inflasi/, { timeout: 30_000 });
  const defisit = strip.getByRole("listitem").filter({ hasText: "Defisit terbesar" });
  if ((await defisit.innerText()).includes("Beras")) await expect(defisit).toContainText("Estimasi BPS");
  await page.screenshot({ path: test.info().outputPath("desktop.png") });
});

test("baris data terkini muat di ponsel dan tidak menggeser kartu saat data tiba", async ({ page }) => {
  await masukSebagai(page, "superadmin");
  await page.clock.install();
  let muat = 0;
  page.on("response", (r) => {
    if (r.url().includes("/v1/dashboard/eksekutif")) muat += 1;
  });
  for (const width of [390, 1280]) {
    await page.setViewportSize({ width, height: 844 });
    await page.addInitScript(() => {
      const w = window as unknown as { geser: number };
      w.geser = 0;
      new PerformanceObserver((l) => {
        for (const e of l.getEntries() as (PerformanceEntry & { value: number })[]) w.geser += e.value;
      }).observe({ type: "layout-shift", buffered: true });
    });
    await buka(page, "/eksekutif");
    const baris = page.getByLabel("Data terkini");
    await expect(baris).toContainText("Model dilatih", { timeout: 30_000 });
    for (const butir of await baris.locator("div").all()) {
      const kotak = (await butir.boundingBox())!;
      expect(kotak.x + kotak.width).toBeLessThanOrEqual(width);
    }
    const strip = page.getByRole("list", { name: "Ringkasan keputusan" });
    const sebelum = (await strip.boundingBox())!.y;
    const geser = () => page.evaluate(() => (window as unknown as { geser: number }).geser);
    const geserAwal = await geser();
    expect(geserAwal, `pergeseran muatan pertama pada ${width}px`).toBeLessThan(0.1);
    // Muat ulang otomatis tiap 5 menit.
    const muatAwal = muat;
    await page.clock.fastForward(5 * 60_000 + 2_000);
    await expect.poll(() => muat).toBeGreaterThan(muatAwal);
    expect((await strip.boundingBox())!.y).toBe(sebelum);
    expect(await geser()).toBe(geserAwal);
    await page.screenshot({ path: test.info().outputPath(`lebar-${width}.png`) });
  }
});
