import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { TugasPage } from "./tugas-page";

const PATH = "/v1/lapangan/tugas";
let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const besok = new Date(Date.now() + 86_400_000).toISOString();
const tugas = (sisip = {}) => ({
  id: "7",
  kode: null,
  judul: "Survei pagi",
  pasar_id: "PSR-1",
  pasar_nama: "Pasar Satu",
  petugas_id: "p-1",
  komoditas: ["BWM"],
  tenggat: besok,
  status: "BELUM",
  target: 1,
  terisi: 0,
  tipe: "KONSUMEN",
  ...sisip,
});

const pasar = (kode: string, nama: string, kabupaten_kode: string) => ({
  id: kode,
  kode,
  nama,
  kabupaten_kode,
  lat: 5,
  lng: 95,
  radius_meter: 400,
  aktif: true,
  kecamatan_kode: null,
  kecamatan_nama: null,
  versi: 1,
});

function pasang(sisip: Record<string, unknown> = {}) {
  api = pasangFetchPalsu({
    [`GET ${PATH}/saya`]: amplop([
      tugas(),
      tugas({ id: "8", judul: "Survei lama", status: "SELESAI", terisi: 1 }),
    ]),
    [`GET ${PATH}/penerima`]: amplop([
      { id: "p-1", nama: "Cut Nyak", kabupaten_kode: "1171" },
      { id: "p-2", nama: "Teuku Umar", kabupaten_kode: "1171" },
    ]),
    "GET /v1/master/pasar": amplop([
      pasar("PSR-1", "Pasar Satu", "1171"),
      pasar("PSR-9", "Pasar Jauh", "1172"),
    ]),
    "GET /v1/master/wilayah": amplop([]),
    "GET /v1/master/komoditas": amplop([
      {
        id: "BWM",
        kode: "BWM",
        nama: "Bawang merah",
        kategori: "BUMBU",
        satuan: "kg",
        harga_acuan: 40_000,
        pilot: false,
        shelf_life_hari: 7,
        versi: 1,
        status: "AKTIF",
      },
    ]),
    ...sisip,
  });
}

const render = () =>
  renderHalaman(<TugasPage />, {
    url: "/data/tugas",
    sesi: penggunaSesi({ role: "OPS_KOORDINATOR", kabupatenKode: "1171" }),
  });

describe("halaman tugas lapangan", () => {
  it("menampilkan tugas dengan nama petugas; tugas selesai tidak bisa diubah", async () => {
    pasang();
    render();
    await screen.findByText("Survei pagi");
    assert.equal((await screen.findAllByText("Cut Nyak")).length, 2);
    assert.ok(screen.getByRole("button", { name: "Ubah Survei pagi" }));
    assert.equal(
      screen.queryByRole("button", { name: "Ubah Survei lama" }),
      null,
    );
  });

  it("nama petugas tetap tampil bila daftar petugas datang sesudah daftar tugas", async () => {
    let lepas = () => {};
    const ditahan = new Promise<void>((r) => (lepas = r));
    pasang({
      [`GET ${PATH}/penerima`]: async () => {
        await ditahan;
        return amplop([{ id: "p-1", nama: "Cut Nyak", kabupaten_kode: "1171" }]);
      },
    });
    render();
    await screen.findByText("Survei pagi");
    assert.equal(screen.queryByText("Cut Nyak"), null);
    lepas();
    assert.equal((await screen.findAllByText("Cut Nyak")).length, 2);
  });

  it("tanpa izin tidak memuat apa pun", () => {
    pasang();
    renderHalaman(<TugasPage />, {
      url: "/data/tugas",
      sesi: penggunaSesi({ role: "OPS_MAHASISWA" }),
    });
    assert.ok(screen.getByText("Tidak ada akses"));
    assert.equal(api.panggilan.length, 0);
  });

  it("membuat satu tugas untuk beberapa petugas", async () => {
    let badan: Record<string, unknown> = {};
    pasang({
      [`POST ${PATH}`]: (req: { body: Record<string, unknown> }) => {
        badan = req.body;
        return amplop({
          dibuat: [{ id: "9", petugas_id: "p-1" }],
          sudah_ada: ["p-2"],
        });
      },
    });
    const { user } = render();
    await user.click(await screen.findByRole("button", { name: "Buat tugas" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(await within(dialog).findByLabelText(/Judul/), "Survei");
    const kirim = within(dialog).getByRole("button", { name: "Buat tugas" });
    await user.click(kirim);
    await within(dialog).findByText("Pilih pasar.");
    assert.ok(within(dialog).getByText("Pilih minimal satu petugas."));

    await user.click(within(dialog).getByRole("combobox", { name: /Pasar/ }));
    assert.equal(screen.queryByRole("option", { name: /Pasar Jauh/ }), null);
    await user.click(await screen.findByRole("option", { name: /Pasar Satu/ }));
    await user.click(
      within(dialog).getByRole("checkbox", { name: "Pilih semua (2)" }),
    );
    await user.click(
      within(dialog).getByRole("checkbox", { name: "Bawang merah" }),
    );
    await user.type(
      within(dialog).getByLabelText(/Tenggat/),
      "31/12/2099 10:00",
    );
    await user.tab();
    await user.click(kirim);
    await screen.findByText(
      "Tugas dikirim ke 1 petugas; 1 sudah punya tugas ini",
    );
    assert.deepEqual(badan, {
      judul: "Survei",
      pasar_id: "PSR-1",
      petugas_ids: ["p-1", "p-2"],
      komoditas: ["BWM"],
      tipe: "KONSUMEN",
      tenggat: "2099-12-31T03:00:00.000Z",
    });
    await waitFor(() => assert.equal(screen.queryByRole("dialog"), null));
  });

  it("mengubah hanya yang diganti dan menampilkan penolakan server", async () => {
    const badan: unknown[] = [];
    pasang({
      [`PATCH ${PATH}/7`]: (req: { body: unknown }) => {
        badan.push(req.body);
        return galatApi(409, "CONFLICT", "sudah ada harga yang tercatat");
      },
    });
    const { user } = render();
    await user.click(
      await screen.findByRole("button", { name: "Ubah Survei pagi" }),
    );
    const dialog = await screen.findByRole("dialog");
    await user.click(
      await within(dialog).findByRole("combobox", { name: /Petugas/ }),
    );
    await user.click(await screen.findByRole("option", { name: "Teuku Umar" }));
    await user.click(within(dialog).getByRole("button", { name: "Simpan" }));
    await within(dialog).findByText(/sudah ada harga yang tercatat/);
    assert.deepEqual(badan, [{ petugas_id: "p-2" }]);
  });
});
