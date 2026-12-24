import { buka, expect, masukSebagai, test } from "./fixtures";

/** Kata waktu ("hari ini", "besok", "lusa") mengikuti tanggal WIB saat dibaca, bukan saat siklus ML berjalan. */

const BULAN = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];
const tanggalId = (geser: number) => {
  const d = new Date(Date.now() + 7 * 3_600_000 + geser * 86_400_000);
  return `${d.getUTCDate()} ${BULAN[d.getUTCMonth()]} ${d.getUTCFullYear()}`;
};

test("penyebab kalender di Peta daerah dihitung terhadap hari ini", async ({ page }) => {
  await masukSebagai(page, "superadmin");
  await buka(page, "/eksekutif/daerah");
  const kalender = page.getByRole("listitem").filter({ hasText: /\(kalender/i }).first();
  await expect(kalender).toBeVisible({ timeout: 30_000 });
  const teks = (await kalender.innerText()).replace(/\s+/g, " ");
  test.info().annotations.push({ type: "teks", description: teks });
  console.log(teks);
  for (const [, tanggal] of teks.matchAll(/besok \(([^)]+)\)/g)) expect(tanggal).toBe(tanggalId(1));
  for (const [, tanggal] of teks.matchAll(/lusa \(([^)]+)\)/g)) expect(tanggal).toBe(tanggalId(2));
  for (const [, n, tanggal] of teks.matchAll(/(\d+) hari lagi \(([^)]+)\)/g)) expect(tanggal).toBe(tanggalId(Number(n)));
  // Setiap hitungan mundur menyertakan tanggalnya, jadi selalu dapat diperiksa.
  expect(teks).not.toMatch(/(besok|lusa|hari lagi)\./);
});

test("halaman yang dibiarkan terbuka mengambil ulang data saat tanggal WIB berganti", async ({ page }) => {
  await masukSebagai(page, "superadmin");
  // Jam browser mulai 23.59.45 WIB dan tetap berjalan; interval muat ulang biasa (≥20 detik) belum sempat jatuh.
  const hari = Math.floor((Date.now() + 7 * 3_600_000) / 86_400_000);
  await page.clock.install({ time: hari * 86_400_000 + 17 * 3_600_000 - 15_000 });
  const saat: number[] = [];
  page.on("request", (r) => {
    if (/\/v1\/kalender/.test(r.url()) && r.method() === "GET") saat.push(Date.now());
  });
  const mulai = Date.now();
  await page.goto("/data/kalender");
  await expect.poll(() => saat.length, { timeout: 10_000 }).toBeGreaterThan(0);
  await expect.poll(() => saat.filter((t) => t - mulai > 14_000).length, { timeout: 18_000 }).toBeGreaterThan(0);
});
