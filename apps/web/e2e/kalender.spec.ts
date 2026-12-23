/**
 * Kalender Aceh: MANAJER_DATA menambah dan mengajukan peristiwa lewat UI, STRATEGIS_BPS (akun lain) menyetujui,
 * lalu peristiwa tampil di tab Kalender. Nama unik per putaran; `afterAll` mengarsipkan atau menghapus datanya
 * lewat API. Persetujuan menaikkan versi kalender, dan pengarsipan mengembalikan isinya seperti semula.
 */
import {
  apiSebagai,
  buka,
  expect,
  masukSebagai,
  test,
  tungguTenang,
} from "./fixtures";

interface Peristiwa {
  id: string;
  nama: string;
  status: string;
  versi: number;
}

// Huruf saja: angka empat digit dianggap tahun saat kode seri dibuat dari nama.
const UNIK = Date.now()
  .toString()
  .slice(-8)
  .replace(/\d/g, (d) => "ABCDEFGHIJ"[Number(d)]);
const NAMA = `Uji E2E ${UNIK}`;

/** Hari ini menurut WIB, sama dengan tanggal yang terpilih saat tab Kalender dibuka. */
const hariIni = new Date(Date.now() + 7 * 3_600_000).toISOString().slice(0, 10);
const ketikan = hariIni.split("-").reverse().join("/");

async function cari(): Promise<Peristiwa[]> {
  const api = await apiSebagai("manajerData");
  const res = await api.get(
    `kalender?q=${encodeURIComponent(NAMA)}&status=DRAF,DIAJUKAN,DISETUJUI,DITOLAK`,
  );
  expect(res.status()).toBe(200);
  const { data } = (await res.json()) as { data: Peristiwa[] };
  await api.dispose();
  return data.filter((p) => p.nama === NAMA);
}

test.describe.serial("Kalender Aceh", () => {
  test.afterAll(async () => {
    const pengelola = await apiSebagai("manajerData");
    const penyetuju = await apiSebagai("strategisBps");
    for (const p of await cari()) {
      let versi = p.versi;
      // Usulan yang terhenti di antrean ditolak dulu supaya bisa dihapus pengelola.
      if (p.status === "DIAJUKAN") {
        const res = await penyetuju.post(`kalender/${p.id}/tolak`, {
          data: { versi, alasan: "Pembersihan uji e2e" },
        });
        expect(res.ok()).toBe(true);
        versi = ((await res.json()) as { data: Peristiwa }).data.versi;
      }
      const res = await pengelola.delete(
        `kalender/${p.id}?versi=${versi}&alasan=${encodeURIComponent("Pembersihan uji e2e")}`,
      );
      expect(res.ok(), `bersihkan ${p.id}`).toBe(true);
    }
    await pengelola.dispose();
    await penyetuju.dispose();
  });

  test("manajer.data menambah dan mengajukan", async ({ page }) => {
    await masukSebagai(page, "manajerData");
    await buka(page, "/data/kalender?tab=daftar");
    await page.getByRole("button", { name: "Tambah peristiwa" }).click();
    const formulir = page.getByRole("dialog", { name: "Tambah peristiwa" });
    await formulir.getByLabel("Nama peristiwa").fill(NAMA);
    await formulir.getByLabel("Tanggal mulai").fill(ketikan);
    await formulir.getByRole("button", { name: "Simpan draf" }).click();

    const detail = page.getByRole("dialog", { name: NAMA });
    await expect(detail.getByText("Draf", { exact: true })).toBeVisible();
    await detail.getByRole("button", { name: "Ajukan", exact: true }).click();
    await expect(
      detail.getByText("Menunggu persetujuan", { exact: true }),
    ).toBeVisible();
    // Menyetujui bukan hak peran ini.
    await expect(detail.getByRole("button", { name: "Setujui" })).toHaveCount(0);
    expect((await cari()).map((p) => p.status)).toEqual(["DIAJUKAN"]);
  });

  test("strategis.bps menyetujui, lalu peristiwa tampil di tab Kalender", async ({
    page,
  }) => {
    await masukSebagai(page, "strategisBps");
    await buka(page, "/data/kalender?tab=persetujuan");
    const usulan = page.getByRole("article", { name: `Usulan ${NAMA}` });
    await expect(
      usulan.getByRole("table", { name: "Isi peristiwa baru" }),
    ).toBeVisible();
    await usulan.getByRole("button", { name: "Setujui" }).click();
    await expect(usulan).toHaveCount(0);
    expect((await cari()).map((p) => p.status)).toEqual(["DISETUJUI"]);

    await page.getByRole("tab", { name: "Kalender", exact: true }).click();
    await tungguTenang(page);
    await expect(
      page
        .getByRole("list", { name: "Peristiwa pada tanggal terpilih" })
        .getByText(NAMA),
    ).toBeVisible();
  });
});
