import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen } from "@testing-library/react";
import { HARGA_PAGE_LIMIT } from "@/lib/api/harga";
import { amplop, galatApi, pasangFetchPalsu, renderHalaman, type FetchPalsu } from "@/test/render";
import { HargaPage } from "./harga-page";

const RINGKASAN = { draf: 0, diajukan: 3, divalidasi: 0, dipublikasi: 0, ditolak: 0, anomali: 0 };

const entri = (id: number) => ({
  id: String(id),
  komoditas_kode: "CBM-KRT",
  komoditas_nama: "Cabai merah keriting",
  pasar_id: "PSR-1171-01",
  pasar_nama: "Pasar Peunayong",
  kabupaten_kode: "1171",
  wilayah: "Kota Banda Aceh",
  tipe: "KONSUMEN",
  harga: 52_000,
  satuan: "kg",
  kualitas: "MEDIUM",
  dicatat_pada: "2026-12-20T02:00:00Z",
  status: "DIAJUKAN",
  deviasi_pct: 1.2,
  skor_anomali: 0,
  ada_foto: false,
  dalam_geofence: true,
});

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

describe("HargaPage", () => {
  it("daftar yang gagal dimuat tampil sebagai galat, bukan tabel kosong di bawah ringkasan yang terisi", async () => {
    api = pasangFetchPalsu({
      "GET /v1/harga": galatApi(500, "Gagal mengambil entri harga"),
      "GET /v1/harga/ringkasan": amplop(RINGKASAN),
    });
    renderHalaman(<HargaPage />, { url: "/data/harga" });

    const alert = await screen.findByRole("alert");
    assert.match(alert.textContent ?? "", /Daftar entri gagal dimuat/);
    assert.ok(await screen.findByText("3 entri"));
  });

  it("menyebut batas baris hanya bila daftar terpotong", async () => {
    api = pasangFetchPalsu({
      "GET /v1/harga": amplop([entri(1)]),
      "GET /v1/harga/ringkasan": amplop(RINGKASAN),
    });
    const { unmount } = renderHalaman(<HargaPage />, { url: "/data/harga" });
    assert.ok(await screen.findByText("Pasar Peunayong"));
    assert.equal(screen.queryByText(/entri terbaru; pilih status/), null);
    unmount();
    api.pulihkan();

    api = pasangFetchPalsu({
      "GET /v1/harga": amplop(Array.from({ length: HARGA_PAGE_LIMIT }, (_, i) => entri(i + 1))),
      "GET /v1/harga/ringkasan": amplop(RINGKASAN),
    });
    renderHalaman(<HargaPage />, { url: "/data/harga" });
    assert.ok(await screen.findByText(/Tabel memuat 500 entri terbaru/));
  });
});
