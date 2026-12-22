import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import type {
  HasilValidasiImpor,
  RingkasanJenisImpor,
} from "@/lib/api/impor-data";
import { XLSX_CONTOH_BASE64 } from "@/lib/impor-data/__fixtures__/contoh-xlsx";
import { activeNav, remahRoti } from "@/lib/nav";
import { canAccessRoute } from "@/lib/rbac/routes";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  tangkapUnduhan,
  type FetchPalsu,
} from "@/test/render";
import { ImporDataPage } from "./impor-data-page";

const RINGKASAN: RingkasanJenisImpor[] = [
  {
    jenis: "inflasi",
    jumlah_baris: 12,
    jumlah_demo: 24,
    periode_terbaru: "2026-10-01",
    diimpor_terakhir: "2026-12-20T09:00:00Z",
    sumber: ["BPS"],
  },
  {
    jenis: "andil",
    jumlah_baris: 0,
    jumlah_demo: 60,
    periode_terbaru: null,
    diimpor_terakhir: null,
    sumber: [],
  },
  {
    jenis: "neraca-pangan",
    jumlah_baris: 0,
    jumlah_demo: 8,
    periode_terbaru: null,
    diimpor_terakhir: null,
    sumber: [],
  },
  {
    jenis: "neraca-wilayah",
    jumlah_baris: 0,
    jumlah_demo: 0,
    periode_terbaru: null,
    diimpor_terakhir: null,
    sumber: [],
  },
  {
    jenis: "ruang-fiskal",
    jumlah_baris: 4,
    jumlah_demo: 0,
    periode_terbaru: "2026-12-15",
    diimpor_terakhir: "2026-12-21T02:00:00Z",
    sumber: ["BPKA"],
  },
];

const CSV_INFLASI = [
  "Wilayah Kode;Periode;IHK;Inflasi-MtM;Inflasi YoY;inflasi_ytd;catatan",
  "11;2026-11;108,52;0,31;2,14;1,97;resmi",
  "1171;2026-11;109,10;0,40;2,50;2,05;",
  '1174;2026-11;107,80;0,22;"x";1,70;"baris; ketiga"',
  "",
].join("\r\n");

const pratinjau = [
  {
    wilayah_kode: "11",
    periode: "2026-11-01",
    ihk: 108.52,
    inflasi_mtm: 0.31,
    inflasi_yoy: 2.14,
    inflasi_ytd: 1.97,
  },
  {
    wilayah_kode: "1171",
    periode: "2026-11-01",
    ihk: 109.1,
    inflasi_mtm: 0.4,
    inflasi_yoy: 2.5,
    inflasi_ytd: 2.05,
  },
];

const VALID: HasilValidasiImpor = {
  jenis: "inflasi",
  jumlah_baris: 3,
  valid: true,
  galat: [],
  pratinjau,
  akan_ditambah: 2,
  akan_diperbarui: 1,
};

const TIDAK_VALID: HasilValidasiImpor = {
  ...VALID,
  valid: false,
  galat: [
    { baris: 4, kolom: "inflasi_yoy", pesan: "bukan angka" },
    { baris: 3, kolom: null, pesan: "kunci alami ganda di dalam berkas" },
  ],
};

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const pasang = (
  validasi: HasilValidasiImpor | ((req: { body: unknown }) => unknown) = VALID,
) => {
  api = pasangFetchPalsu({
    "GET /v1/impor-data/ringkasan": amplop(RINGKASAN),
    "POST /v1/impor-data/inflasi/validasi":
      typeof validasi === "function" ? validasi : amplop(validasi),
    "POST /v1/impor-data/inflasi": amplop({
      jenis: "inflasi",
      jumlah_baris: 3,
      ditambah: 2,
      diperbarui: 1,
    }),
  });
};

const unggah = async (
  user: ReturnType<typeof renderHalaman>["user"],
  isi: BlobPart,
  nama: string,
) => {
  const input = screen.getByLabelText(
    "Berkas CSV atau XLSX",
  ) as HTMLInputElement;
  await user.upload(
    input,
    new File([isi], nama, { type: nama.endsWith(".csv") ? "text/csv" : "" }),
  );
};

describe("rute dan navigasi /data/impor", () => {
  it("dijaga izin sumber.kelola dan terdaftar di grup Data", () => {
    assert.equal(canAccessRoute("MANAJER_DATA", "/data/impor"), true);
    assert.equal(canAccessRoute("ADMIN_SISTEM", "/data/impor?tab=andil"), true);
    assert.equal(canAccessRoute("STRATEGIS_BI", "/data/impor"), false);
    assert.equal(canAccessRoute("MANAJER_PROGRAM", "/data/impor"), false);
    // Validasi harga tetap memakai izinnya sendiri.
    assert.equal(canAccessRoute("STRATEGIS_BI", "/data/harga"), true);
    assert.equal(activeNav("/data/impor")?.perm, "sumber.kelola");
    assert.deepEqual(remahRoti("/data/impor"), ["Data", "Impor data resmi"]);
  });
});

describe("ImporDataPage", () => {
  it("menampilkan status dari ringkasan, tabel tujuan, tempat tampil, dan sumber yang boleh", async () => {
    pasang();
    const { user } = renderHalaman(<ImporDataPage />, { url: "/data/impor" });

    const status = await screen.findByRole("list", {
      name: "Status inflasi bulanan",
    });
    await waitFor(() =>
      assert.match(status.textContent ?? "", /Baris resmi12BPS/),
    );
    assert.match(
      status.textContent ?? "",
      /Baris DEMO24Tertimpa bila kuncinya sama/,
    );
    assert.match(status.textContent ?? "", /Periode terbaruOktober 2026/);
    assert.ok(screen.getByText("inflasi_bulanan"));
    assert.equal(
      screen
        .getByRole("link", { name: /inflasi tahunan, koridor sasaran/ })
        .getAttribute("href"),
      "/eksekutif",
    );
    assert.ok(
      screen.getByRole("tab", { name: /Ruang fiskal/, selected: false }),
    );

    await user.click(screen.getByRole("combobox", { name: "Sumber angka" }));
    const opsi = (await screen.findAllByRole("option")).map((o) =>
      o.textContent?.trim(),
    );
    assert.deepEqual(opsi, ["BPS", "BI"]);
    assert.equal(api.ke("GET", "/v1/impor-data/ringkasan").length, 1);
  });

  it("tab ruang fiskal: sumber Kanwil DJPb atau BPKA Aceh dan templat CSV per jenis", async () => {
    pasang();
    const { user } = renderHalaman(<ImporDataPage />, {
      url: "/data/impor?tab=ruang-fiskal",
    });
    const status = await screen.findByRole("list", {
      name: "Status ruang fiskal",
    });
    await waitFor(() =>
      assert.match(status.textContent ?? "", /Baris resmi4BPKA Aceh/),
    );
    assert.match(status.textContent ?? "", /Posisi terbaru15 Des 2026/);
    assert.ok(screen.getByText("ruang_fiskal"));

    await user.click(screen.getByRole("combobox", { name: "Sumber angka" }));
    const opsi = (await screen.findAllByRole("option")).map((o) =>
      o.textContent?.trim(),
    );
    assert.deepEqual(opsi, ["Kanwil DJPb", "BPKA Aceh"]);
    await user.keyboard("{Escape}");

    const unduhan = tangkapUnduhan();
    try {
      await user.click(
        screen.getByRole("button", { name: "Unduh templat CSV" }),
      );
      assert.deepEqual(
        unduhan.daftar.map((u) => u.download),
        ["templat-impor-ruang-fiskal.csv"],
      );
    } finally {
      unduhan.pulihkan();
    }
  });

  it("berkas tanpa kolom wajib ditolak di browser tanpa memanggil validasi", async () => {
    pasang();
    const { user } = renderHalaman(<ImporDataPage />, { url: "/data/impor" });
    await screen.findByRole("list", { name: "Status inflasi bulanan" });

    await unggah(
      user,
      "wilayah_kode,periode,ihk\n11,2026-11,108.5\n",
      "kurang.csv",
    );
    const alert = await screen.findByRole("alert");
    assert.match(
      alert.textContent ?? "",
      /Kolom wajib tidak ada: inflasi_mtm, inflasi_yoy, inflasi_ytd\. Header terbaca: wilayah_kode, periode, ihk\./,
    );
    assert.equal(api.ke("POST", "/v1/impor-data/inflasi/validasi").length, 0);
    assert.equal(screen.queryByRole("button", { name: /^Impor \d/ }), null);
  });

  it("XLSX dibaca di browser (header dinormalkan, tanggal jadi YYYY-MM-DD) sebelum dicek kolomnya", async () => {
    pasang();
    const { user } = renderHalaman(<ImporDataPage />, { url: "/data/impor" });
    await screen.findByRole("list", { name: "Status inflasi bulanan" });

    await unggah(
      user,
      Buffer.from(XLSX_CONTOH_BASE64, "base64"),
      "contoh.xlsx",
    );
    const alert = await screen.findByRole("alert");
    assert.match(
      alert.textContent ?? "",
      /Kolom wajib tidak ada: inflasi_mtm, inflasi_ytd\. Header terbaca: wilayah_kode, periode, ihk, inflasi_yoy\./,
    );
    assert.equal(api.ke("POST", "/v1/impor-data/inflasi/validasi").length, 0);
  });

  it("galat validasi server tampil per baris dan kolom; tombol impor nonaktif", async () => {
    pasang(TIDAK_VALID);
    const { user } = renderHalaman(<ImporDataPage />, { url: "/data/impor" });
    await screen.findByRole("list", { name: "Status inflasi bulanan" });

    await unggah(user, CSV_INFLASI, "inflasi-nov.csv");
    const tabel = await screen.findByRole("table", { name: "Galat validasi" });
    const baris = within(tabel)
      .getAllByRole("row")
      .slice(1)
      .map((r) => r.textContent);
    assert.deepEqual(baris, [
      "4inflasi_yoybukan angka",
      "3(baris)kunci alami ganda di dalam berkas",
    ]);
    assert.ok(screen.getByText("Tidak valid"));
    assert.equal(
      (
        screen.getByRole("button", {
          name: "Impor 3 baris",
        }) as HTMLButtonElement
      ).disabled,
      true,
    );

    const [req] = api.ke("POST", "/v1/impor-data/inflasi/validasi");
    assert.deepEqual(req.body, {
      sumber: "BPS",
      nama_berkas: "inflasi-nov.csv",
      baris: [
        {
          wilayah_kode: "11",
          periode: "2026-11",
          ihk: "108,52",
          inflasi_mtm: "0,31",
          inflasi_yoy: "2,14",
          inflasi_ytd: "1,97",
        },
        {
          wilayah_kode: "1171",
          periode: "2026-11",
          ihk: "109,10",
          inflasi_mtm: "0,40",
          inflasi_yoy: "2,50",
          inflasi_ytd: "2,05",
        },
        {
          wilayah_kode: "1174",
          periode: "2026-11",
          ihk: "107,80",
          inflasi_mtm: "0,22",
          inflasi_yoy: "x",
          inflasi_ytd: "1,70",
        },
      ],
    });
    assert.ok(screen.getByText("catatan"), "kolom tak dikenal dilaporkan");
    assert.equal(api.ke("POST", "/v1/impor-data/inflasi").length, 0);
  });

  it("galat permintaan dari server (mis. sumber ditolak) tampil sebagai peringatan", async () => {
    pasang(() => galatApi(400, "sumber DEMO tidak diizinkan untuk inflasi"));
    const { user } = renderHalaman(<ImporDataPage />, { url: "/data/impor" });
    await screen.findByRole("list", { name: "Status inflasi bulanan" });

    await unggah(user, CSV_INFLASI, "inflasi-nov.csv");
    const alert = await screen.findByRole("alert");
    assert.match(
      alert.textContent ?? "",
      /sumber DEMO tidak diizinkan untuk inflasi/,
    );
  });

  it("valid → ganti sumber memvalidasi ulang → impor dengan Idempotency-Key, toast, dan dashboard disegarkan", async () => {
    pasang(({ body }) =>
      amplop({
        ...VALID,
        sumber_diterima: (body as { sumber: string }).sumber,
      }),
    );
    const { user, qc } = renderHalaman(<ImporDataPage />, {
      url: "/data/impor",
    });
    qc.setQueryData(["eksekutif", "ringkasan", "prod"], { demo: false });
    qc.setQueryData(["eksekutif", "ringkasan", "staging"], { demo: true });
    qc.setQueryData(["operasional", "kpi", {}, "prod"], { ok: true });
    await screen.findByRole("list", { name: "Status inflasi bulanan" });

    await unggah(user, CSV_INFLASI, "inflasi-nov.csv");
    await screen.findByText("Valid");
    const ringkas = screen.getByText("Akan ditambah").parentElement!;
    assert.equal(within(ringkas).getByText("2").tagName, "DD");
    assert.equal(
      within(screen.getByText("Akan diperbarui").parentElement!).getByText("1")
        .tagName,
      "DD",
    );
    const pratinjauTabel = screen.getByRole("table", {
      name: "Pratinjau data",
    });
    assert.equal(within(pratinjauTabel).getAllByRole("row").length, 3);
    assert.match(pratinjauTabel.textContent ?? "", /108,52/);
    assert.equal(screen.queryByRole("table", { name: "Galat validasi" }), null);

    await user.click(screen.getByRole("combobox", { name: "Sumber angka" }));
    await user.click(await screen.findByRole("option", { name: "BI" }));
    await waitFor(() =>
      assert.equal(api.ke("POST", "/v1/impor-data/inflasi/validasi").length, 2),
    );
    assert.equal(
      (
        api.ke("POST", "/v1/impor-data/inflasi/validasi")[1].body as {
          sumber: string;
        }
      ).sumber,
      "BI",
    );

    const tombol = await screen.findByRole("button", { name: "Impor 3 baris" });
    await waitFor(() =>
      assert.equal((tombol as HTMLButtonElement).disabled, false),
    );
    await user.click(tombol);

    await screen.findByText("3 baris inflasi bulanan diimpor");
    assert.ok(
      screen.getByText("2 ditambah, 1 diperbarui. Tercatat di audit trail."),
    );
    const [komit] = api.ke("POST", "/v1/impor-data/inflasi");
    const kepala = (nama: string) =>
      Object.entries(komit.headers).find(([k]) => k.toLowerCase() === nama)?.[1] ?? "";
    assert.match(kepala("idempotency-key"), /^[0-9a-f-]{36}$/);
    // Bawaan baru: Prod (Real).
    assert.equal(kepala("x-garda-data-env"), "prod");
    assert.deepEqual(
      komit.body,
      api.ke("POST", "/v1/impor-data/inflasi/validasi")[1].body,
    );
    assert.ok(screen.getByRole("button", { name: "Impor berkas lain" }));

    await waitFor(() =>
      assert.equal(api.ke("GET", "/v1/impor-data/ringkasan").length, 2),
    );
    assert.equal(
      qc.getQueryState(["eksekutif", "ringkasan", "prod"])?.isInvalidated,
      true,
    );
    assert.equal(
      qc.getQueryState(["eksekutif", "ringkasan", "staging"])?.isInvalidated,
      true,
    );
    assert.equal(
      qc.getQueryState(["operasional", "kpi", {}, "prod"])?.isInvalidated,
      true,
    );
  });

  it("tanpa izin sumber.kelola halaman menolak dan tidak meminta apa pun", async () => {
    pasang();
    renderHalaman(<ImporDataPage />, {
      url: "/data/impor",
      sesi: penggunaSesi({ role: "STRATEGIS_BI" }),
    });
    assert.ok(await screen.findByText("Tidak ada akses"));
    assert.equal(screen.queryByLabelText("Berkas CSV atau XLSX"), null);
    assert.equal(api.panggilan.length, 0);
  });
});
