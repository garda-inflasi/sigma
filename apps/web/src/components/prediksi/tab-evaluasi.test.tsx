import assert from "node:assert/strict";
import { afterEach, beforeEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import type { BarisUkuran, EvaluasiModel } from "@/lib/api/evaluasi-model";
import type { SessionUser } from "@/lib/auth/resolve";
import { useUi } from "@/lib/stores/ui-store";
import {
  amplop,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { PrediksiPage } from "./prediksi-page";

const baris = (
  horizon: BarisUkuran["horizon_hari"],
  ubah: Partial<BarisUkuran["ukuran"]> = {},
  rp = false,
): BarisUkuran => {
  const angka = (mape: number) => ({
    mape,
    mae_rp: rp ? 2345 : null,
    rmse_rp: rp ? 3456 : null,
    bias_pct: 0.42,
    cakupan_80_pct: 81.9,
    lebar_rentang_pct: 19,
    pinball_p10_pct: 1.49,
    pinball_p90_pct: 1.86,
  });
  return {
    lingkup_hari: "SEMUA",
    horizon_hari: horizon,
    n_titik: 1234,
    n_minggu: 107,
    ukuran: {
      model: angka(5.52),
      harga_terakhir: angka(5.34),
      rasio: 1.033,
      dasar_rasio: rp ? "MAE" : "MAPE",
      ik95: { mape: [4.72, 6.5], selisih_mape: [0.12, 0.25] },
      ik95_alasan: null,
      ...ubah,
    },
  };
};

const UJI = {
  tersedia: true as const,
  alasan: null,
  dibuat_pada: "2026-12-24T14:15:00Z",
  versi_kode: "0.2.0",
  konfigurasi: { window_days: 900 },
  data_mulai: "2023-12-20",
  uji_mulai: "2024-12-01",
  uji_selesai: "2026-12-23",
  durasi_ms: 480_000,
  jumlah_seri: 250,
  jumlah_titik: 3702,
  rincian: {
    dikeluarkan: { target_terusan: 60055, asal_terusan: 175691 },
    bootstrap: { blok_minggu: 6, ulangan: 2000, seed: 1 },
    audit_kebocoran: {
      n_dinilai: 3910,
      mape_replay: 4.8077,
      mape_data_terpotong: 4.8042,
    },
  },
  ukuran: [baris(0), baris(7), baris(14), baris(30)],
};
const BELUM_REALISASI = {
  tersedia: false as const,
  alasan: "Belum ada prediksi terbit yang jatuh tempo.",
  jatuh_tempo_pertama: "2026-12-28",
};
const jawaban = (ubah: Partial<EvaluasiModel> = {}): EvaluasiModel => ({
  komoditas_kode: null,
  komoditas_tersedia: [{ kode: "CBM-KRT", nama: "Cabai merah keriting" }],
  uji_mundur: UJI,
  realisasi: BELUM_REALISASI,
  ...ubah,
});

let f: FetchPalsu;
const DIAM = {
  terjangkau: true,
  berjalan: false,
  mulai: null,
  selesai: null,
  gagal: false,
  jam_wib: ["11:30", "19:30"],
};
const buka = (
  jawab: unknown,
  url = "/prediksi/evaluasi",
  { rute = {}, sesi }: { rute?: object; sesi?: SessionUser } = {},
) => {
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
    "GET /v1/prediksi": amplop([]),
    "GET /v1/prediksi/registri": amplop([]),
    "GET /v1/prediksi/CBM-KRT": () =>
      new Response(JSON.stringify({ status: 404, message: "Belum ada." }), {
        status: 404,
        headers: { "Content-Type": "application/problem+json" },
      }),
    "GET /v1/prediksi/evaluasi": jawab,
    "GET /v1/ml/evaluasi/status": amplop(DIAM),
    ...rute,
  } as Parameters<typeof pasangFetchPalsu>[0]);
  renderHalaman(<PrediksiPage />, { url, sesi });
};

beforeEach(() => useUi.setState({ lingkunganData: "staging", mlInfo: null }));
afterEach(async () => {
  f.pulihkan();
  await new Promise((r) => setTimeout(r, 50));
});

describe("tab Evaluasi", () => {
  it("terbuka langsung dari URL dan menampilkan hasil tersimpan", async () => {
    buka(amplop(jawaban()));
    assert.ok(screen.getByRole("status", { name: "Memuat evaluasi" }));
    await screen.findByText(
      "Prediksi rata-rata meleset 5,5%; lebih buruk daripada harga terakhir (5,3%).",
    );
    assert.equal(
      screen
        .getByRole("tab", { name: "Evaluasi" })
        .getAttribute("aria-selected"),
      "true",
    );

    const ringkas = screen.getByRole("list", { name: "Ringkasan evaluasi" });
    assert.match(ringkas.textContent ?? "", /1,033.*81,9%.*19,0%.*\+0,4%/);
    assert.doesNotMatch(
      ringkas.textContent ?? "",
      /MAE/,
      "Rp hanya per komoditas",
    );

    const tabel = screen.getByRole("table", {
      name: "Uji mundur: kesalahan per jarak prediksi",
    });
    assert.equal(within(tabel).getAllByRole("row").length, 5);
    assert.match(
      within(tabel).getByRole("row", { name: /^7 hari/ }).textContent ?? "",
      /5,52%4,72% s\.d\. 6,50%5,34%1,033Lebih buruk/,
    );
    assert.ok(
      screen.getByText(/1 Des 2024 s\.d\. 23 Des 2026 · 3\.702 titik uji/),
    );
    // Realisasi terpisah dan jujur kosong, dengan tanggal, bukan kata relatif.
    assert.ok(screen.getByText("Belum ada realisasi"));
    assert.ok(screen.getByText(/28 Des 2026/));
    assert.ok(screen.getByText("Rincian teknis"));
    assert.ok(screen.getByText("Keterbatasan"));
    assert.doesNotMatch(
      document.body.textContent ?? "",
      /±|NaN|null|undefined/,
    );
  });

  it("dengan komoditas di URL meminta komoditas itu dan menampilkan rupiah", async () => {
    const minta: (string | null)[] = [];
    buka((req: { query: URLSearchParams }) => {
      minta.push(req.query.get("komoditas"));
      return amplop(
        jawaban({
          komoditas_kode: "CBM-KRT",
          uji_mundur: {
            ...UJI,
            ukuran: [
              baris(
                0,
                { ik95: { mape: [4, 6], selisih_mape: [-0.2, 0.1] } },
                true,
              ),
              baris(
                7,
                { ik95: null, ik95_alasan: "hanya 16 minggu", rasio: null },
                true,
              ),
            ],
          },
        }),
      );
    }, "/prediksi/evaluasi/CBM-KRT");
    await screen.findByText(/belum terbukti berbeda dari harga terakhir/);
    assert.deepEqual([...new Set(minta)], ["CBM-KRT"]);
    assert.match(
      screen.getByRole("combobox", { name: "Komoditas yang dievaluasi" })
        .textContent ?? "",
      /Cabai merah keriting/,
    );
    assert.match(
      screen.getByRole("list", { name: "Ringkasan evaluasi" }).textContent ??
        "",
      /MAERp2\.345/,
    );
    const baris7 = screen.getAllByRole("row", { name: /^7 hari/ })[0];
    assert.match(
      baris7.textContent ?? "",
      /Belum ada.*–Belum terbukti berbeda/,
    );
  });

  it("belum pernah dievaluasi: alasan server, tanpa angka", async () => {
    buka(
      amplop(
        jawaban({
          uji_mundur: {
            tersedia: false,
            alasan: "Uji mundur belum pernah dijalankan untuk data ini.",
          },
        }),
      ),
    );
    await screen.findByText(
      "Uji mundur belum pernah dijalankan untuk data ini.",
    );
    assert.equal(
      screen.queryByRole("list", { name: "Ringkasan evaluasi" }),
      null,
    );
    assert.equal(screen.queryByText(/rata-rata meleset/), null);
    assert.equal(screen.queryByText("Rincian teknis"), null);
  });

  it("realisasi yang masih sedikit ditandai dan tabelnya terpisah", async () => {
    const b = baris(7, { ik95: null, ik95_alasan: "hanya 1 minggu" });
    b.ukuran.harga_terakhir.cakupan_80_pct = null;
    buka(
      amplop(
        jawaban({
          realisasi: {
            tersedia: true,
            alasan: null,
            target_dari: "2026-12-28",
            target_sampai: "2026-12-30",
            jumlah_titik: 40,
            jumlah_seri: 20,
            data_sedikit: true,
            tanpa_harga_pembanding: 3,
            ukuran: [b],
          },
        }),
      ),
    );
    await screen.findByText(/Data masih sedikit/);
    assert.ok(
      screen.getByText(
        /28 Des 2026 s\.d\. 30 Des 2026 · 40 prediksi · 20 deret harga/,
      ),
    );
    assert.ok(
      screen.getByRole("table", {
        name: "Realisasi: kesalahan per jarak prediksi",
      }),
    );
  });

  it("galat server ditampilkan dengan tombol coba lagi", async () => {
    buka(
      () =>
        new Response(
          JSON.stringify({ status: 503, message: "Data belum tersambung." }),
          {
            status: 503,
            headers: { "Content-Type": "application/problem+json" },
          },
        ),
    );
    await waitFor(() => assert.ok(screen.getByText("Evaluasi gagal dimuat")), {
      timeout: 8000,
    });
    assert.ok(screen.getByText("Data belum tersambung."));
  });

  it("menulis jadwal dan memulai perhitungan ulang dari tombol", async () => {
    let status: object = DIAM;
    let dimulai = 0;
    buka(amplop(jawaban()), undefined, {
      rute: {
        "GET /v1/ml/evaluasi/status": () => amplop(status),
        "POST /v1/ml/evaluasi/run": () => {
          dimulai++;
          status = { ...DIAM, berjalan: true, mulai: "2026-12-24T15:05:00Z" };
          return amplop(status);
        },
      },
    });
    await screen.findByText(
      /Dihitung 24 Des 2026, \d\d\.15\. Otomatis setiap hari pukul 11\.30 dan 19\.30 WIB\./,
    );
    const tombol = screen.getByRole("button", { name: "Hitung ulang" });
    await waitFor(() => assert.equal(tombol.hasAttribute("disabled"), false));
    tombol.click();
    await screen.findByText(
      /Perhitungan baru sedang berjalan sejak pukul \d\d\.05; yang terakhir perlu 8 menit\./,
    );
    assert.equal(dimulai, 1);
    assert.ok(
      screen
        .getByRole("button", { name: "Sedang dihitung" })
        .hasAttribute("disabled"),
    );
    assert.ok(screen.getByText(/rata-rata meleset/), "hasil lama tetap tampil");
  });

  it("tanpa izin kelola, tombol hitung ulang tidak ada", async () => {
    buka(amplop(jawaban()), undefined, {
      sesi: penggunaSesi({ role: "MANAJER_KEBIJAKAN" }),
    });
    await screen.findByText(/Otomatis setiap hari/);
    assert.equal(screen.queryByRole("button", { name: "Hitung ulang" }), null);
  });

  it("perhitungan yang gagal disebut dan layanan mati menonaktifkan tombol", async () => {
    buka(amplop(jawaban()), undefined, {
      rute: {
        "GET /v1/ml/evaluasi/status": amplop({
          ...DIAM,
          terjangkau: false,
          gagal: true,
        }),
      },
    });
    await screen.findByText(/Perhitungan terakhir gagal, jadi angka di bawah/);
    assert.ok(
      screen
        .getByRole("button", { name: "Hitung ulang" })
        .hasAttribute("disabled"),
    );
  });
});
