import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, within } from "@testing-library/react";
import type { OptimasiResponse } from "@/lib/api/spasial";
import {
  amplop,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { OptimasiPanel } from "./optimasi-panel";

const RUTE = "/v1/spasial/optimasi-rute";

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const ruas = (moda: "DARAT" | "LAUT") => ({
  moda,
  dari: "A",
  ke: "B",
  sumber: moda === "LAUT" ? "DATA_PENYEBERANGAN" : "VALHALLA_OSM",
  dialihkan: false,
  terblokir: false,
  geometry: {
    type: "LineString" as const,
    coordinates: [[95.3, 5.5], [95.34, 5.82]] as [number, number][],
  },
});

const rencana: OptimasiResponse = {
  komoditas_kode: "CBM-KRT",
  komoditas_nama: "Cabai merah keriting",
  periode: "2026-11-01",
  rute: [
    {
      asal_kode: "1172", asal: "KOTA SABANG", tujuan_kode: "1171", tujuan: "KOTA BANDA ACEH",
      volume_ton: 180, jarak_km: 52.6, jam_tempuh: 4.5, biaya: 39_765_600,
      sumber_jarak: "MULTIMODA", segmen: [ruas("DARAT"), ruas("LAUT")],
      alasan_dampak: "Jalan Balohan ambles",
    },
    {
      asal_kode: "1106", asal: "KABUPATEN ACEH TENGAH", tujuan_kode: "1107", tujuan: "KABUPATEN ACEH BARAT",
      volume_ton: 108, jarak_km: 171, jam_tempuh: 3.7, biaya: 77_565_600,
      sumber_jarak: "ESTIMASI", segmen: [], alasan_dampak: null,
    },
  ],
  total_volume_ton: 288,
  total_biaya: 117_331_200,
  belum_terpenuhi: [],
  surplus_sisa: [],
  biaya_pembanding: null,
  penghematan_persen: null,
  optimasi_id: null,
  optimasi_kode: null,
  status_mesin: "TERHUBUNG",
  keterangan_sumber: "Jaringan jalan.",
  tarif_ton_km: 4200,
};

describe("OptimasiPanel", () => {
  it("menampilkan rute dengan kapal, gangguan, dan jarak perkiraan; baris dapat dipilih", async () => {
    api = pasangFetchPalsu({ "GET /v1/spasial/neraca": amplop([]), [`GET ${RUTE}`]: amplop([]), [`POST ${RUTE}`]: amplop(rencana) });
    const { user } = renderHalaman(<OptimasiPanel markers={[]} />, { url: "/peta" });
    // Rencana komoditas bawaan dihitung sendiri saat tab dibuka, tanpa disimpan.
    await screen.findByRole("list", { name: "Rute dalam rencana" });
    assert.deepEqual(api.ke("POST", RUTE).map((p) => p.body), [{ komoditas_kode: "BRS-MED" }]);
    await user.click(screen.getByRole("button", { name: "Hitung rute optimal" }));

    const daftar = await screen.findByRole("list", { name: "Rute dalam rencana" });
    const [laut, darat] = within(daftar).getAllByRole("button");
    assert.match(laut.textContent ?? "", /Kota Sabang.*Kota Banda Aceh.*dengan kapal/);
    assert.match(laut.textContent ?? "", /Terkena gangguan: Jalan Balohan ambles/);
    assert.match(darat.textContent ?? "", /171,0 km \(perkiraan\)/);
    assert.ok(screen.getByText(/tarif kapal belum termasuk.*Garis 1 rute belum dapat digambar/));
    const legenda = screen.getByRole("list", { name: "Legenda garis rute" });
    assert.match(legenda.textContent ?? "", /Jalur utama.*Kapal penyeberangan/);
    assert.deepEqual(api.ke("POST", RUTE)[1].body, { komoditas_kode: "BRS-MED" });

    await user.click(laut);
    assert.equal(laut.getAttribute("aria-pressed"), "true");
    await user.click(laut);
    assert.equal(laut.getAttribute("aria-pressed"), "false");
  });
});
