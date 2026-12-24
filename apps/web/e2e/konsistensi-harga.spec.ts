import { buka, expect, masukSebagai, test, tungguTenang } from "./fixtures";

type Sel = {
  komoditas_kode: string;
  kabupaten_kode: string;
  delta: number;
  harga: number;
  tanggal: string;
  sumber: string;
  sumber_resmi: string | null;
  perubahan_30_hari: number | null;
};
type Perubahan = {
  jendela_hari: number;
  komoditas_kode: string | null;
  perubahan_pct: number;
};

/** Angka harga yang sama harus sama di peta panas, peta wilayah, dan prioritas daerah. Hanya membaca. */
test("perubahan harga sama di semua halaman dan alasan siklus terkini", async ({
  page,
}, info) => {
  await masukSebagai(page, "superadmin");
  // Jawaban yang dipakai halaman itu sendiri, bukan permintaan buatan tes.
  const jawaban = async (potongan: string, url: string) => {
    const tunggu = page.waitForResponse(
      (r) => new URL(r.url()).pathname.endsWith(potongan) && r.ok(),
    );
    await buka(page, url);
    return (await tunggu).json();
  };

  const sel: Sel[] = (
    await jawaban("/dashboard/operasional/heatmap", "/operasional?tab=harga")
  ).data.sel;
  expect(sel.length).toBeGreaterThan(100);
  const peta = new Map(
    sel.map((s) => [`${s.kabupaten_kode}:${s.komoditas_kode}`, s]),
  );

  // Peta wilayah: komoditas yang paling bergerak dalam 30 hari per daerah.
  const wilayah =
    (await jawaban("/spasial/wilayah", "/peta")).ml?.wilayah?.items ?? [];
  let dicocokkan = 0;
  for (const w of wilayah)
    for (const p of (w.perubahan ?? []) as Perubahan[]) {
      const s = peta.get(`${w.kode ?? w.wilayah_kode}:${p.komoditas_kode}`);
      if (p.jendela_hari !== 30 || !s) continue;
      expect(
        s.perubahan_30_hari,
        `${s.kabupaten_kode}:${s.komoditas_kode}`,
      ).toBe(p.perubahan_pct);
      dicocokkan++;
    }
  info.annotations.push({ type: "cocok", description: `${dicocokkan} daerah` });
  expect(dicocokkan).toBeGreaterThan(10);

  await buka(page, "/operasional?tab=harga");
  const kotak = page
    .locator("section", { hasText: "Peta panas harga" })
    .getByRole("button", { name: /^.+, .+: [+−-]?\d/ });
  await expect(kotak.first()).toBeVisible();
  await kotak.first().hover();
  await expect(page.getByText(/dalam 30 hari/).first()).toBeVisible();
  await tungguTenang(page);
  await page.screenshot({ path: info.outputPath("peta-panas.png") });

  await page.getByRole("button", { name: /^Ruang kerja/ }).click();
  await expect(page.getByText(/Diperiksa .* WIB/).first()).toBeVisible();
  await page.screenshot({ path: info.outputPath("siklus.png") });
  await page.keyboard.press("Escape");
});
