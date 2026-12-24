import assert from "node:assert/strict";
import { afterEach, beforeEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import {
  amplop,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { kueriRiwayat, FILTER_KOSONG } from "@/lib/api/riwayat-pipeline";
import {
  DialogRiwayatPipeline,
  teksBaruPerSumber,
  teksDurasi,
} from "./dialog-riwayat-pipeline";

const LATIH = {
  jenis: "LATIH",
  id: "latih-9",
  mulai: "2026-12-24T01:05:00Z",
  selesai: "2026-12-24T01:05:29Z",
  durasi_ms: 29019,
  status: "BERHASIL",
  pemicu: "CRAWLER",
  sumber: "SP2KP",
  dataset: "sp2kp_kemendag_harian",
  cycle_id: "C20261224T01Z",
  data_sampai: "2026-12-24",
  jumlah: 242,
  pesan: "Siklus live selesai",
  ringkasan: { pemenang: { gabungan_model: 200, sarimax: 42 }, mape_median: 1.27 },
};
const GAGAL = {
  ...LATIH,
  id: "latih-8",
  status: "GAGAL",
  pemicu: "MANUAL",
  sumber: null,
  cycle_id: null,
  jumlah: 0,
  pesan: "lock sedang dipegang worker lain",
  ringkasan: {},
};

let api: FetchPalsu;
beforeEach(() => {
  api = pasangFetchPalsu({
    "GET /v1/ml/riwayat": amplop({ items: [LATIH, GAGAL], total: 60, page: 1, limit: 25 }),
  });
});
afterEach(() => api.pulihkan());

const permintaan = () => api.ke("GET", "/v1/ml/riwayat").at(-1)!.query;

describe("teksBaruPerSumber", () => {
  const baris = (baris_baru_siklus: Record<string, number> | null) =>
    teksBaruPerSumber({ ...LATIH, jenis: "CRAWL" as const, baris_baru_siklus });

  it("menyebut tiap sumber, terbanyak dahulu, termasuk yang nol", () => {
    assert.equal(baris({ PIHPS: 0, BMKG: 74, SP2KP: 1465 }), "SP2KP 1.465, BMKG 74, PIHPS 0");
  });

  it("kosong untuk pelatihan dan crawl satu sumber", () => {
    assert.equal(baris(null), "");
    assert.equal(baris({ LAPANGAN: 3 }), "");
  });
});

describe("DialogRiwayatPipeline", () => {
  it("menampilkan pola training dan riwayat latih, termasuk yang gagal, dengan pemicunya", async () => {
    renderHalaman(<DialogRiwayatPipeline open onOpenChange={() => {}} />, {
      sesi: penggunaSesi({ role: "ADMIN_SISTEM" }),
    });
    const pola = within(await screen.findByRole("region", { name: "Pola training" }));
    assert.equal(pola.getAllByRole("listitem").length, 6);

    await screen.findByText("C20261224T01Z");
    const [, pertama, kedua] = screen.getAllByRole("row");
    assert.match(pertama.textContent ?? "", /08[.:]05[.:]29.*Berhasil.*Data baru crawlerSP2KP.*29,0 dtk.*242 deret terbit.*Gabungan model 200, SARIMAX 42/);
    assert.match(kedua.textContent ?? "", /Gagal.*Manual.*lock sedang dipegang/);
    assert.equal(permintaan().get("jenis"), "LATIH");
  });

  it("filter dan halaman dijalankan di server; mengubah filter kembali ke halaman pertama", async () => {
    const { user } = renderHalaman(<DialogRiwayatPipeline open onOpenChange={() => {}} />, {
      sesi: penggunaSesi({ role: "ADMIN_SISTEM" }),
    });
    await screen.findByText("C20261224T01Z");
    await user.click(screen.getByRole("button", { name: "Halaman berikutnya" }));
    await waitFor(() => assert.equal(permintaan().get("page"), "2"));

    await user.type(screen.getByRole("textbox", { name: "Cari riwayat" }), "lock");
    await waitFor(() => assert.equal(permintaan().get("cari"), "lock"));
    assert.equal(permintaan().get("page"), "1");

    await user.click(screen.getByRole("button", { name: /Hapus filter/ }));
    await waitFor(() => assert.equal(permintaan().get("jenis"), null));
    assert.equal(permintaan().get("cari"), null);
  });

  it("kueri hanya memuat filter yang terisi, dan durasi ditulis ringkas", () => {
    assert.equal(kueriRiwayat({ ...FILTER_KOSONG, status: "GAGAL" }, 1, 25), "page=1&limit=25&status=GAGAL");
    assert.deepEqual([teksDurasi(null), teksDurasi(28668), teksDurasi(192_000)], ["–", "28,7 dtk", "3 mnt 12 dtk"]);
  });
});
