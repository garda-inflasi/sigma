import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { activeNav, NAV_FLAT, remahRoti } from "@/lib/nav";
import { ENTITAS } from "@/lib/data/master";
import { getCrawlerFreshness, getPipelineJobs } from "@/lib/api/pipeline-jobs";
import type { RunKesegaranMl, SumberKesegaranMlResponse } from "@/lib/api/ml-prod";
import { amplop, pasangFetchPalsu, renderHalaman, type FetchPalsu } from "@/test/render";
import { CrawlerPage, keteranganUmurData, teksCrawlTerakhir, teksDokumenBaru } from "./crawler-page";

describe("navigasi, master entitas, & pipeline jobs", () => {
  it("mendaftarkan menu Pipeline & Crawler (/crawler) di grup Data", () => {
    const item = activeNav("/crawler", NAV_FLAT);
    assert.equal(item?.href, "/crawler");
    assert.equal(item?.label, "Pipeline & Crawler");
    assert.deepEqual(remahRoti("/crawler"), ["Data", "Pipeline & Crawler"]);
  });

  it("menyediakan entitas sentra pertanian dan perkampungan di master", () => {
    assert.equal(ENTITAS.pertanian, "Sentra pertanian");
    assert.equal(ENTITAS.perkampungan, "Perkampungan");
  });

  it("memuat endpoint freshness & jobs snapshot dari API", async () => {
    const origFetch = globalThis.fetch;
    globalThis.fetch = (async (url: string | URL) => {
      const s = String(url);
      if (s.includes("/v1/ml/freshness")) {
        return new Response(
          JSON.stringify({
            code: "200",
            message: "OK",
            data: {
              tersedia: true,
              dihitung_pada: "2026-11-24T04:00:00Z",
              ringkasan: { segar: 4, basi: 1, gagal: 1, dilewati: 0, belum_ada_run_terjadwal: 0 },
              sumber: [{ sumber: "SP2KP", dataset: "harga_konsumen", kategori: "GAGAL", status: "ERROR", pesan: "Timeout", last_available_date: "2026-11-21", umur_hari: 3, run_terakhir: null }],
              sinyal_sumber: [],
            },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response(
        JSON.stringify({
          code: "200",
          message: "OK",
          data: {
            timestamp: "2026-11-24T04:00:00Z",
            crawler: { configured: true, reachable: true, berjalan: false, progress_pct: 100, logs: [] },
            pipeline: { configured: true, reachable: true, berjalan: false, progress_pct: 100, logs: [] },
            chain: { aktif: false, tahap: "SIAGA", progress_pct: 0, logs: [] },
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as typeof fetch;

    try {
      const f = await getCrawlerFreshness();
      assert.equal(f.tersedia, true);
      assert.equal(f.sumber[0]?.sumber, "SP2KP");
      const j = await getPipelineJobs();
      assert.equal(j.crawler.berjalan, false);
      assert.equal(j.chain.tahap, "SIAGA");
    } finally {
      globalThis.fetch = origFetch;
    }
  });
});

const JAM = 3_600_000;
const iso = (msLalu: number) => new Date(Date.now() - msLalu).toISOString();
const tanggalWib = (hariLagi: number) =>
  new Date(Date.now() + 7 * JAM + hariLagi * 24 * JAM).toISOString().slice(0, 10);

const run = (sisip: Partial<RunKesegaranMl>): RunKesegaranMl => ({
  run_id: `run-${Math.random()}`,
  crawl_date: tanggalWib(0),
  mulai: iso(2 * JAM + 60_000),
  selesai: iso(2 * JAM),
  status: "FRESH",
  jumlah_baru: 0,
  last_available_date: null,
  pesan: "",
  pemicu: "JADWAL",
  ...sisip,
});

const baris = (
  sumber: string,
  dataset: string,
  sisip: Partial<SumberKesegaranMlResponse>,
): SumberKesegaranMlResponse => ({
  sumber,
  dataset,
  kategori: "SEGAR",
  status: "FRESH",
  pesan: "",
  last_available_date: null,
  umur_hari: null,
  run_terakhir: null,
  ...sisip,
});

const SUMBER: SumberKesegaranMlResponse[] = [
  baris("PIHPS", "pihps_harga_pangan_harian", {
    last_available_date: tanggalWib(-1),
    umur_hari: 1,
    run_terakhir: run({ jumlah_baru: 1_170, last_available_date: tanggalWib(-1) }),
  }),
  baris("BPS_TABLES", "bps_tbl_01_ihk_01_makanan", {
    status: "SKIPPED_DUPLICATE",
    last_available_date: "2026-11-01",
    umur_hari: 51,
    run_terakhir: run({ status: "SKIPPED_DUPLICATE", last_available_date: "2026-11-01", selesai: iso(5 * JAM) }),
    run_segar_terakhir: run({ jumlah_baru: 220, last_available_date: "2026-11-01", selesai: iso(30 * JAM) }),
  }),
  baris("BMKG", "prakiraan_cuaca_adm4", {
    last_available_date: tanggalWib(3),
    umur_hari: 0,
    run_terakhir: run({ jumlah_baru: 74, last_available_date: tanggalWib(3) }),
  }),
  baris("LAPANGAN", "entri_harga", {
    last_available_date: tanggalWib(0),
    umur_hari: 0,
    run_terakhir: run({ jumlah_baru: 12, selesai: null, mulai: iso(3 * 60_000) }),
  }),
  baris("SP2KP", "sp2kp_kemendag_harian", { kategori: "BELUM_ADA_RUN_TERJADWAL", status: null }),
];

const SNAPSHOT = {
  timestamp: "2026-12-22T04:00:00Z",
  crawler: { configured: true, reachable: true, berjalan: false, progress_pct: 100, logs: [] },
  pipeline: { configured: true, reachable: true, berjalan: false, progress_pct: 100, logs: [] },
  chain: { aktif: false, tahap: "SIAGA", progress_pct: 0, logs: [] },
};

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const barisTabel = async (dataset: string) =>
  within((await screen.findByText(dataset)).closest("tr") as HTMLElement);

describe("CrawlerPage: kolom data dari crawl_runs", () => {
  it("menampilkan tanggal data, umurnya, dokumen baru, dan waktu crawl terakhir tiap dataset", async () => {
    api = pasangFetchPalsu({
      "GET /v1/ml/freshness": amplop({
        tersedia: true,
        dihitung_pada: new Date().toISOString(),
        ringkasan: { segar: 4, basi: 0, gagal: 0, dilewati: 0, belum_ada_run_terjadwal: 1 },
        sumber: SUMBER,
        sinyal_sumber: [],
      }),
      "GET /v1/ml/cycles": amplop({ tersedia: true, page: 1, limit: 24, total: 0, items: [] }),
      "GET /v1/ml/jobs": amplop(SNAPSHOT),
      "POST /v1/ml/crawler/run": amplop(SNAPSHOT),
    });
    renderHalaman(<CrawlerPage />, { url: "/crawler" });

    const pihps = await barisTabel("pihps_harga_pangan_harian");
    assert.ok(pihps.getByText(tanggalWib(-1)));
    assert.ok(pihps.getByText("kemarin"));
    assert.ok(pihps.getByText("1.170"));
    assert.ok(pihps.getByText(/2 jam/));

    const bps = await barisTabel("bps_tbl_01_ihk_01_makanan");
    assert.ok(bps.getByText("2026-11-01"));
    assert.ok(bps.getByText("51 hari lalu"));
    assert.ok(bps.getByText("0"));
    assert.ok(bps.getByText("duplikat — data identik"));
    assert.ok(bps.getByText(/5 jam/));
    assert.equal(
      bps.getByText("duplikat — data identik").parentElement?.getAttribute("title"),
      "Data baru terakhir: 220 baris, 1 hari yang lalu",
    );

    const bmkg = await barisTabel("prakiraan_cuaca_adm4");
    assert.ok(bmkg.getByText("74"));
    assert.ok(bmkg.getByText("termasuk prakiraan"));

    const lapangan = await barisTabel("entri_harga");
    assert.ok(lapangan.getByText(/berjalan · mulai 3 menit/));
    for (const b of lapangan.getAllByRole("button")) assert.equal((b as HTMLButtonElement).disabled, true);

    const sp2kp = await barisTabel("sp2kp_kemendag_harian");
    assert.ok(sp2kp.getByText("Belum ada"));
    // Neither a data day nor a run: both columns say so instead of a misleading 0.
    assert.equal(sp2kp.getAllByText("—").length, 2);

    // A duplicate is pulled again with force; a plain crawl elsewhere is not.
    await userEvent.click(bps.getByRole("button", { name: /Tarik ulang/ }));
    await waitFor(() => assert.equal(api.ke("POST", "/v1/ml/crawler/run").length, 1));
    assert.deepEqual(api.ke("POST", "/v1/ml/crawler/run")[0]?.body, {
      sumber: ["BPS_TABLES"],
      lanjut_ml: false,
      force: true,
    });
    await userEvent.click(pihps.getByRole("button", { name: /^Crawl$/ }));
    await waitFor(() => assert.equal(api.ke("POST", "/v1/ml/crawler/run").length, 2));
    assert.deepEqual(api.ke("POST", "/v1/ml/crawler/run")[1]?.body, { sumber: ["PIHPS"], lanjut_ml: false });
  });

  it("menyebut sebab dokumen baru bernilai nol dan umur data dengan jelas", () => {
    assert.deepEqual(teksDokumenBaru(null), { jumlah: "—", keterangan: null });
    assert.deepEqual(teksDokumenBaru(run({ status: "SKIPPED" })), { jumlah: "0", keterangan: "dilewati" });
    assert.deepEqual(teksDokumenBaru(run({ status: "ERROR" })), { jumlah: "0", keterangan: "gagal" });
    assert.deepEqual(
      teksDokumenBaru(run({ jumlah_baru: 264, pesan: "dipaksa ulang: data sumber identik dengan yang sudah tersimpan. baru 264" })),
      { jumlah: "264", keterangan: "ditarik ulang — data identik" },
    );
    assert.equal(keteranganUmurData(null, null), null);
    assert.equal(keteranganUmurData(tanggalWib(0), 0), "hari ini");
    assert.equal(keteranganUmurData("2024-01-01", 1_086), "1.086 hari lalu");
    assert.equal(teksCrawlTerakhir(null), "Belum ada");
  });
});
