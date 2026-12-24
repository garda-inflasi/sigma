import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, within } from "@testing-library/react";
import type { MarkerResponse, NeracaResponse, RuteResponse } from "@/lib/api/spasial";
import { useUi } from "@/lib/stores/ui-store";
import {
  amplop,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { PetaPage } from "./peta-page";

const WILAYAH = "/v1/spasial/wilayah";

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const marker = (sisip: Partial<MarkerResponse> = {}): MarkerResponse => ({
  kode: "1171",
  nama: "KOTA BANDA ACEH",
  lat: 5.55,
  lng: 95.32,
  delta: 0,
  komoditas: "",
  status: "tanpa_data",
  punya_pasar: false,
  ...sisip,
});

const perubahan = (jendela_hari: number, perubahan_pct: number, status: string) => ({
  jendela_hari,
  sejak: "2026-11-22",
  perubahan_pct,
  status,
  komoditas_nama: perubahan_pct ? "Bawang merah" : null,
  jumlah_komoditas: 10,
});

const pasang = (
  markers: MarkerResponse[],
  denganHarga = true,
  neraca: NeracaResponse[] = [],
  rute: RuteResponse[] = [],
) => {
  useUi.setState({ lingkunganData: "prod" });
  api = pasangFetchPalsu({
    [`GET ${WILAYAH}`]: {
      ...amplop(markers),
      ml: {
        tersedia: true,
        data_utama: "DATASAFE",
        wilayah: {
          tersedia: true,
          items: [
            {
              wilayah_kode: "1171",
              tingkat: "KABUPATEN",
              komoditas_forecast: ["BWM"],
              perubahan: denganHarga
                ? [perubahan(7, 5.5, "waspada"), perubahan(30, 15.2, "defisit")]
                : [],
            },
          ],
        },
      },
    },
    "GET /v1/spasial/geometri": amplop({ type: "FeatureCollection", features: [] }),
    "GET /v1/spasial/neraca": amplop(neraca),
    "GET /v1/spasial/rute": amplop(rute),
    "GET /v1/spasial/kandidat-cold-storage": amplop([]),
    "GET /v1/spasial/titik-desa": amplop([]),
    "GET /v1/spasial/gangguan-jalan": amplop([]),
    "GET /v1/master/pasar": amplop([]),
    "GET /v1/cold-storage": amplop([]),
  });
};

const SABANG = marker({ kode: "1172", nama: "KOTA SABANG" });

describe("PetaPage: lapisan perubahan harga", () => {
  it("neraca kosong: peta langsung diwarnai perubahan harga terbit, dan jendelanya dapat diganti", async () => {
    pasang([marker(), SABANG]);
    const { user } = renderHalaman(<PetaPage />, { url: "/peta" });

    const peta = await screen.findByRole("list", { name: "Daftar wilayah di peta" });
    assert.ok(within(peta).getByText(/Kota Banda Aceh · Naik tajam · \+15,2%/));
    // Tanpa harga tetap jujur: bukan "stabil".
    assert.ok(within(peta).getByText(/Kota Sabang · Belum ada harga · –/));
    assert.ok(screen.getByText(/dibandingkan 30 hari sebelumnya, bukan prediksi/));

    await user.click(screen.getByRole("button", { name: "7 hari" }));
    assert.ok(within(peta).getByText(/Kota Banda Aceh · Naik · \+5,5%/));

    await user.click(screen.getByRole("button", { name: "Neraca pasokan" }));
    assert.ok(within(peta).getByText(/Kota Banda Aceh · Belum ada data · –/));
    assert.ok(screen.getByText(/Neraca pasokan belum diisi/));
  });

  it("neraca terisi: lapisan bawaan tetap neraca pasokan", async () => {
    pasang([marker({ status: "surplus", delta: -8 }), SABANG]);
    renderHalaman(<PetaPage />, { url: "/peta" });
    const peta = await screen.findByRole("list", { name: "Daftar wilayah di peta" });
    assert.ok(within(peta).getByText(/Kota Banda Aceh · Surplus · −8,0%/));
  });

  it("tanpa harga terbit: tetap neraca, tanpa pilihan jendela", async () => {
    pasang([marker()], false);
    renderHalaman(<PetaPage />, { url: "/peta" });
    const peta = await screen.findByRole("list", { name: "Daftar wilayah di peta" });
    assert.ok(within(peta).getByText(/Belum ada data/));
    assert.equal(screen.queryByRole("button", { name: "30 hari" }), null);
  });
});

const BERAS: NeracaResponse = {
  komoditas_kode: "BRS-MED",
  komoditas_nama: "Beras medium",
  kabupaten_kode: "1171",
  wilayah: "KOTA BANDA ACEH",
  periode: "2023-01-01",
  surplus_defisit_ton: -1243.8,
  delta_harga_pct: null,
  sumber: "PERKIRAAN",
  produksi_ton: 2.4,
  konsumsi_ton: 1246.2,
  tahun_produksi: 2023,
  tahun_konsumsi: 2026,
};

describe("PetaPage: perkiraan neraca", () => {
  it("lapisan neraca memakai perkiraan per komoditas bila neraca resmi kosong", async () => {
    pasang([marker(), SABANG], true, [BERAS]);
    const { user } = renderHalaman(<PetaPage />, { url: "/peta" });
    const peta = await screen.findByRole("list", { name: "Daftar wilayah di peta" });
    assert.equal(api.ke("GET", "/v1/spasial/neraca").length, 0);

    await user.click(screen.getByRole("button", { name: "Neraca pasokan" }));
    assert.ok(await within(peta).findByText(/Kota Banda Aceh.*−1\.243,8 ton/i));
    assert.ok(screen.getByText(/Perkiraan, bukan neraca resmi: produksi BPS 2023/));
    assert.ok(screen.getByRole("combobox", { name: "Komoditas neraca di peta" }));
  });

  it("tab Neraca menampilkan kedua sisi hitungan dan labelnya", async () => {
    pasang([marker()], true, [BERAS]);
    renderHalaman(<PetaPage />, { url: "/peta?tab=neraca" });
    assert.ok((await screen.findAllByText("1.246,2 ton")).length > 0);
    assert.ok(screen.getAllByText("Perkiraan").length > 0);
    assert.equal(screen.queryByText("Δ harga"), null);
  });

  it("tab Rute menandai usulan dari perkiraan", async () => {
    pasang([marker()], true, [BERAS], [
      {
        id: "perkiraan-BRS-MED-1108-1171", asal: "KABUPATEN ACEH BESAR", tujuan: "KOTA BANDA ACEH",
        komoditas_nama: "Beras medium", volume_ton: 1243.8, jarak_km: 52, jam_tempuh: 1.1, biaya: 271_000_000,
        perkiraan: true,
      },
    ]);
    renderHalaman(<PetaPage />, { url: "/peta?tab=rute" });
    assert.ok((await screen.findAllByText("1.243,8 ton")).length > 0);
    assert.ok(screen.getAllByText("Perkiraan").length > 0);
    assert.ok(screen.getByText(/belum menjadi usulan sampai rencananya disimpan/));
  });
});
