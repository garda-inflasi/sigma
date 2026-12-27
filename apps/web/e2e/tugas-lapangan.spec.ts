/**
 * Tugas lapangan (`/data/tugas`): koordinator membuat dan mengubah tugas lewat layar, dan hanya pemegang
 * `tugas.kelola` di wilayahnya yang bisa. Judul unik per putaran; `afterAll` menghapus barisnya lewat SQL karena
 * tugas tidak punya endpoint hapus.
 */
import type { Locator, Page } from "@playwright/test";
import {
  apiSebagai,
  buka,
  expect,
  jalankanSql,
  masukSebagai,
  test,
  type Akun,
} from "./fixtures";

const UNIK = Date.now().toString(36);
const AWALAN = `E2E tugas ${UNIK}`;

/** Tiga hari lagi pukul 10.00 WIB: selalu di masa depan dan di bawah batas satu tahun. */
const hari = new Date(Date.now() + 7 * 3_600_000 + 3 * 86_400_000)
  .toISOString()
  .slice(0, 10);
const TENGGAT = {
  ketikan: `${hari.split("-").reverse().join("/")} 10:00`,
  iso: `${hari}T03:00:00.000Z`,
};

interface Tugas {
  id: string;
  judul: string;
  pasar_id: string;
  petugas_id: string;
  komoditas: string[];
  tipe: string;
  tenggat: string;
  status: string;
}

/** Isi server, bukan isi layar. */
async function diServer(judul: string): Promise<Tugas[]> {
  const api = await apiSebagai("koordinator");
  const res = await api.get("lapangan/tugas/saya");
  expect(res.status()).toBe(200);
  const { data } = (await res.json()) as { data: Tugas[] };
  await api.dispose();
  return data.filter((t) => t.judul === judul);
}

/** Tugas lewat API, untuk tes yang tidak menguji pembuatannya. */
async function buatLewatApi(judul: string): Promise<Tugas> {
  const api = await apiSebagai("koordinator");
  const penerima = (await (await api.get("lapangan/tugas/penerima")).json()) as {
    data: { id: string; nama: string }[];
  };
  const petugas = penerima.data.find((p) => p.nama === "Aulia Rahman");
  expect(petugas, "petugas demo di wilayah koordinator").toBeDefined();
  const res = await api.post("lapangan/tugas", {
    data: {
      judul,
      pasar_id: "PSR-1171-01",
      petugas_ids: [petugas!.id],
      komoditas: ["BRS-MED"],
      tipe: "KONSUMEN",
      tenggat: TENGGAT.iso,
    },
  });
  expect(res.status()).toBe(201);
  await api.dispose();
  const [tugas] = await diServer(judul);
  return tugas;
}

const dialog = (page: Page) => page.locator("[data-slot=dialog-content]");
const pilihan = (d: Locator, grup: string, nama: string) =>
  d.getByRole("group", { name: grup }).getByRole("checkbox", { name: nama });

async function cariBaris(page: Page, judul: string): Promise<Locator> {
  await page.getByPlaceholder("Cari tugas, pasar, atau petugas").fill(judul);
  const baris = page.getByRole("row").filter({ hasText: judul });
  await expect(baris).toHaveCount(1);
  return baris;
}

test.afterAll(() => {
  jalankanSql(`DELETE FROM tugas_lapangan WHERE judul LIKE '${AWALAN}%'`);
});

test("koordinator membuat tugas; tersimpan dan tampil di daftar", async ({
  page,
}) => {
  const judul = `${AWALAN} baru`;
  await masukSebagai(page, "koordinator");
  await buka(page, "/data/tugas");
  await page.getByRole("button", { name: "Buat tugas" }).click();
  const d = dialog(page);
  await d.getByLabel(/Judul/).fill(judul);

  // Belum lengkap: ditahan di layar, tidak ada yang terkirim.
  await d.getByRole("button", { name: "Buat tugas" }).click();
  await expect(d.getByText("Pilih pasar.")).toBeVisible();
  await expect(d.getByText("Pilih minimal satu petugas.")).toBeVisible();
  expect(await diServer(judul)).toEqual([]);

  await d.getByRole("combobox", { name: /Pasar/ }).click();
  await page.getByRole("option", { name: /Pasar Peunayong/ }).click();
  await pilihan(d, "Petugas", "Aulia Rahman").check();
  await pilihan(d, "Komoditas", "Beras medium").check();
  await pilihan(d, "Komoditas", "Bawang merah").check();
  await d.getByLabel(/Tenggat/).fill(TENGGAT.ketikan);
  await d.getByLabel(/Tenggat/).blur();
  const jawab = page.waitForResponse(
    (r) =>
      r.url().endsWith("/lapangan/tugas") && r.request().method() === "POST",
  );
  await d.getByRole("button", { name: "Buat tugas" }).click();
  expect((await jawab).status()).toBe(201);
  await expect(d).toBeHidden();
  await expect(page.getByText("Tugas dikirim ke 1 petugas")).toBeVisible();

  const baris = await cariBaris(page, judul);
  await expect(baris).toContainText("Pasar Peunayong");
  await expect(baris).toContainText("Aulia Rahman");
  await expect(baris).toContainText("Belum mulai");
  await expect(baris).toContainText("0 dari 2");

  const tersimpan = await diServer(judul);
  expect(tersimpan).toHaveLength(1);
  expect(tersimpan[0]).toMatchObject({
    pasar_id: "PSR-1171-01",
    tipe: "KONSUMEN",
    status: "BELUM",
  });
  expect([...tersimpan[0].komoditas].sort()).toEqual(["BRS-MED", "BWM"]);
  expect(new Date(tersimpan[0].tenggat).toISOString()).toBe(TENGGAT.iso);
});

test("koordinator mengubah tugas; perubahan bertahan setelah halaman dimuat ulang", async ({
  page,
}) => {
  const lama = `${AWALAN} lama`;
  const baru = `${AWALAN} diubah`;
  const semula = await buatLewatApi(lama);
  await masukSebagai(page, "koordinator");
  await buka(page, "/data/tugas");
  await cariBaris(page, lama);
  await page.getByRole("button", { name: `Ubah ${lama}` }).click();
  const d = dialog(page);
  await expect(d.getByLabel(/Judul/)).toHaveValue(lama);
  await d.getByLabel(/Judul/).fill(baru);
  await d.getByRole("combobox", { name: /Petugas/ }).click();
  await page.getByRole("option", { name: "Maya Sari, S.Stat." }).click();
  await pilihan(d, "Komoditas", "Bawang merah").check();
  const jawab = page.waitForResponse((r) => r.request().method() === "PATCH");
  await d.getByRole("button", { name: "Simpan" }).click();
  expect((await jawab).status()).toBe(200);
  await expect(d).toBeHidden();

  await page.reload();
  const baris = await cariBaris(page, baru);
  await expect(baris).toContainText("Maya Sari, S.Stat.");
  await expect(baris).toContainText("0 dari 2");
  await page.getByPlaceholder("Cari tugas, pasar, atau petugas").fill(lama);
  await expect(page.getByRole("row").filter({ hasText: lama })).toHaveCount(0);

  const [sesudah] = await diServer(baru);
  expect(sesudah.id).toBe(semula.id);
  expect(sesudah.petugas_id).not.toBe(semula.petugas_id);
  // Yang tidak diganti di layar tidak ikut berubah.
  expect(sesudah).toMatchObject({
    pasar_id: semula.pasar_id,
    tipe: semula.tipe,
    tenggat: semula.tenggat,
  });
  expect(await diServer(lama)).toEqual([]);
});

const TANPA_IZIN: Akun[] = ["mahasiswa", "agregator", "manajerData"];

for (const akun of TANPA_IZIN) {
  test(`${akun} ditolak: halaman, daftar penerima, membuat, dan mengubah`, async ({
    page,
  }) => {
    const judul = `${AWALAN} tolak ${akun}`;
    const tugas = await buatLewatApi(judul);
    await masukSebagai(page, akun);
    await page.goto("/data/tugas");
    await expect(page).toHaveURL(/\/akses-ditolak/);
    await expect(page.getByRole("button", { name: "Buat tugas" })).toHaveCount(
      0,
    );

    const api = await apiSebagai(akun);
    expect((await api.get("lapangan/tugas/penerima")).status()).toBe(403);
    const buat = await api.post("lapangan/tugas", {
      data: {
        judul: `${judul} selundupan`,
        pasar_id: tugas.pasar_id,
        petugas_ids: [tugas.petugas_id],
        komoditas: tugas.komoditas,
        tipe: tugas.tipe,
        tenggat: TENGGAT.iso,
      },
    });
    expect(buat.status()).toBe(403);
    const ubah = await api.patch(`lapangan/tugas/${tugas.id}`, {
      data: { judul: `${judul} dibajak` },
    });
    expect(ubah.status()).toBe(403);
    await api.dispose();

    expect(await diServer(judul)).toEqual([tugas]);
    expect(await diServer(`${judul} selundupan`)).toEqual([]);
  });
}
