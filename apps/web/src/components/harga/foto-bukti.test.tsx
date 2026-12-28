import assert from "node:assert/strict";
import { afterEach, beforeEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import { amplop, galatApi, pasangFetchPalsu, renderHalaman, type FetchPalsu } from "@/test/render";
import { HargaPage } from "./harga-page";
import { ValidationQueue } from "./validation-queue";

const FOTO = "/v1/lapangan/harga/7/foto";
const entri = (id: number, adaFoto: boolean) => ({
  id: String(id),
  komoditas_kode: "CBM-KRT",
  komoditas_nama: `Cabai ${id}`,
  pasar_id: "PSR-1171-01",
  pasar_nama: "Pasar Peunayong",
  kabupaten_kode: "1171",
  wilayah: "Kota Banda Aceh",
  tipe: "KONSUMEN",
  harga: 52_000,
  satuan: "kg",
  kualitas: "MEDIUM",
  petugas_id: "u-petugas",
  petugas_nama: "Budi",
  dicatat_pada: "2026-12-20T02:00:00Z",
  status: "DIAJUKAN",
  deviasi_pct: 1.2,
  skor_anomali: 0,
  ada_foto: adaFoto,
  dalam_geofence: true,
});

const gambar = () => new Response(new Blob(["isi"], { type: "image/jpeg" }), { status: 200 });

let api: FetchPalsu;
let alamat: Set<string>;
const asli = { buat: URL.createObjectURL, cabut: URL.revokeObjectURL };
beforeEach(() => {
  alamat = new Set();
  let n = 0;
  URL.createObjectURL = () => {
    const url = `blob:uji-${++n}`;
    alamat.add(url);
    return url;
  };
  URL.revokeObjectURL = (url) => void alamat.delete(url);
});
afterEach(() => {
  api?.pulihkan();
  URL.createObjectURL = asli.buat;
  URL.revokeObjectURL = asli.cabut;
});

const diminta = () => api.ke("GET", FOTO).map((p) => p.query.get("ukuran"));

describe("Foto bukti di validasi harga", () => {
  it("tabel memuat versi kecil saja; versi asli baru diminta saat diklik, tanpa membuka panel detail", async () => {
    api = pasangFetchPalsu({
      "GET /v1/harga": amplop([entri(7, true), entri(8, false)]),
      "GET /v1/harga/ringkasan": amplop({ draf: 0, diajukan: 2, divalidasi: 0, dipublikasi: 0, ditolak: 0, anomali: 0 }),
      [`GET ${FOTO}`]: gambar,
    });
    const { user, unmount } = renderHalaman(<HargaPage />, { url: "/data/harga" });

    const tombol = await screen.findByRole("button", { name: /Lihat foto bukti cabai 7/ });
    await waitFor(() => assert.ok(tombol.querySelector("img")?.getAttribute("src")?.startsWith("blob:")));
    assert.deepEqual(diminta(), ["thumb"]);
    assert.equal(screen.getAllByRole("button", { name: /Lihat foto bukti/ }).length, 1, "entri tanpa foto tidak punya tombol");

    await user.click(tombol);
    const dialog = await screen.findByRole("dialog");
    assert.ok(await within(dialog).findByRole("img", { name: "Foto bukti Cabai 7, Pasar Peunayong" }));
    assert.deepEqual(diminta(), ["thumb", "asli"]);

    await user.click(within(dialog).getByRole("button", { name: "Ukuran sebenarnya" }));
    assert.ok(within(dialog).getByRole("button", { name: "Paskan ke layar" }));
    assert.equal(screen.getAllByRole("dialog").length, 1, "klik di dalam dialog tidak merambat ke baris tabel");

    unmount();
    await waitFor(() => assert.equal(alamat.size, 0, "semua alamat blob dilepas"));
  });

  it("foto asli yang gagal dimuat tampil sebagai galat dan bisa dicoba lagi", async () => {
    let gagal = true;
    api = pasangFetchPalsu({
      "GET /v1/harga": amplop([entri(7, true)]),
      [`GET ${FOTO}`]: (req: { query: URLSearchParams }) =>
        req.query.get("ukuran") === "asli" && gagal ? galatApi(500, "Penyimpanan foto mati") : gambar(),
    });
    const { user } = renderHalaman(<ValidationQueue />, { url: "/operasional" });

    await user.click(await screen.findByRole("button", { name: /Lihat foto bukti/ }));
    // Galat server dicoba sekali lagi dulu (jeda 1 detik) sebelum ditampilkan.
    const alert = await screen.findByRole("alert", {}, { timeout: 5_000 });
    assert.match(alert.textContent ?? "", /Foto asli gagal dimuat/);
    gagal = false;
    await user.click(within(alert).getByRole("button", { name: /Coba lagi/ }));
    assert.ok(await screen.findByRole("img", { name: /Foto bukti Cabai 7/ }));
  });

  it("foto yang berkasnya tidak ada (404) tidak diminta berulang", async () => {
    api = pasangFetchPalsu({
      "GET /v1/harga": amplop([entri(7, true)]),
      [`GET ${FOTO}`]: galatApi(404, "Foto tidak ditemukan"),
    });
    renderHalaman(<ValidationQueue />, { url: "/operasional" });
    assert.ok(await screen.findByTitle("Foto tidak bisa dimuat"));
    assert.deepEqual(diminta(), ["thumb"]);
  });

  it("klik baris membuka modal berisi semua data entri, foto, dan peta lokasi", async () => {
    const flag = { di_luar_rentang: false, outlier: true, duplikat: false, luar_geofence: true, tanpa_lokasi: false, bentrok: false, median: 32_500, jarak_meter: 1_250 };
    api = pasangFetchPalsu({
      "GET /v1/harga": amplop([{ ...entri(7, true), dalam_geofence: false }]),
      "GET /v1/harga/ringkasan": amplop({ draf: 0, diajukan: 1, divalidasi: 0, dipublikasi: 0, ditolak: 0, anomali: 0 }),
      "GET /v1/harga/7": amplop({
        ...entri(7, true), lat: 5.56, lng: 95.33, pasar_lat: 5.55, pasar_lng: 95.32, pasar_radius_meter: 400,
        catatan: "Stok menipis", flag_validasi: flag,
      }),
      "GET /v1/harga/7/riwayat": amplop([{ dari: null, ke: "DIAJUKAN", oleh: "u-petugas", oleh_nama: "Budi", waktu: "2026-12-20T02:00:00Z", alasan: null }]),
      "GET /v1/harga/7/lineage": galatApi(404, "tidak ada"),
      [`GET ${FOTO}`]: gambar,
    });
    const { user } = renderHalaman(<HargaPage />, { url: "/data/harga" });
    await user.click(await screen.findByText("Pasar Peunayong"));

    const modal = await screen.findByRole("dialog", { name: "Cabai 7" });
    // Isi petanya (Leaflet) tidak bisa dimuat di Node; di sini cukup wadahnya langsung ada di modal.
    assert.ok(await within(modal).findByRole("region", { name: "Peta lokasi pencatatan" }));
    assert.ok(await within(modal).findByText("Stok menipis"));
    const isi = modal.textContent ?? "";
    for (const teks of [
      "Pasar Peunayong, Kota Banda Aceh", "Rp52.000", "Budi", "MEDIUM · KONSUMEN", "Di luar geofence", "1.250 m dari pasar",
      "GPS 5.56000, 95.33000", "Buka peta", "Menyimpang jauh dari histori harga", "Rp32.500", "Progres alur", "Aktivitas", "Asal data",
      "Lihat di audit trail",
    ])
      assert.ok(isi.includes(teks), `modal memuat "${teks}"`);

    await user.click(within(modal).getByRole("button", { name: /Lihat foto bukti/ }));
    assert.ok(await screen.findByRole("dialog", { name: "Foto bukti Cabai 7" }));
    await user.keyboard("{Escape}");
    await waitFor(() => assert.equal(screen.queryByRole("dialog", { name: "Foto bukti Cabai 7" }), null));
    assert.ok(screen.getByRole("dialog", { name: "Cabai 7" }), "menutup foto tidak menutup detail");
  });
});
