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

// ── Konteks kesegaran, model terbaik, kartu kendala, dan kab/kota (API baru) ──

const KONTEKS_SEGAR = {
  cutoff_data: "2026-12-21",
  tanggal_data_terakhir: "2026-12-21",
  umur_data_hari: 1,
  data_basi: false,
  model_terpilih: {
    nama: "Holt-Winters",
    family: "holt_winters",
    versi: "0.3.0 · C20261222T01Z",
    mape_pct: 3.1,
    mae_idr: 820,
    rmse_idr: 1010,
    r2: 0.81,
    horizon_hari: 14,
    dilatih_pada: "2026-12-22T01:19:51Z",
    cutoff_data: "2026-12-21",
    jumlah_sampel_crawler: 88,
    jumlah_sampel_lapangan: 12,
    bobot_ensemble: { holt_winters: 1 },
    proporsi_sumber: { crawler: 0.88, lapangan: 0.12 },
    kandidat: [
      {
        family: "naive",
        nama: "naive",
        mape_pct: 4.2,
        n_fold: 5,
        menang: false,
      },
      {
        family: "holt_winters",
        nama: "holt_winters",
        mape_pct: 3.1,
        n_fold: 5,
        menang: true,
      },
    ],
    metode_seleksi: "walk-forward backtest",
    sumber: "SIKLUS_ML",
  },
  seri_crawler: [
    { tanggal: "2026-12-20", nilai: 40800, sumber: "SRC-BI" },
    { tanggal: "2026-12-21", nilai: 41000, sumber: "SRC-BI" },
  ],
  seri_lapangan: [{ tanggal: "2026-12-19", nilai: 40500, n: 3 }],
  jalur_proyeksi: [
    {
      horizon_hari: 1,
      tanggal: "2026-12-22",
      nilai: 41200,
      bawah: 40000,
      atas: 42500,
    },
    {
      horizon_hari: 14,
      tanggal: "2027-01-04",
      nilai: 43050,
      bawah: 40000,
      atas: 46000,
    },
  ],
  kartu_kendala: [
    {
      kelompok: "CUACA",
      judul: "Curah hujan tinggi di sentra",
      arah: "NAIK",
      kontribusi_pct: 2.4,
      kontribusi_rp: 980,
      skor: 0.62,
      sumber_bukti: ["BMKG", "OPEN_METEO"],
      ringkasan: "Hujan lebat tiga hari di Aceh Besar menghambat panen.",
      bukti: { curah_hujan_mm: 112.5, hari_hujan: 3 },
    },
    {
      kelompok: "NERACA",
      judul: "Surplus pasokan tetangga",
      arah: "TURUN",
      kontribusi_pct: -1.1,
      kontribusi_rp: -450,
      skor: 0.4,
      sumber_bukti: ["Surplus-Defisit", "Tetangga"],
      ringkasan: "Aceh Besar surplus 12 ton.",
      bukti: {},
    },
  ],
  peringatan: [],
  kabupaten_tersedia: ["1171", "1174"],
};

const DETAIL_SEGAR = {
  ...DETAIL_TANPA_HARGA,
  harga_kini: 41000,
  tanggal_harga: "2026-12-21",
  perubahan_pct: 5.0,
  bawah_pct: -2.4,
  atas_pct: 12.2,
  sumber: "SIKLUS_ML",
  ...KONTEKS_SEGAR,
};

const DETAIL_BASI = {
  ...DETAIL_SEGAR,
  sumber: "DEMO",
  cutoff_data: "2026-11-09",
  tanggal_data_terakhir: "2026-11-09",
  umur_data_hari: 43,
  data_basi: true,
  seri_crawler: [],
  seri_lapangan: [],
  jalur_proyeksi: [],
  kartu_kendala: [],
  peringatan: [
    {
      kode: "DATA_BASI",
      pesan:
        "Data terakhir 9 Nov 2026 (43 hari lalu); proyeksi tidak mencerminkan harga terkini.",
    },
    { kode: "DATA_DEMO", pesan: "Proyeksi berasal dari data demo." },
  ],
};

describe("/prediksi konteks proyeksi (mode Staging, API baru)", () => {
  it("lencana Cutoff Data Terkini menyebut tanggal dari server dan umurnya; tanpa peringatan basi", async () => {
    pasang({ "GET /v1/prediksi/CBM-KRT": amplop(DETAIL_SEGAR) });
    renderHalaman(<PrediksiPage />, { url: "/prediksi" });

    const cutoff = await screen.findByRole("group", {
      name: "Cutoff Data Terkini",
    });
    assert.match(cutoff.textContent ?? "", /21 Des 2026/);
    assert.match(cutoff.textContent ?? "", /1 hari lalu/);
    assert.equal(
      screen.queryByRole("alert", { name: "Peringatan proyeksi" }),
      null,
    );
  });

  it("lencana Model Terbaik Aktif: nama, versi, MAPE, proporsi sumber, dan penantang", async () => {
    pasang({ "GET /v1/prediksi/CBM-KRT": amplop(DETAIL_SEGAR) });
    const { user } = renderHalaman(<PrediksiPage />, { url: "/prediksi" });

    const model = await screen.findByRole("group", {
      name: "Model Terbaik Aktif",
    });
    assert.match(model.textContent ?? "", /Holt-Winters/);
    assert.match(model.textContent ?? "", /C20261222T01Z/);
    assert.match(model.textContent ?? "", /MAPE 3,1%/);
    assert.match(model.textContent ?? "", /Crawler 88%.*Lapangan 12%/);

    await user.click(
      within(model).getByRole("button", { name: /Penantang \(2\)/ }),
    );
    const daftar = within(model).getByRole("list", { name: "Penantang model" });
    assert.match(daftar.textContent ?? "", /Persistensi \(naive\).*MAPE 4,2%/);
    const pemenang = within(daftar).getByText("Pemenang").closest("li")!;
    assert.match(pemenang.textContent ?? "", /Holt-Winters/);
  });

  it("grafik memuat Data Crawler, Data Harga Lapangan (Tim), proyeksi, dan penanda cutoff", async () => {
    pasang({ "GET /v1/prediksi/CBM-KRT": amplop(DETAIL_SEGAR) });
    renderHalaman(<PrediksiPage />, { url: "/prediksi" });

    const legenda = await screen.findByRole("list", { name: "Legenda grafik" });
    assert.ok(within(legenda).getByText("Data Crawler"));
    assert.match(
      legenda.textContent ?? "",
      /Data Harga Lapangan \(Tim\) · 1 hari/,
    );
    assert.match(legenda.textContent ?? "", /Proyeksi \+ rentang/);
    assert.match(legenda.textContent ?? "", /Cutoff 21 Des 2026/);
    // Deskripsi panel memakai kab/kota dari server, bukan teks tetap.
    assert.ok(screen.getByText("Kota Banda Aceh, 14 hari ke depan"));
  });

  it("kartu kendala: arah naik/turun, badge sumber bukti, kontribusi, dan bukti yang bisa dibuka", async () => {
    pasang({ "GET /v1/prediksi/CBM-KRT": amplop(DETAIL_SEGAR) });
    const { user } = renderHalaman(<PrediksiPage />, { url: "/prediksi" });

    const daftar = await screen.findByRole("list", { name: "Kartu kendala" });
    const kartu = within(daftar).getAllByRole("listitem");
    assert.equal(kartu.length, 2);
    assert.equal(kartu[0].dataset.arah, "NAIK");
    assert.match(kartu[0].textContent ?? "", /Mendorong naik/);
    assert.match(kartu[0].textContent ?? "", /\+2,4%/);
    assert.match(kartu[0].textContent ?? "", /\+Rp\s?980/);
    assert.ok(within(kartu[0]).getByText("BMKG"));
    assert.ok(within(kartu[0]).getByText("Open-Meteo"));
    assert.equal(kartu[1].dataset.arah, "TURUN");
    assert.match(
      kartu[1].textContent ?? "",
      /Menahan \/ menurunkan.*−Rp\s?450/,
    );
    assert.ok(within(kartu[1]).getByText("Surplus-Defisit"));

    await user.click(
      within(kartu[0]).getByRole("button", { name: "Lihat bukti" }),
    );
    assert.match(kartu[0].textContent ?? "", /curah hujan mm.*112,50/);
    // Faktor lama tidak ditampilkan dua kali bila kartu ada.
    assert.equal(screen.queryByRole("list", { name: "Faktor proyeksi" }), null);
  });

  it("data basi: banner peringatan dan lencana kuning/merah menyebut DATA_BASI", async () => {
    pasang({ "GET /v1/prediksi/CBM-KRT": amplop(DETAIL_BASI) });
    renderHalaman(<PrediksiPage />, { url: "/prediksi" });

    const banner = await screen.findByRole("alert", {
      name: "Peringatan proyeksi",
    });
    assert.match(banner.textContent ?? "", /43 hari lalu/);
    assert.match(banner.textContent ?? "", /data demo/);
    const cutoff = screen.getByRole("group", { name: "Cutoff Data Terkini" });
    assert.match(cutoff.textContent ?? "", /9 Nov 2026.*43 hari lalu/);
    assert.match(cutoff.textContent ?? "", /tidak mencerminkan harga terkini/);
    assert.ok(
      screen.getByText(
        "Belum ada kendala atau penyebab yang terukur untuk proyeksi ini.",
      ),
    );
  });

  it("pemilih kab/kota mengirim ?kabupaten= ke detail dan daftar, dan menandai wilayah tanpa proyeksi", async () => {
    pasang({
      "GET /v1/prediksi/CBM-KRT": (req: { query: URLSearchParams }) =>
        req.query.get("kabupaten") === "1101"
          ? galat(404, "Proyeksi tidak ditemukan")()
          : amplop({
              ...DETAIL_SEGAR,
              kabupaten_kode: req.query.get("kabupaten") ?? "1171",
              kabupaten_nama:
                req.query.get("kabupaten") === "1174"
                  ? "KOTA LHOKSEUMAWE"
                  : "KOTA BANDA ACEH",
            }),
    });
    const { user } = renderHalaman(<PrediksiPage />, { url: "/prediksi" });
    await screen.findByRole("group", { name: "Cutoff Data Terkini" });
    assert.equal(
      f.ke("GET", "/v1/prediksi/CBM-KRT")[0].query.get("kabupaten"),
      "1171",
    );

    await user.click(
      screen.getByRole("combobox", { name: "Pilih wilayah forecast" }),
    );
    const simeulue = await screen.findByRole("option", { name: /Simeulue/ });
    assert.match(simeulue.textContent ?? "", /belum ada proyeksi/);
    const lhok = screen.getByRole("option", { name: /Lhokseumawe/ });
    assert.doesNotMatch(lhok.textContent ?? "", /belum ada proyeksi/);
    await user.click(lhok);

    await waitFor(() =>
      assert.ok(
        f
          .ke("GET", "/v1/prediksi/CBM-KRT")
          .some((r) => r.query.get("kabupaten") === "1174"),
      ),
    );
    await waitFor(() =>
      assert.ok(
        f
          .ke("GET", "/v1/prediksi")
          .some((r) => r.query.get("kabupaten") === "1174"),
      ),
    );
    assert.ok(await screen.findByText("Kota Lhokseumawe, 14 hari ke depan"));

    // Wilayah tanpa proyeksi: keadaan kosong yang menyebut wilayah yang tersedia, bukan galat.
    await user.click(
      screen.getByRole("combobox", { name: "Pilih wilayah forecast" }),
    );
    await user.click(await screen.findByRole("option", { name: /Simeulue/ }));
    assert.ok(
      await screen.findByText(
        "Belum ada proyeksi Cabai merah keriting untuk Kabupaten Simeulue",
      ),
    );
    assert.ok(screen.getByRole("button", { name: "Kota Lhokseumawe" }));
  });

  it("simulasi mengirim kabupaten_kode terpilih", async () => {
    pasang({
      "GET /v1/prediksi/CBM-KRT": amplop(DETAIL_SEGAR),
      "POST /v1/prediksi/simulasi": amplop({
        id: "1",
        komoditas_kode: "CBM-KRT",
        komoditas_nama: "Cabai merah keriting",
        kabupaten_kode: "1174",
        horizon_hari: 14,
        harga_kini: 41000,
        proyeksi: 43000,
        dasar_pct: 5,
        hasil_pct: 4,
        bawah_pct: 1,
        atas_pct: 8,
        efek: [],
        model_versi: "x",
        sumber_model: "MODEL",
        terbatas: true,
        catatan: "Terbatas",
      }),
    });
    const { user } = renderHalaman(<PrediksiPage />, {
      url: "/prediksi?tab=simulasi&kabupaten=1174",
    });
    assert.ok(
      await screen.findByText(
        "Cabai merah keriting, Kota Lhokseumawe, 14 hari",
      ),
    );
    await user.click(screen.getByRole("button", { name: "Hitung simulasi" }));
    await waitFor(() =>
      assert.equal(f.ke("POST", "/v1/prediksi/simulasi").length, 1),
    );
    const body = f.ke("POST", "/v1/prediksi/simulasi")[0].body as Record<
      string,
      unknown
    >;
    assert.equal(body.kabupaten_kode, "1174");
  });
});
