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
  penggunaSesi,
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
    assert.equal(window.location.pathname, "/eksekutif/daerah");
  });

  it("tab Daerah menampilkan peta 23 kab/kota, dampak agregat, dan analisis tetangga", async () => {
    pasang();
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif/daerah" });

    const peta = await screen.findByRole("list", {
      name: "Daftar wilayah di peta",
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

describe("ExecutiveDashboard: kartu tanpa angka resmi", () => {
  const kartu = async (label: string) => {
    const strip = await screen.findByRole("list", { name: "Ringkasan keputusan" });
    return within(strip).getByText(label).closest("li")!;
  };
  const beras = {
    tahun: 2026,
    produksi_gkg_ton: 1_515_669,
    produksi_beras_ton: 873_147,
    konsumsi_kg_per_kapita_minggu: 1.572,
    penduduk: 5_274_871,
    tahun_penduduk: 2020,
    konsumsi_rumah_tangga_ton: 432_373,
    rasio: 2.02,
    faktor_beras: 0.5761,
  };

  it("Pendorong terbesar: menyebut data andil BPS yang ditunggu", async () => {
    pasang();
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif" });
    await screen.findByText("Menunggu rilis data andil inflasi BPS");
    const isi = (await kartu("Pendorong terbesar")).textContent ?? "";
    assert.match(isi, /Belum dirilis.*Menunggu rilis data andil inflasi BPS/);
  });

  it("Defisit terbesar: perkiraan beras berlabel Estimasi BPS, tanpa perkiraan tidak berlabel", async () => {
    pasang();
    const { unmount } = renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif" });
    await screen.findByText("Belum ada data neraca");
    assert.equal(screen.queryByText("Estimasi BPS"), null);
    unmount();
    api.pulihkan();

    pasang();
    api.atur(
      "GET /v1/dashboard/eksekutif",
      amplop({ ...respons, perkiraan: { beras, apbd: null } }),
    );
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif" });
    await screen.findByText("Estimasi BPS");
    const isi = (await kartu("Defisit terbesar")).textContent ?? "";
    assert.match(isi, /Beras cukup.*Estimasi BPS.*belum ada neraca resmi/);
  });
});

describe("ExecutiveDashboard: keadaan kosong menunggu impor data resmi", () => {
  const hrefImpor = () =>
    screen
      .queryAllByRole("link", { name: /Impor data resmi/ })
      .map((a) => a.getAttribute("href"));

  it("pemegang sumber.kelola mendapat tautan ke tab impor yang sesuai", async () => {
    pasang();
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif" });
    await screen.findByText(
      "Belum ada data inflasi bulanan. Angka resmi masuk lewat impor dari BPS.",
    );
    assert.ok(hrefImpor().includes("/data/impor"));
    // Kartu "Inflasi vs sasaran" yang belum berdata juga membuka halaman impor.
    const strip = screen.getByRole("list", { name: "Ringkasan keputusan" });
    assert.equal(
      within(strip).getByRole("link", { name: /Inflasi vs sasaran/ }).getAttribute("href"),
      "/data/impor",
    );
  });

  it("tab Neraca: tautan neraca pangan dan ruang fiskal", async () => {
    pasang();
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif/neraca" });
    await screen.findByText(/^Belum ada data neraca pangan\./);
    assert.deepEqual(hrefImpor(), [
      "/data/impor/neraca-pangan",
      "/data/impor/ruang-fiskal",
    ]);
  });

  it("tab Neraca: angka terbit BPS dan DJPK tampil sebagai perkiraan, bukan neraca resmi", async () => {
    pasang();
    api.atur(
      "GET /v1/dashboard/eksekutif",
      amplop({
        ...respons,
        perkiraan: {
          beras: {
            tahun: 2026,
            produksi_gkg_ton: 1_515_669,
            produksi_beras_ton: 873_147,
            konsumsi_kg_per_kapita_minggu: 1.572,
            penduduk: 5_274_871,
            tahun_penduduk: 2020,
            konsumsi_rumah_tangga_ton: 432_373,
            rasio: 2.02,
            faktor_beras: 0.5761,
          },
          apbd: {
            tahun: 2026,
            ruang_fiskal_pct: 68.41,
            serapan_belanja_pct: 36.98,
            serapan_sejak: "2026-06-01",
            per_kabupaten: [
              { kode: "1107", nama: "Kab. Aceh Barat", ruang_fiskal_pct: 51, serapan_belanja_pct: 93.4 },
              { kode: "1118", nama: "Kab. Pidie Jaya", ruang_fiskal_pct: 61.9, serapan_belanja_pct: 39.3 },
            ],
          },
        },
      }),
    );
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif/neraca" });
    const beras = await screen.findByRole("region", { name: "Perkiraan beras" });
    assert.match(beras.textContent ?? "", /2,0 kali konsumsi rumah tangga/);
    assert.match(beras.textContent ?? "", /873\.147 ton/);
    assert.match(beras.textContent ?? "", /bukan angka surplus/);
    const apbd = screen.getByRole("region", { name: "APBD" });
    assert.match(apbd.textContent ?? "", /belum berubah sejak Juni 2026/);
    const baris = within(apbd).getAllByRole("row").slice(1);
    assert.match(baris[0].textContent ?? "", /Pidie Jaya/, "serapan terendah di atas");
    // Impor resmi tetap ditawarkan.
    assert.equal(hrefImpor().length, 2);
  });

  it("peran tanpa sumber.kelola tidak melihat tautan impor", async () => {
    pasang();
    renderHalaman(<ExecutiveDashboard />, {
      url: "/eksekutif/neraca",
      sesi: penggunaSesi({ role: "STRATEGIS_BI" }),
    });
    await screen.findByText(
      /^Belum ada data ruang fiskal per instrumen\./,
    );
    assert.deepEqual(hrefImpor(), []);
  });
});
