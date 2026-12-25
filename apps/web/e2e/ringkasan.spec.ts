import { buka, expect, jalankanSql, masukSebagai, pakaiData, test } from "./fixtures";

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

/**
 * Keadaan produksi yang dipesan tempatnya oleh kerangka halaman: siklus ML selesai, tanggal harga terakhir, serta
 * inflasi dan perkiraan beras dari angka BPS. Tiap bagian hanya dibuat bila DB uji belum punya, lalu dihapus lagi.
 */
const TANDA = "UJI-E2E-RINGKASAN";
const KONSUMSI_BERAS =
  "konsumsi_pengeluaran_komoditi_aceh_2018_2025:beras_beras_lokal_kualitas_unggul_impor_konsumsi_perkotaan_perdesaan";

test.beforeAll(() => {
  jalankanSql(`
    INSERT INTO ml_training_cycles (cycle_id, cycle_timestamp, data_cutoff, status, target_inflasi)
    SELECT '${TANDA}', NOW() - INTERVAL '1 hour', CURRENT_DATE - 1, 'BERHASIL', 'INDEKS_PANGAN'
     WHERE NOT EXISTS (SELECT 1 FROM ml_training_cycles WHERE status IN ('BERHASIL', 'SEBAGIAN'));
    INSERT INTO crawl_runs (run_id, crawler, sumber, dataset, crawl_date, mulai, selesai, status, jumlah_baru, last_available_date, pemicu)
    SELECT '${TANDA}', 'uji', 'SP2KP', 'sp2kp_kemendag_harian', CURRENT_DATE, NOW(), NOW(), 'FRESH', 1, CURRENT_DATE - 1, 'JADWAL'
     WHERE NOT EXISTS (SELECT 1 FROM crawl_runs WHERE dataset = 'sp2kp_kemendag_harian');
    INSERT INTO inflasi_bulanan (wilayah_kode, periode, ihk, inflasi_mtm, inflasi_yoy, inflasi_ytd, sumber)
    SELECT '11', DATE '2099-01-01', 110, 0.2, 2.5, 1.9, 'BPS'
     WHERE NOT EXISTS (SELECT 1 FROM inflasi_bulanan WHERE wilayah_kode = '11' AND sumber <> 'DEMO');
    INSERT INTO penduduk_wilayah (wilayah_kode, tahun, jumlah, sumber)
    SELECT '11', 2025, 5500000, '${TANDA}'
     WHERE NOT EXISTS (SELECT 1 FROM penduduk_wilayah WHERE wilayah_kode = '11');
    INSERT INTO indikator_makro (sumber, dataset, kunci, indikator, wilayah_kode, periode, frekuensi, nilai, satuan, run_id)
    SELECT 'BPS', 'uji', v.kunci, v.kunci, '11', DATE '2025-01-01', 'TAHUNAN', v.nilai, 'uji', '${TANDA}'
      FROM (VALUES ('produksi_padi', 1700000::float8), ('${KONSUMSI_BERAS}', 1.7::float8)) v(kunci, nilai)
     WHERE NOT EXISTS (SELECT 1 FROM indikator_makro i WHERE i.kunci = v.kunci AND i.wilayah_kode = '11');`);
});

test.afterAll(() => {
  jalankanSql(`
    DELETE FROM ml_training_cycles WHERE cycle_id = '${TANDA}';
    DELETE FROM crawl_runs WHERE run_id = '${TANDA}';
    DELETE FROM inflasi_bulanan WHERE periode = DATE '2099-01-01';
    DELETE FROM penduduk_wilayah WHERE sumber = '${TANDA}';
    DELETE FROM indikator_makro WHERE run_id = '${TANDA}';`);
});

test("baris data terkini muat di ponsel dan tidak menggeser kartu saat data tiba", async ({ page }) => {
  await pakaiData(page, "prod");
  await masukSebagai(page, "superadmin");
  await page.clock.install();
  // Banner alert KRITIS menambah tinggi topbar saat alertnya tiba; itu di luar yang diukur di sini.
  await page.route(/\/v1\/ews\?.*severity=KRITIS/, async (rute) => {
    const res = await rute.fetch();
    await rute.fulfill({ response: res, json: { ...(await res.json()), data: [] } });
  });
  let muat = 0;
  page.on("response", (r) => {
    if (r.url().includes("/v1/dashboard/eksekutif")) muat += 1;
  });
  // Sekali saja: init script menumpuk, dan dua pengamat menghitung pergeseran yang sama dua kali.
  await page.addInitScript(() => {
    const w = window as unknown as { geser: number };
    w.geser = 0;
    new PerformanceObserver((l) => {
      for (const e of l.getEntries() as (PerformanceEntry & { value: number })[]) w.geser += e.value;
    }).observe({ type: "layout-shift", buffered: true });
  });
  for (const width of [390, 1280]) {
    await page.setViewportSize({ width, height: 844 });
    await buka(page, "/eksekutif");
    const baris = page.getByLabel("Data terkini");
    await expect(baris).toContainText("Model dilatih", { timeout: 30_000 });
    for (const butir of await baris.locator("div").all()) {
      const kotak = (await butir.boundingBox())!;
      expect(kotak.x + kotak.width).toBeLessThanOrEqual(width);
    }
    const strip = page.getByRole("list", { name: "Ringkasan keputusan" });
    const geser = () => page.evaluate(() => (window as unknown as { geser: number }).geser);
    const keadaan = async () => ({ y: (await strip.boundingBox())!.y, geser: await geser() });
    // Animasi masuk halaman dan angka yang menghitung naik masih bergerak sesaat; ukur sesudah diam.
    let diam = { y: NaN, geser: NaN };
    await expect(async () => {
      const lama = await keadaan();
      await new Promise((r) => setTimeout(r, 400));
      diam = await keadaan();
      expect(diam).toEqual(lama);
    }).toPass();
    const { y: sebelum, geser: geserAwal } = diam;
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
