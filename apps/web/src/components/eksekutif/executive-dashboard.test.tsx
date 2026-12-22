import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, it } from "node:test";
import { screen, within } from "@testing-library/react";
import type { RingkasanEksekutifResponse } from "@/lib/api/eksekutif";
import { PATH_PEMERATAAN } from "@/lib/api/pemerataan";
import {
  mockAnalisisPemerataan,
  mockTambahanEksekutif,
} from "@/lib/api/pemerataan-mock";
import {
  amplop,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { ExecutiveDashboard } from "./executive-dashboard";

const GEOJSON = "/geojson/aceh-kabupaten.geojson";

const respons: RingkasanEksekutifResponse = {
  demo: false,
  inflasi: null,
  neraca: null,
  fiskal: null,
  ews: { KRITIS: 1 },
  intervensi: {},
  siklus_dominan: "tekanan",
  ...mockTambahanEksekutif(),
};

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const pasang = () => {
  api = pasangFetchPalsu({
    "GET /v1/dashboard/eksekutif": amplop(respons),
    [`GET ${PATH_PEMERATAAN}`]: amplop(mockAnalisisPemerataan()),
    [`GET ${GEOJSON}`]: JSON.parse(
      readFileSync(join(process.cwd(), "public", GEOJSON), "utf8"),
    ),
  });
};

describe("ExecutiveDashboard: Ringkasan Dewan Pengarah per daerah", () => {
  it("tab Ringkasan memuat prioritas teratas yang membuka tab Daerah", async () => {
    pasang();
    const { user, router } = renderHalaman(<ExecutiveDashboard />, {
      url: "/eksekutif",
    });

    const daftar = await screen.findByRole("list", {
      name: "Daftar prioritas perbaikan",
    });
    assert.equal(within(daftar).getAllByRole("button").length, 3);
    const strip = screen.getByRole("list", { name: "Ringkasan keputusan" });
    assert.match(strip.textContent ?? "", /Prioritas perbaikanKota Banda Aceh/);

    await user.click(within(daftar).getAllByRole("button")[1]);
    assert.ok(router.replace.some((h) => h.includes("tab=daerah")));
  });

  it("tab Daerah menampilkan peta 23 kab/kota, dampak agregat, dan analisis tetangga", async () => {
    pasang();
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif?tab=daerah" });

    const peta = await screen.findByRole("group", {
      name: "Peta inflasi dan neraca 23 kabupaten/kota Aceh",
    });
    assert.equal(within(peta).getAllByRole("button").length, 23);
    assert.ok(
      screen.getByRole("heading", { name: "Dampak agregat pemerataan" }),
    );
    assert.ok(
      screen.getByRole("heading", {
        name: "Analisis tetangga & solusi pemerataan",
      }),
    );
    assert.ok(
      screen.getByRole("heading", { name: "Kota Banda Aceh" }),
      "prioritas teratas terpilih",
    );
  });
});
