import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { fireEvent, screen, within } from "@testing-library/react";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { TabInflasi } from "./tab-inflasi";

const RUTE = "GET /v1/inflasi";
let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const kota = (kode: string, nama: string, yoy: number) => ({
  kode,
  nama,
  bulanan: [
    {
      periode: "2025-11-01",
      mtm: 0.67,
      ihk: 109.53,
      ytd: { nilai: 2.9, metode: "RESMI" },
      yoy: { nilai: 3.1, metode: "RESMI" },
    },
    {
      periode: "2026-11-01",
      mtm: -0.3,
      ihk: 114.55,
      ytd: { nilai: 1.46, metode: "RASIO_IHK" },
      yoy: { nilai: yoy, metode: "RASIO_IHK" },
    },
  ],
  tahunan: [
    { tahun: 2025, nilai: 6.1, metode: "RESMI", selesai: true },
    { tahun: 2026, nilai: 1.46, metode: "RASIO_IHK", selesai: false },
  ],
});

const data = {
  rilis: {
    periode_terakhir: "2026-11-01",
    periode_berikutnya: "2026-12-01",
    perkiraan_rilis: "2027-01-05",
    ditarik_pada: null,
  },
  sasaran: [{ tahun: 2026, bawah: 1.5, atas: 3.5 }],
  wilayah: [
    kota("11", "Provinsi Aceh", 2.5),
    kota("1171", "Kota Banda Aceh", 4.58),
    kota("0000", "Indonesia", 3.01),
  ],
  prediksi: [
    {
      wilayah_kode: "1171",
      periode: "2026-12-01",
      mtm: 0.41,
      mtm_bawah: -0.36,
      mtm_atas: 1.18,
      yoy: 1.88,
      ytd: 1.88,
      harga_sampai: "2026-12-23",
      siklus_ml: null,
      faktor: [
        { komoditas_kode: "BWM", nama: "Bawang merah", perubahan_pct: 9.9 },
      ],
      akurasi: {
        galat: 0.55,
        galat_dasar: 0.68,
        arah_benar_pct: 71,
        jumlah_uji: 105,
      },
      diperbarui_pada: "2026-12-24T09:00:00Z",
    },
  ],
  riwayat_prediksi: [],
};

describe("TabInflasi", () => {
  it("menampilkan angka per kota, menandai hitungan dan prediksi, dan berganti tahun", async () => {
    api = pasangFetchPalsu({ [RUTE]: amplop(data) });
    renderHalaman(<TabInflasi />, { url: "/eksekutif?tab=inflasi" });

    const daftar = within(
      await screen.findByRole("list", { name: "Inflasi terbaru per wilayah" }),
    );
    const tombol = daftar.getByRole("button", { name: /Kota Banda Aceh/ });
    assert.match(tombol.textContent ?? "", /4,58%/);
    assert.match(tombol.textContent ?? "", /Di atas sasaran/);
    assert.match(
      daftar.getByRole("button", { name: /Provinsi Aceh/ }).textContent ?? "",
      /Dalam sasaran/,
    );

    fireEvent.click(tombol);
    assert.ok(
      screen.getByRole("heading", { name: "Prediksi Kota Banda Aceh" }),
    );
    assert.ok(screen.getByText(/Bawang merah/));
    assert.ok(screen.getByText(/arah naik\/turun benar/));

    const baris = () =>
      screen.getByRole("row", { name: /^Kota Banda Aceh/ }).textContent ?? "";
    assert.match(baris(), /0,41 \(prediksi\)1,46\*$/);
    assert.ok(screen.getByRole("columnheader", { name: "Jan–kini" }));

    fireEvent.click(screen.getByRole("tab", { name: "2025" }));
    assert.match(baris(), /0,67–6,10$/);
    assert.ok(screen.getByRole("columnheader", { name: "Tahunan" }));
    fireEvent.click(screen.getByRole("tab", { name: "IHK" }));
    assert.match(baris(), /109,53–$/);
    assert.equal(screen.queryByRole("columnheader", { name: "Tahunan" }), null);
  });

  it("kosong dan gagal dibedakan", async () => {
    api = pasangFetchPalsu({
      [RUTE]: amplop({ ...data, wilayah: [], prediksi: [] }),
    });
    const { unmount } = renderHalaman(<TabInflasi />, {
      url: "/eksekutif?tab=inflasi",
    });
    assert.ok(await screen.findByText("Belum ada data inflasi BPS"));
    unmount();
    api.pulihkan();
    api = pasangFetchPalsu({ [RUTE]: galatApi(403, "FORBIDDEN", "ditolak") });
    renderHalaman(<TabInflasi />, { url: "/eksekutif?tab=inflasi" });
    assert.ok(await screen.findByText("Data inflasi gagal dimuat"));
  });
});
