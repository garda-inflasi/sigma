import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, within } from "@testing-library/react";
import { amplop, pasangFetchPalsu, renderHalaman, type FetchPalsu } from "@/test/render";
import { PedagangPanel } from "./pedagang-panel";
import { SatuanPanel } from "./satuan-panel";

const SATUAN = "/v1/master/satuan";
const PEDAGANG = "/v1/master/pedagang";

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const barisBerisi = async (teks: string) => {
  const sel = await screen.findAllByText(teks);
  const baris = sel.map((s) => s.closest("tr")).find(Boolean);
  assert.ok(baris, `baris "${teks}" tidak ada di tabel`);
  return within(baris as HTMLElement);
};

describe("SatuanPanel", () => {
  it("menampilkan jumlah komoditas yang memakai satuan", async () => {
    api = pasangFetchPalsu({ [`GET ${SATUAN}`]: amplop([{ id: "1", kode: "kg", nama: "Kilogram", jumlah_komoditas: 1234 }]) });
    renderHalaman(<SatuanPanel />, { url: "/master/satuan" });
    assert.ok((await barisBerisi("Kilogram")).getByText("1.234"));
  });

  it("tetap tampil bila server tidak mengirim jumlah komoditas", async () => {
    api = pasangFetchPalsu({ [`GET ${SATUAN}`]: amplop([{ kode: "ltr", nama: "Liter" }]) });
    renderHalaman(<SatuanPanel />, { url: "/master/satuan" });
    assert.ok((await barisBerisi("Liter")).getByText("0"));
  });
});

describe("PedagangPanel", () => {
  it("menampilkan pasar dan jumlah entri, dan meminta halaman ke server", async () => {
    api = pasangFetchPalsu({
      [`GET ${PEDAGANG}`]: amplop([
        { id: "7", pasar_id: "PSR-1", pasar_nama: "Pasar Peunayong", kode: "P-01", nama: "Cut Nyak", aktif: true, jumlah_entri: 42 },
      ]),
      "GET /v1/master/pasar": amplop([]),
      "GET /v1/master/wilayah": amplop([]),
    });
    renderHalaman(<PedagangPanel />, { url: "/master/pedagang" });
    const baris = await barisBerisi("Cut Nyak");
    assert.ok(baris.getByText("Pasar Peunayong"));
    assert.ok(baris.getByText("42"));
    assert.equal(api.ke("GET", PEDAGANG)[0].query.get("page"), "1");
  });

  it("tetap tampil bila pasar, nama, dan jumlah entri tidak dikirim", async () => {
    api = pasangFetchPalsu({
      [`GET ${PEDAGANG}`]: amplop([{ id: 8, kode: "P-02", aktif: false }]),
      "GET /v1/master/pasar": amplop([]),
      "GET /v1/master/wilayah": amplop([]),
    });
    renderHalaman(<PedagangPanel />, { url: "/master/pedagang" });
    const baris = await barisBerisi("P-02");
    assert.ok(baris.getByText("Tanpa nama"));
    assert.ok(baris.getByText("0"));
  });
});
