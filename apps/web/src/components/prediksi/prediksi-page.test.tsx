import assert from "node:assert/strict";
import { afterEach, beforeEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import { useUi } from "@/lib/stores/ui-store";
import {
  amplop,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { PrediksiPage } from "./prediksi-page";

const ringkasan = (patch: object) => ({
  komoditas_kode: "CBM-KRT",
  komoditas_nama: "Cabai merah keriting",
  kabupaten_kode: "1171",
  horizon_hari: 14,
  harga_kini: 41000,
  tanggal_harga: "2026-12-21",
  proyeksi: 43050,
  perubahan_pct: 5.0,
  bawah_pct: -2.1,
  atas_pct: 12.3,
  model_nama: "Persistensi",
  model_versi: "0.2.0",
  mape: 3.46,
  sumber: "SIKLUS_ML",
  ...patch,
});

const TANPA_HARGA = ringkasan({
  komoditas_kode: "MYK-KMS",
  komoditas_nama: "Minyak goreng kemasan",
  harga_kini: null,
  tanggal_harga: null,
  proyeksi: 21000,
  perubahan_pct: null,
  bawah_pct: null,
  atas_pct: null,
  mape: null,
});

const DETAIL_TANPA_HARGA = {
  komoditas_kode: "CBM-KRT",
  komoditas_nama: "Cabai merah keriting",
  kabupaten_kode: "1171",
  kabupaten_nama: "KOTA BANDA ACEH",
  horizon_hari: 14,
  harga_kini: null,
  perubahan_pct: null,
  bawah_pct: null,
  atas_pct: null,
  seri: [{ tanggal: "2027-01-04", proyeksi: 43050, bawah: 40000, atas: 46000 }],
  faktor: [],
  narasi: "Proyeksi dari siklus ML.",
  model: {
    nama: "Persistensi",
    versi: "0.2.0",
    mape: null,
    dilatih: "2026-12-21T15:05:00Z",
  },
  rekomendasi: [],
  sumber: "SIKLUS_ML",
};

const TERBITAN = {
  id: "C20261221T15Z:CBM-KRT:1171",
  kode: null,
  komoditas_kode: "CBM-KRT",
  komoditas_nama: "Cabai merah keriting",
  nama: "Persistensi",
  versi: "0.2.0",
  mape: null,
  baseline_mape: null,
  mape_realisasi: null,
  n_evaluasi: 0,
  drift: null,
  status: "PRODUKSI",
  dilatih_pada: "2026-12-21T15:05:00Z",
  sumber: "SIKLUS_ML",
  catatan: "Terbit otomatis tiap jam.",
};

const galat = (status: number, message: string) => () =>
  new Response(JSON.stringify({ status, message }), {
    status,
    headers: { "Content-Type": "application/problem+json" },
  });

let f: FetchPalsu;
const pasang = (rute: Record<string, unknown>) => {
  f = pasangFetchPalsu({
    "GET /v1/ml/cycles": amplop({
      tersedia: false,
      alasan: "MODE_STAGING",
      items: [],
      total: 0,
      page: 1,
      limit: 24,
    }),
    "GET /v1/prediksi/ml": amplop({
      dikonfigurasi: false,
      tersedia: false,
      versi: "",
    }),
    "GET /v1/prediksi": amplop([ringkasan({}), TANPA_HARGA]),
    "GET /v1/prediksi/registri": amplop([TERBITAN]),
    "GET /v1/prediksi/CBM-KRT": amplop(DETAIL_TANPA_HARGA),
    ...rute,
  } as Parameters<typeof pasangFetchPalsu>[0]);
};

beforeEach(() => useUi.setState({ lingkunganData: "staging", mlInfo: null }));
afterEach(async () => {
  f.pulihkan();
  await new Promise((r) => setTimeout(r, 50));
});

const baris = async (nama: RegExp) =>
  (await screen.findByText(nama, { selector: "td *" })).closest("tr")!;

describe("/prediksi tanpa hasil training di lampiran (mode Staging)", () => {
  it("tab Komoditas: harga dan MAPE yang belum tercatat tampil sebagai tanda pisah", async () => {
    pasang({});
    renderHalaman(<PrediksiPage />, { url: "/prediksi?tab=komoditas" });

    const lengkap = await baris(/^Cabai merah keriting$/);
    assert.match(lengkap.textContent ?? "", /41\.000.*21 Des 2026.*43\.050/);
    assert.match(lengkap.textContent ?? "", /\+5,0%/);

    const kosong = await baris(/^Minyak goreng kemasan$/);
    assert.match(kosong.textContent ?? "", /21\.000/);
    assert.match(kosong.textContent ?? "", /–/);
    assert.doesNotMatch(kosong.textContent ?? "", /0,0%|Rp\s?0(?!\d)|NaN|null/);
  });

  it("tab Komoditas kosong menjelaskan kapan proyeksi terbit", async () => {
    pasang({ "GET /v1/prediksi": amplop([]) });
    renderHalaman(<PrediksiPage />, { url: "/prediksi?tab=komoditas" });

    assert.ok(await screen.findByText("Belum ada proyeksi harga"));
    assert.ok(screen.getByText(/Proyeksi terbit otomatis setelah siklus ML/));
  });

  it("tab Komoditas gagal dimuat menampilkan pesan server dan tombol coba lagi", async () => {
    pasang({ "GET /v1/prediksi": galat(400, "Kabupaten tidak dikenal.") });
    renderHalaman(<PrediksiPage />, { url: "/prediksi?tab=komoditas" });

    const panel = (
      await screen.findByText("Daftar proyeksi gagal dimuat.")
    ).closest<HTMLElement>('[role="alert"]')!;
    assert.ok(within(panel).getByText("Kabupaten tidak dikenal."));
    assert.ok(within(panel).getByRole("button"));
  });

  it("tab Proyeksi tanpa harga terakhir menyebut nilai proyeksi dan alasannya", async () => {
    pasang({});
    renderHalaman(<PrediksiPage />, { url: "/prediksi" });

    assert.ok(await screen.findByText(/Harga terakhir belum tercatat/));
    await waitFor(() =>
      assert.match(document.body.textContent ?? "", /diproyeksi Rp\s?43\.050/),
    );
    assert.ok(screen.getByText("Model ini tidak menghasilkan rincian faktor."));
  });

  it("tab Model: model terbitan siklus bertanda Otomatis, tanpa MAPE dan drift palsu", async () => {
    pasang({});
    renderHalaman(<PrediksiPage />, { url: "/prediksi?tab=model" });

    const tr = await baris(/^Cabai merah keriting$/);
    assert.ok(within(tr).getByText("Otomatis"));
    assert.doesNotMatch(tr.textContent ?? "", /0,00|0,0%|NaN/);
  });

  it("catatan demo membedakan sebagian dan seluruh data", async () => {
    pasang({
      "GET /v1/prediksi": amplop([ringkasan({ sumber: "DEMO" }), TANPA_HARGA]),
    });
    const { unmount } = renderHalaman(<PrediksiPage />, {
      url: "/prediksi?tab=komoditas",
    });
    assert.ok(await screen.findByText(/^Sebagian data demo/));
    unmount();
    f.pulihkan();

    pasang({
      "GET /v1/prediksi": amplop([ringkasan({ sumber: "DEMO" })]),
      "GET /v1/prediksi/registri": amplop([{ ...TERBITAN, sumber: "DEMO" }]),
    });
    renderHalaman(<PrediksiPage />, { url: "/prediksi?tab=komoditas" });
    assert.ok(await screen.findByText(/^Data demo/));
  });

  it("tab Model kosong dan gagal dimuat tidak menjadi layar kosong", async () => {
    pasang({ "GET /v1/prediksi/registri": amplop([]) });
    const { unmount } = renderHalaman(<PrediksiPage />, {
      url: "/prediksi?tab=model",
    });
    assert.ok(await screen.findByText("Belum ada model"));
    unmount();
    f.pulihkan();

    pasang({
      "GET /v1/prediksi/registri": galat(404, "Rute tidak ditemukan."),
    });
    renderHalaman(<PrediksiPage />, { url: "/prediksi?tab=model" });
    assert.ok(await screen.findByText("Registri model gagal dimuat."));
    assert.ok(screen.getByText("Rute tidak ditemukan."));
  });
});
