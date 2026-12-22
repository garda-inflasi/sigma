import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import {
  PATH_PEMERATAAN,
  type SimulasiPemerataanBody,
} from "@/lib/api/pemerataan";
import { mockAnalisisPemerataan } from "@/lib/api/pemerataan-mock";
import {
  amplop,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
  type PermintaanFetch,
} from "@/test/render";
import { PemerataanPanel } from "./pemerataan-panel";

const SIMULASI = `${PATH_PEMERATAAN}/simulasi`;

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const pasang = () => {
  api = pasangFetchPalsu({
    [`GET ${PATH_PEMERATAAN}`]: (req: PermintaanFetch) =>
      amplop(
        mockAnalisisPemerataan({
          komoditas_kode: req.query.get("komoditas") ?? undefined,
        }),
      ),
    [`POST ${SIMULASI}`]: (req: PermintaanFetch) =>
      amplop(mockAnalisisPemerataan(req.body as SimulasiPemerataanBody, true)),
  });
};

describe("PemerataanPanel (/peta, lapisan Pemerataan)", () => {
  it("menampilkan aliran surplus → defisit yang dapat dipilih beserta paket solusi", async () => {
    pasang();
    const { user } = renderHalaman(<PemerataanPanel />, {
      url: "/peta?tab=pemerataan",
    });

    const daftar = await screen.findByRole("list", {
      name: "Aliran surplus ke defisit",
    });
    const aliran = within(daftar).getAllByRole("button");
    assert.equal(aliran.length, 13);
    assert.match(
      aliran[0].textContent ?? "",
      /Kab\. Aceh Tengah.*Kota Banda Aceh.*Cabai merah keriting · 105,6 ton/,
    );
    assert.ok(
      aliran.some((a) =>
        /Kab\. Aceh Besar.*Kota Sabang.*dengan kapal/.test(a.textContent ?? ""),
      ),
      "aliran lewat kapal ditandai",
    );
    await user.click(aliran[0]);
    assert.equal(aliran[0].getAttribute("aria-pressed"), "true");
    await user.click(aliran[0]);
    assert.equal(aliran[0].getAttribute("aria-pressed"), "false");

    const paket = screen.getByRole("list", { name: "Paket solusi pemerataan" });
    assert.match(paket.textContent ?? "", /#1Kota Banda Aceh/);
    assert.match(
      paket.textContent ?? "",
      /Redistribusi antardaerah · Pelepasan stok cold storage · Operasi pasar murah/,
    );
    assert.ok(screen.getByText("Kondisi dasar"));
    assert.equal(api.ke("GET", PATH_PEMERATAAN)[0].query.toString(), "");
  });

  it("simulasi mengirim efektivitas, batas jam, gangguan, dan penyesuaian lalu menampilkan selisih dampak", async () => {
    pasang();
    const { user } = renderHalaman(<PemerataanPanel />, {
      url: "/peta?tab=pemerataan",
    });
    await screen.findByRole("list", { name: "Aliran surplus ke defisit" });

    fireEvent.change(
      screen.getByRole("slider", { name: /Efektivitas penyaluran/ }),
      { target: { value: "80" } },
    );
    await user.type(
      screen.getByRole("textbox", { name: "Batas waktu tempuh (jam)" }),
      "12",
    );
    const gangguan = screen.getByRole("group", {
      name: "Gangguan jalan tambahan",
    });
    const gayo = within(gangguan).getByRole("button", {
      name: "Kab. Gayo Lues",
    });
    await user.click(gayo);
    assert.equal(gayo.getAttribute("aria-pressed"), "true");

    await user.click(
      screen.getByRole("button", { name: "Tambah penyesuaian" }),
    );
    await user.click(
      screen.getByRole("combobox", { name: "Wilayah penyesuaian 1" }),
    );
    await user.click(
      await screen.findByRole("option", { name: "Kab. Aceh Tengah" }),
    );
    await user.type(
      screen.getByRole("textbox", { name: "Perubahan neraca 1 (ton)" }),
      "-50",
    );

    await user.click(screen.getByRole("button", { name: "Jalankan simulasi" }));
    await waitFor(() => assert.equal(api.ke("POST", SIMULASI).length, 1));
    assert.deepEqual(api.ke("POST", SIMULASI)[0].body, {
      efektivitas: 0.8,
      maks_jam_tempuh: 12,
      gangguan_tambahan: ["1113"],
      penyesuaian: [{ kabupaten_kode: "1106", ton: -50 }],
    });

    assert.ok(await screen.findByText("Dampak simulasi"));
    assert.ok(screen.getByText("Hasil simulasi"));
    const dampak = screen.getByText("Penurunan inflasi provinsi").parentElement;
    assert.match(
      dampak?.textContent ?? "",
      /−0,\d{3} pp\s*\([+−±]0,\d{3} pp vs dasar\)/,
    );
    assert.match(
      screen.getByText(/Skenario dipakai server/).textContent ?? "",
      /efektivitas 80%, maks 12 jam, gangguan 1 wilayah, 1 penyesuaian neraca/,
    );
    // Batas 12 jam: aliran yang lebih lama tidak ikut.
    const daftar = screen.getByRole("list", {
      name: "Aliran surplus ke defisit",
    });
    assert.ok(within(daftar).getAllByRole("button").length < 13);

    await user.click(screen.getByRole("button", { name: "Kondisi dasar" }));
    assert.ok(screen.getByText("Kondisi dasar"));
    assert.equal(screen.queryByText("Dampak simulasi"), null);
  });

  it("menolak batas jam di luar 0–240 tanpa memanggil server", async () => {
    pasang();
    const { user } = renderHalaman(<PemerataanPanel />, {
      url: "/peta?tab=pemerataan",
    });
    await screen.findByRole("list", { name: "Aliran surplus ke defisit" });
    await user.type(
      screen.getByRole("textbox", { name: "Batas waktu tempuh (jam)" }),
      "500",
    );
    await user.click(screen.getByRole("button", { name: "Jalankan simulasi" }));
    assert.match(
      (await screen.findByRole("alert")).textContent ?? "",
      /paling lama 240 jam/,
    );
    assert.equal(api.ke("POST", SIMULASI).length, 0);
  });
});
