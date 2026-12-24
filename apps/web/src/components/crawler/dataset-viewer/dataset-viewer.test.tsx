import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import type {
  BarisPratinjau,
  PratinjauDataset,
  RunDatasetCrawler,
} from "@/lib/api/crawler-dataset";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  renderHalaman,
  tangkapUnduhan,
  type FetchPalsu,
  type PermintaanFetch,
} from "@/test/render";
import { DatasetViewerDialog } from "./dataset-viewer-dialog";
import { JsonTree } from "./json-tree";

const DAFTAR = "/v1/crawler/datasets";
const pratinjauPath = (runId: string) =>
  `${DAFTAR}/${encodeURIComponent(runId)}/preview`;

const run = (sisip: Partial<RunDatasetCrawler>): RunDatasetCrawler => ({
  run_id: "r",
  sumber: "LAPANGAN",
  dataset: "entri_harga",
  status: "FRESH",
  status_label: "FRESH",
  pemicu: "JADWAL",
  mulai: "2026-12-22T00:00:00Z",
  selesai: "2026-12-22T00:00:30Z",
  selesai_wib: "2026-12-22 07:00:30 WIB",
  crawl_date: "2026-12-22",
  last_available_date: "2026-12-21",
  jumlah_baru: 120,
  jumlah_diteruskan: 0,
  payload_sha256:
    "9f2c6a41d0b8e7f35a1c4e2d9b6f8a0c3e5d7b9a1f3c5e7d9b0a2c4e6f8a0b1c",
  pesan: "",
  arsip_tersedia: true,
  lokasi_arsip:
    "raw/sumber=LAPANGAN/dataset=entri_harga/dt=2026-12-22/run_id=x/",
  ...sisip,
});

const RUN_BARU = run({ run_id: "2026-12-22T07:LAPANGAN:entri_harga:JADWAL" });
const RUN_LAMA = run({
  run_id: "2026-12-21T07:LAPANGAN:entri_harga:JADWAL",
  status: "STALE_CARRIED_FORWARD",
  status_label: "BASI",
  mulai: "2026-12-21T00:00:00Z",
  selesai: "2026-12-21T00:00:30Z",
  selesai_wib: "2026-12-21 07:00:30 WIB",
  crawl_date: "2026-12-21",
  jumlah_baru: 118,
});
const RUN_PIHPS = run({
  run_id: "2026-12-22T013955:PIHPS:pihps_harga_pangan_harian:BACKFILL",
  sumber: "PIHPS",
  dataset: "pihps_harga_pangan_harian",
  mulai: "2026-12-22T01:39:55Z",
  selesai: "2026-12-22T01:40:20Z",
  selesai_wib: "2026-12-22 08:40:20 WIB",
  jumlah_baru: 2_909,
});
const SEMUA = [RUN_PIHPS, RUN_BARU, RUN_LAMA];

function daftar(req: PermintaanFetch) {
  const sumber = req.query.get("sumber");
  const dataset = req.query.get("dataset");
  const runs = SEMUA.filter(
    (r) =>
      (!sumber || r.sumber === sumber) && (!dataset || r.dataset === dataset),
  );
  return amplop({
    runs,
    grup: [
      {
        sumber: "LAPANGAN",
        dataset: "entri_harga",
        jumlah_run: 2,
        run_terbaru: RUN_BARU,
      },
      {
        sumber: "PIHPS",
        dataset: "pihps_harga_pangan_harian",
        jumlah_run: 1,
        run_terbaru: RUN_PIHPS,
      },
    ],
    halaman: {
      page: 1,
      limit: Number(req.query.get("limit") ?? 50),
      total: runs.length,
    },
    object_storage_siap: true,
  });
}

const barisContoh = (i: number): BarisPratinjau => ({
  kunci_seri: i === 0 ? '=HYPERLINK("http://jahat")' : `BRS:1171:E${i}`,
  sumber: "LAPANGAN",
  kabupaten_kode: i % 2 === 0 ? "1171" : "1172",
  komoditas_kode: "BRS",
  periode: "2026-12-21",
  nilai: 12_000 + i,
  is_carried_forward: false,
  atribut_json: '{"pasar_id":"P-01","petugas_nama":"[disamarkan]"}',
});

/** Jawaban pratinjau dengan `total` baris; isi halaman mengikuti `page` dan `limit` permintaan. */
function pratinjau(r: RunDatasetCrawler, total = 250) {
  return (req: PermintaanFetch) => {
    const page = Number(req.query.get("page") ?? 1);
    const limit = Number(req.query.get("limit") ?? 100);
    const rows = Array.from(
      { length: Math.max(0, Math.min(limit, total - (page - 1) * limit)) },
      (_, i) => barisContoh((page - 1) * limit + i),
    );
    const data: PratinjauDataset = {
      meta: {
        run_id: r.run_id,
        sumber: r.sumber,
        dataset: r.dataset,
        status: r.status,
        status_label: r.status_label,
        pemicu: r.pemicu,
        mulai: r.mulai,
        selesai: r.selesai,
        selesai_wib: r.selesai_wib,
        crawl_date: r.crawl_date,
        last_available_date: r.last_available_date,
        jumlah_baru: r.jumlah_baru,
        jumlah_diteruskan: 0,
        jumlah_baris: 2_909,
        payload_sha256: r.payload_sha256,
        sha256_berkas: r.payload_sha256,
        sha256_cocok: true,
        ukuran_byte: 48_213,
        lokasi_arsip: r.lokasi_arsip ?? "",
        pesan: "",
      },
      columns: [
        { nama: "kunci_seri", tipe: "teks" },
        { nama: "sumber", tipe: "teks" },
        { nama: "kabupaten_kode", tipe: "teks" },
        { nama: "komoditas_kode", tipe: "teks" },
        { nama: "periode", tipe: "teks" },
        { nama: "nilai", tipe: "angka" },
        { nama: "is_carried_forward", tipe: "boolean" },
        { nama: "atribut_json", tipe: "json" },
      ],
      rows,
      raw_json: {
        manifest: { run_id: r.run_id, row_count: 2_909, byte_size: 48_213 },
        baris: rows.map((b) => ({
          ...b,
          atribut_json: JSON.parse(String(b.atribut_json)) as unknown,
        })),
      },
      halaman: {
        page,
        limit,
        total_cocok: total,
        total_baris: 2_909,
        jumlah_halaman: Math.max(1, Math.ceil(total / limit)),
      },
    };
    return amplop(data);
  };
}

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

function pasang(extra: Record<string, unknown> = {}) {
  api = pasangFetchPalsu({
    [`GET ${DAFTAR}`]: daftar,
    [`GET ${pratinjauPath(RUN_BARU.run_id)}`]: pratinjau(RUN_BARU),
    [`GET ${pratinjauPath(RUN_LAMA.run_id)}`]: pratinjau(RUN_LAMA, 40),
    [`GET ${pratinjauPath(RUN_PIHPS.run_id)}`]: pratinjau(RUN_PIHPS, 30),
    ...extra,
  });
}

const terakhir = (runId: string) => api.ke("GET", pratinjauPath(runId)).at(-1);

describe("DatasetViewerDialog: modal layar penuh tabel & JSON", () => {
  it("membuka run terbaru dataset sasaran dengan metadata penarikan lengkap", async () => {
    pasang();
    renderHalaman(
      <DatasetViewerDialog
        open
        onOpenChange={() => {}}
        awal={{ sumber: "LAPANGAN", dataset: "entri_harga" }}
      />,
    );
    const dialog = await screen.findByRole("dialog");
    assert.match(dialog.className, /w-\[96vw\]/);
    assert.match(dialog.className, /h-\[92vh\]/);
    const meta = within(dialog);
    assert.ok(await screen.findByText("47,1 KiB"));
    assert.ok(meta.getAllByText("2.909").length > 0);
    assert.ok(screen.getByText("2026-12-22 07:00:30 WIB"));
    assert.ok(meta.getAllByText(RUN_BARU.run_id).length);
    assert.ok(screen.getByText("9f2c6a41d0b8…"));
    assert.ok(screen.getByLabelText("SHA-256 berkas cocok"));
    assert.ok(screen.getAllByText("FRESH").length);
    // Baris tabel dari halaman pertama run terbaru.
    const tabel = screen.getByRole("region", { name: "Tabel isi dataset" });
    assert.ok(within(tabel).getAllByText("1171").length > 0);
    assert.ok(within(tabel).getByText('=HYPERLINK("http://jahat")'));
    const req = terakhir(RUN_BARU.run_id);
    assert.equal(req?.query.get("page"), "1");
    assert.equal(req?.query.get("limit"), "100");
    assert.equal(api.ke("GET", pratinjauPath(RUN_LAMA.run_id)).length, 0);
  });

  it("pencarian, saringan kolom, dan paginasi dikirim ke server sebagai query", async () => {
    pasang();
    const { user } = renderHalaman(
      <DatasetViewerDialog
        open
        onOpenChange={() => {}}
        awal={{ sumber: "LAPANGAN", dataset: "entri_harga" }}
      />,
    );
    await screen.findByText("47,1 KiB");
    await user.type(screen.getByLabelText("Cari di semua kolom"), "beras");
    await user.type(screen.getByLabelText("kabupaten_kode"), "1171");
    fireEvent.change(screen.getByLabelText("Periode dari"), {
      target: { value: "2026-12-01" },
    });
    await waitFor(
      () => {
        const q = terakhir(RUN_BARU.run_id)?.query;
        assert.equal(q?.get("q"), "beras");
        assert.equal(q?.get("kabupaten"), "1171");
        assert.equal(q?.get("periode_dari"), "2026-12-01");
        assert.equal(q?.get("page"), "1");
      },
      { timeout: 3000 },
    );
    await user.click(
      screen.getByRole("button", { name: "Halaman berikutnya" }),
    );
    await waitFor(() =>
      assert.equal(terakhir(RUN_BARU.run_id)?.query.get("page"), "2"),
    );
    assert.equal(terakhir(RUN_BARU.run_id)?.query.get("kabupaten"), "1171");
    assert.ok(await screen.findByText("Halaman 2 dari 3"));

    // Urutan kolom hanya untuk halaman yang tampil: tidak ada permintaan baru.
    const sebelum = api.panggilan.length;
    await user.click(screen.getByRole("button", { name: /^nilai/ }));
    assert.equal(
      screen
        .getByRole("columnheader", { name: /^nilai/ })
        .getAttribute("aria-sort"),
      "ascending",
    );
    assert.equal(api.panggilan.length, sebelum);

    // Reset kembali ke halaman 1 tanpa saringan (sudah tersimpan di cache, jadi tanpa permintaan baru).
    await user.click(screen.getByRole("button", { name: /Reset saringan/ }));
    assert.equal(
      (screen.getByLabelText("kabupaten_kode") as HTMLInputElement).value,
      "",
    );
    assert.ok(await screen.findByText("Halaman 1 dari 3"));
  });

  it("mode JSON menampilkan pohon yang bisa dilipat, menyalin, dan mengunduh JSON", async () => {
    pasang();
    const disalin: string[] = [];
    const unduh = tangkapUnduhan();
    try {
      const { user } = renderHalaman(
        <DatasetViewerDialog
          open
          onOpenChange={() => {}}
          awal={{ sumber: "LAPANGAN", dataset: "entri_harga" }}
        />,
      );
      // Sesudah render: user-event memasang papan klip tiruannya sendiri saat `setup()`.
      Object.defineProperty(navigator, "clipboard", {
        configurable: true,
        value: { writeText: async (t: string) => void disalin.push(t) },
      });
      await screen.findByText("47,1 KiB");
      await user.click(screen.getByRole("tab", { name: "JSON" }));
      const pohon = await screen.findByRole("list", {
        name: "JSON baris halaman ini",
      });
      // Akar terbuka, 100 baris terlipat.
      assert.equal(within(pohon).getAllByText("8 kunci").length, 100);
      await user.click(screen.getByRole("button", { name: /Buka semua/ }));
      assert.ok(screen.getAllByText('"P-01"').length > 0);

      await user.click(screen.getByRole("button", { name: /Salin JSON/ }));
      await waitFor(() => assert.equal(disalin.length, 1));
      const salinan = JSON.parse(disalin[0]) as Record<string, unknown>[];
      assert.equal(salinan.length, 100);
      assert.deepEqual(salinan[0].atribut_json, {
        pasar_id: "P-01",
        petugas_nama: "[disamarkan]",
      });

      await user.click(screen.getByRole("button", { name: /Unduh JSON/ }));
      assert.equal(unduh.daftar.length, 1);
      assert.match(
        unduh.daftar[0].download,
        /^dataset-LAPANGAN-entri_harga-.*-halaman-1\.json$/,
      );

      await user.click(
        screen.getByRole("button", { name: /Manifest & metadata run/ }),
      );
      await user.click(screen.getByRole("button", { name: /Salin JSON/ }));
      await waitFor(() => assert.equal(disalin.length, 2));
      const manifest = JSON.parse(disalin[1]) as {
        meta: { run_id: string };
        manifest: { row_count: number };
      };
      assert.equal(manifest.meta.run_id, RUN_BARU.run_id);
      assert.equal(manifest.manifest.row_count, 2_909);
    } finally {
      unduh.pulihkan();
    }
  });

  it("ekspor CSV memuat semua halaman yang cocok dan menetralkan rumus spreadsheet", async () => {
    pasang();
    const unduh = tangkapUnduhan();
    const blob: Blob[] = [];
    URL.createObjectURL = (b: Blob | MediaSource) => {
      blob.push(b as Blob);
      return "blob:uji";
    };
    try {
      const { user } = renderHalaman(
        <DatasetViewerDialog
          open
          onOpenChange={() => {}}
          awal={{ sumber: "LAPANGAN", dataset: "entri_harga" }}
        />,
      );
      await screen.findByText("47,1 KiB");
      await user.click(screen.getByRole("button", { name: /Ekspor CSV/ }));
      await waitFor(() => assert.equal(blob.length, 1));
      const ekspor = api
        .ke("GET", pratinjauPath(RUN_BARU.run_id))
        .filter((r) => r.query.get("limit") === "200");
      assert.deepEqual(
        ekspor.map((r) => r.query.get("page")),
        ["1", "2"],
      );
      const teks = await blob[0].text();
      const baris = teks.replace(/^\ufeff/, "").split("\n");
      assert.equal(
        baris[0],
        "kunci_seri;sumber;kabupaten_kode;komoditas_kode;periode;nilai;is_carried_forward;atribut_json",
      );
      assert.equal(baris.length, 251);
      assert.ok(
        baris[1].startsWith(`"'=HYPERLINK(""http://jahat"")"`),
        baris[1],
      );
      assert.match(
        unduh.daftar[0].download,
        /^dataset-LAPANGAN-entri_harga-.*\.csv$/,
      );
      assert.ok(await screen.findByText("250 baris diekspor ke CSV."));
    } finally {
      unduh.pulihkan();
    }
  });

  it("berpindah sumber dan run riwayat dari dalam modal", async () => {
    pasang();
    const { user } = renderHalaman(
      <DatasetViewerDialog open onOpenChange={() => {}} awal={{}} />,
    );
    // Tanpa sasaran: dataset dengan run selesai paling baru (PIHPS).
    await waitFor(() =>
      assert.equal(api.ke("GET", pratinjauPath(RUN_PIHPS.run_id)).length, 1),
    );
    assert.ok(await screen.findByText("2026-12-22 08:40:20 WIB"));

    await user.click(screen.getByRole("combobox", { name: "Pilih sumber" }));
    await user.click(await screen.findByRole("option", { name: "LAPANGAN" }));
    await waitFor(() =>
      assert.equal(api.ke("GET", pratinjauPath(RUN_BARU.run_id)).length, 1),
    );

    await user.click(screen.getByRole("combobox", { name: "Pilih run" }));
    await user.click(
      await screen.findByRole("option", { name: /BASI · 118 baris/ }),
    );
    await waitFor(() =>
      assert.equal(api.ke("GET", pratinjauPath(RUN_LAMA.run_id)).length, 1),
    );
    assert.ok(await screen.findByText("2026-12-21 07:00:30 WIB"));
    assert.ok(screen.getAllByText("BASI").length);
  });

  it("tahun data membuka run backfill tahun itu, bukan hasil crawl terakhir", async () => {
    const RUN_2024 = run({
      run_id:
        "2026-12-22T13:SP2KP:sp2kp_kemendag_harian:BACKFILL:20241201-20241231",
      sumber: "SP2KP",
      dataset: "sp2kp_kemendag_harian",
      periode_dari: "2024-12-01",
      periode_sampai: "2024-12-31",
    });
    const RUN_2026 = run({
      run_id: "2026-12-23T08:SP2KP:sp2kp_kemendag_harian:JADWAL",
      sumber: "SP2KP",
      dataset: "sp2kp_kemendag_harian",
    });
    pasang({
      [`GET ${DAFTAR}`]: (p: PermintaanFetch) =>
        amplop({
          runs: /[?&]tahun=2024/.test(p.url) ? [RUN_2024] : [RUN_2026],
          grup: [
            {
              sumber: "SP2KP",
              dataset: "sp2kp_kemendag_harian",
              jumlah_run: 2,
              run_terbaru: RUN_2026,
            },
          ],
          cakupan: [
            { tahun: 2026, jumlah_run: 1, jumlah_baris: 120 },
            { tahun: 2024, jumlah_run: 11, jumlah_baris: 81_932 },
          ],
          halaman: { page: 1, limit: 100, total: 1 },
          object_storage_siap: true,
        }),
      [`GET ${pratinjauPath(RUN_2024.run_id)}`]: pratinjau(RUN_2024, 30),
      [`GET ${pratinjauPath(RUN_2026.run_id)}`]: pratinjau(RUN_2026, 30),
    });
    renderHalaman(
      <DatasetViewerDialog open onOpenChange={() => {}} awal={{}} />,
    );
    const tahun = await screen.findByRole("group", {
      name: "Tahun data tersimpan",
    });
    fireEvent.click(within(tahun).getByRole("button", { name: /^2024/ }));
    await waitFor(() =>
      assert.equal(api.ke("GET", pratinjauPath(RUN_2024.run_id)).length, 1),
    );
    assert.match(
      within(tahun).getByRole("button", { name: /^2024/ }).textContent ?? "",
      /81\.932 baris/,
    );
  });

  it("arsip yang tidak bisa dibaca tampil sebagai galat yang jelas", async () => {
    pasang({
      [`GET ${pratinjauPath(RUN_BARU.run_id)}`]: galatApi(
        409,
        "Arsip run ini tidak tersedia di object storage",
      ),
    });
    renderHalaman(
      <DatasetViewerDialog
        open
        onOpenChange={() => {}}
        awal={{ sumber: "LAPANGAN", dataset: "entri_harga" }}
      />,
    );
    assert.ok(await screen.findByText("Isi dataset gagal dimuat"));
    assert.ok(
      screen.getByText("Arsip run ini tidak tersedia di object storage"),
    );
  });
});

describe("JsonTree", () => {
  it("membuka dan menutup simpul dengan papan ketik serta mewarnai jenis nilai", async () => {
    const { user } = renderHalaman(
      <JsonTree
        label="Contoh"
        data={{
          nama: "beras",
          nilai: 12500,
          aktif: true,
          kosong: null,
          daftar: [1, 2],
        }}
      />,
    );
    const pohon = screen.getByRole("list", { name: "Contoh" });
    assert.ok(within(pohon).getByText('"beras"'));
    assert.ok(
      within(pohon).getByText("12500").className.includes("text-sky-700"),
    );
    assert.ok(within(pohon).getByText("true"));
    assert.ok(within(pohon).getByText("null"));
    const daftar = within(pohon).getByRole("button", { name: /"daftar"/ });
    assert.equal(daftar.getAttribute("aria-expanded"), "false");
    assert.ok(within(daftar).getByText("2 item"));
    daftar.focus();
    await user.keyboard("{Enter}");
    assert.equal(daftar.getAttribute("aria-expanded"), "true");
    assert.ok(within(pohon).getByText("2"));
    await user.keyboard(" ");
    assert.equal(daftar.getAttribute("aria-expanded"), "false");
  });
});
