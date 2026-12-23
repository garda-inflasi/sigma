import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, within } from "@testing-library/react";
import type { MarkerResponse } from "@/lib/api/spasial";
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

const prediksi = (horizon: number, perubahan_pct: number, status: string) => ({
  horizon,
  tanggal: "2026-12-29",
  perubahan_pct,
  status,
  komoditas_nama: perubahan_pct ? "Bawang merah" : null,
  jumlah_komoditas: 10,
  dari_model: 2,
});

const pasang = (markers: MarkerResponse[], denganPrediksi = true) => {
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
              prediksi: denganPrediksi
                ? [prediksi(7, 5.5, "waspada"), prediksi(30, 15.2, "defisit")]
                : [],
            },
          ],
        },
      },
    },
    "GET /v1/spasial/geometri": amplop({ type: "FeatureCollection", features: [] }),
    "GET /v1/spasial/rute": amplop([]),
    "GET /v1/spasial/kandidat-cold-storage": amplop([]),
    "GET /v1/spasial/titik-desa": amplop([]),
    "GET /v1/spasial/gangguan-jalan": amplop([]),
    "GET /v1/master/pasar": amplop([]),
    "GET /v1/cold-storage": amplop([]),
  });
};

const SABANG = marker({ kode: "1172", nama: "KOTA SABANG" });

describe("PetaPage: lapisan prediksi", () => {
  it("neraca kosong: peta langsung diwarnai prediksi model, dan horizonnya dapat diganti", async () => {
    pasang([marker(), SABANG]);
    const { user } = renderHalaman(<PetaPage />, { url: "/peta" });

    const peta = await screen.findByRole("list", { name: "Daftar wilayah di peta" });
    assert.ok(within(peta).getByText(/Kota Banda Aceh · Naik · \+5,5%/));
    // Tanpa prediksi tetap jujur: bukan "stabil".
    assert.ok(within(peta).getByText(/Kota Sabang · Belum ada prediksi · –/));
    assert.ok(screen.getByText(/2 dari 10 deret harga memakai model/));

    await user.click(screen.getByRole("button", { name: "30 hari" }));
    assert.ok(within(peta).getByText(/Kota Banda Aceh · Naik tajam · \+15,2%/));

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

  it("siklus tanpa prediksi: tetap neraca, tanpa pilihan horizon", async () => {
    pasang([marker()], false);
    renderHalaman(<PetaPage />, { url: "/peta" });
    const peta = await screen.findByRole("list", { name: "Daftar wilayah di peta" });
    assert.ok(within(peta).getByText(/Belum ada data/));
    assert.equal(screen.queryByRole("button", { name: "30 hari" }), null);
  });
});
