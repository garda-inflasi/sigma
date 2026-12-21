import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { amplop, pasangFetchPalsu, renderHalaman, type FetchPalsu } from "@/test/render";
import { SumberPage } from "./sumber-page";

const LIST = "/v1/sumber-data";
const PIPELINE = "/v1/sumber-data/pipeline";

const sumber = (kode: string, lain: object) => ({
  id: `id-${kode}`,
  kode,
  nama: `Sumber ${kode}`,
  penyedia: "Penyedia",
  jenis: "API",
  cakupan: "23 kab/kota",
  jadwal_cron: "0 6 * * *",
  status: "SEHAT",
  terakhir_jalan: "2026-12-21T01:00:00Z",
  keberhasilan_7h: 100,
  latensi_ms: 0,
  robots_txt_patuh: true,
  atribusi: "Sumber: uji",
  url_dasar: null,
  bisa_dijalankan: true,
  keterangan: "",
  last_available_date: "2026-12-19",
  dataset_total: 1,
  dataset_segar: 1,
  dataset_duplikat: 1,
  dataset_dilewati: 0,
  dataset_gagal: 0,
  baris_baru: 0,
  ...lain,
});

const PIHPS = sumber("SRC-BI", {});
const OWM = sumber("SRC-OWM", {
  status: "NONAKTIF",
  terakhir_jalan: null,
  keberhasilan_7h: null,
  bisa_dijalankan: false,
  keterangan: "Dilewati (opsional — gunakan BMKG/OPEN_METEO)",
  last_available_date: null,
  dataset_total: 0,
  dataset_duplikat: 0,
});

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const baris = async (teks: string) => within((await screen.findAllByText(teks)).map((e) => e.closest("tr")).find(Boolean)!);

describe("SumberPage", () => {
  it("OpenWeather tanpa kunci tampil nonaktif dengan alasannya, bukan gagal", async () => {
    api = pasangFetchPalsu({ [`GET ${LIST}`]: amplop([PIHPS, OWM]), [`GET ${PIPELINE}`]: amplop(null) });
    renderHalaman(<SumberPage />, { url: "/sumber-data" });
    const owm = await baris("Sumber SRC-OWM");
    assert.ok(owm.getByText("Nonaktif"));
    assert.ok(owm.getByText("Dilewati (opsional — gunakan BMKG/OPEN_METEO)"));
    const bi = await baris("Sumber SRC-BI");
    assert.ok(bi.getByText("Sehat"));
    assert.ok(bi.getByText("19 Des 2026"));
    assert.ok(bi.getByText("Tidak berubah"));
  });

  it("detail memuat dataset, arsip Parquet, dan riwayat crawl", async () => {
    const id = `${LIST}/${PIHPS.id}`;
    api = pasangFetchPalsu({
      [`GET ${LIST}`]: amplop([PIHPS]),
      [`GET ${PIPELINE}`]: amplop(null),
      [`GET ${id}`]: amplop({
        ...PIHPS,
        dataset: [
          {
            sumber: "PIHPS", dataset: "harga_harian", status: "SKIPPED_DUPLICATE", mulai: "2026-12-21T01:00:00Z", selesai: "2026-12-21T01:01:00Z",
            jumlah_baru: 0, jumlah_diteruskan: 0, last_available_date: "2026-12-19", pesan: "identik", arsip_baris: 340,
            arsip_pada: "2026-12-20T01:00:00Z", arsip_lokasi: "raw/sumber=PIHPS/run/",
          },
        ],
      }),
      [`GET ${id}/eksekusi`]: amplop([
        {
          id: "r1", pemicu: "JADWAL", status: "DILEWATI", mulai: "2026-12-21T01:00:00Z", selesai: "2026-12-21T01:01:00Z", durasi_ms: 60000,
          latensi_ms: null, dokumen: 1, baris_diambil: 0, baris_ditolak: 0, galat: null, ringkasan: {}, duplikat: 0, dilewati: 1,
          alasan: "DILEWATI: kunci belum diisi",
        },
      ]),
      [`GET ${id}/sampel`]: amplop([]),
    });
    renderHalaman(<SumberPage />, { url: "/sumber-data" });
    await userEvent.click((await screen.findAllByText("Sumber SRC-BI"))[0]);
    assert.ok(await screen.findByText("raw/sumber=PIHPS/run/"));
    assert.ok(screen.getByText(/Parquet 340 baris/));
    assert.ok(await screen.findByText(/1 dataset dilewati: kunci belum diisi/));
  });

  it("tab Pipeline & mutu memuat lapisan, hasil crawl, dan arsip dari server", async () => {
    api = pasangFetchPalsu({
      [`GET ${LIST}`]: amplop([PIHPS, OWM]),
      [`GET ${PIPELINE}`]: amplop({
        bronze: 56789, silver: 1234, gold: 987, demo: false,
        mutu: { kelengkapan: 97.5, akurasi: null, ketepatan_waktu: 80, konsistensi: 88 },
        crawl_7h: { segar: 5, duplikat: 70, diteruskan: 0, dilewati: 12, gagal: 1, baris_baru: 900 },
        arsip: { dataset: 71, terakhir: "2026-12-21T01:00:00Z" },
        last_available_date: "2026-12-20",
      }),
    });
    renderHalaman(<SumberPage />, { url: "/sumber-data?tab=pipeline" });
    assert.ok((await screen.findAllByText("56.789")).length);
    assert.ok(screen.getByText("Tidak berubah: 70"));
    assert.ok(screen.getByText("Gagal: 1"));
    assert.ok(screen.getByText(/Arsip Parquet memuat 71 dataset/));
    assert.ok(screen.getByText(/Data terbaru bertanggal 20 Des 2026/));
    assert.ok(screen.getByText("Belum ada data 7 hari terakhir untuk dihitung"));
    assert.ok(screen.getAllByText("1 aktif dari 2").length);
  });
});
