import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import {
  BARIS_JADWAL_KONTRAK,
  mockDaftarIndikator,
  mockDetailIndikator,
  mockJadwalData,
} from "@/lib/api/indikator-mock";
import {
  amplop,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
  type OpsiRender,
} from "@/test/render";
import { KatalogIndikatorPage } from "./katalog-indikator-page";

const DAFTAR = "/v1/indikator";
const DETAIL_NTP = "/v1/indikator/BPS%3Antp";
const JADWAL = "/v1/jadwal-data";
const JOBS = "/v1/ml/jobs";
const RUN = "/v1/ml/crawler/run";

const snapshot = (berjalan = false, sumber?: string[]) => ({
  timestamp: "2026-12-22T06:00:00Z",
  crawler: {
    configured: true,
    reachable: true,
    berjalan,
    sumber,
    progress_pct: berjalan ? 10 : 100,
    logs: [],
  },
  pipeline: {
    configured: true,
    reachable: true,
    berjalan: false,
    progress_pct: 100,
    logs: [],
  },
  chain: { aktif: false, tahap: "SIAGA", progress_pct: 0, logs: [] },
});

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

function pasang(sisip: Record<string, unknown> = {}) {
  api = pasangFetchPalsu({
    [`GET ${DAFTAR}`]: amplop(mockDaftarIndikator()),
    [`GET ${DETAIL_NTP}`]: amplop(mockDetailIndikator("BPS:ntp")),
    [`GET ${JADWAL}`]: amplop(mockJadwalData()),
    [`GET ${JOBS}`]: amplop(snapshot()),
    [`POST ${RUN}`]: amplop(snapshot(true, ["BPS"])),
    ...sisip,
  });
}

/** Router yang benar-benar mengubah URL, supaya `?id=` membuka detail seperti di aplikasi. */
const routerHidup: OpsiRender["router"] = {
  replace: (h: string) => window.history.replaceState(null, "", h),
  push: (h: string) => window.history.pushState(null, "", h),
};

const render = (url: string, opsi: Omit<OpsiRender, "url"> = {}) =>
  renderHalaman(<KatalogIndikatorPage />, {
    url,
    router: routerHidup,
    ...opsi,
  });

const baris = async (teks: string) =>
  within(
    (await screen.findAllByText(teks))
      .map((e) => e.closest("tr"))
      .find(Boolean)!,
  );

const barisData = () =>
  [...document.querySelectorAll("tbody tr")] as HTMLElement[];

describe("KatalogIndikatorPage: tab Indikator", () => {
  it("ringkasan dan baris katalog: sumber, kategori, periode, nilai, perubahan POIN/PERSEN, status, rilis berikutnya", async () => {
    pasang();
    render("/data/indikator");

    const ntp = await baris("Nilai Tukar Petani (NTP, 2018=100)");
    assert.ok(ntp.getByText("BPS:ntp"));
    assert.ok(ntp.getByText("Nilai Tukar Petani Menurut Provinsi (2018=100)"));
    assert.ok(ntp.getByText("Pertanian & pangan"));
    assert.ok(ntp.getByText("Bulanan"));
    assert.ok(ntp.getByText("Indonesia, Provinsi Aceh"));
    assert.ok(ntp.getByText("Nov 2026"));
    assert.ok(ntp.getByText("128,92"));
    assert.ok(ntp.getByText("+0,02%"));
    assert.ok(ntp.getByText("Valid"));
    assert.ok(ntp.getByText("±5 Jan 2027"));

    const inflasi = await baris("Inflasi tahunan (y-on-y)");
    assert.ok(inflasi.getByText("+0,12 poin"));
    assert.ok(inflasi.getByText("Naik 0,12 poin dari periode sebelumnya"));
    assert.ok(inflasi.getByText("Jatuh tempo — wajib tarik"));

    const makanan = await baris("Persentase pengeluaran makanan");
    assert.ok(makanan.getByText("Belum ada"));
    assert.ok(makanan.getByText("Tidak aktif"));

    const pdrb = await baris("PDRB atas dasar harga berlaku");
    assert.ok(pdrb.getByText("2025"));
    assert.ok(pdrb.getByText("Kota Banda Aceh"));

    const ringkas = screen.getByRole("list", {
      name: "Ringkasan katalog indikator",
    });
    assert.match(ringkas.textContent ?? "", /Indikator5/);
    assert.match(ringkas.textContent ?? "", /Wajib tarik ulang2/);
    assert.match(
      ringkas.textContent ?? "",
      /1 jatuh tempo · 1 kedaluwarsa · 0 gagal/,
    );
    // Sekali muat seluruh katalog; filter berjalan di tabel.
    assert.equal(api.ke("GET", DAFTAR)[0].query.toString(), "");
  });

  it("klik baris membuka detail lewat ?id= (id di-encode)", async () => {
    pasang();
    const { user } = render("/data/indikator");
    await user.click(
      (await screen.findAllByText("Nilai Tukar Petani (NTP, 2018=100)"))[0],
    );
    await waitFor(() =>
      assert.equal(
        new URLSearchParams(window.location.search).get("id"),
        "BPS:ntp",
      ),
    );
    assert.match(window.location.search, /id=BPS%3Antp/);
    assert.ok(
      await screen.findByRole("dialog", {
        name: "Nilai Tukar Petani (NTP, 2018=100)",
      }),
    );
    assert.equal(api.ke("GET", DETAIL_NTP).length, 1);
  });
});

describe("KatalogIndikatorPage: detail indikator", () => {
  it("metadata, tautan tabel sumber, jadwal, grafik, observasi wilayah × periode, dan riwayat tarik", async () => {
    pasang();
    const { user } = render("/data/indikator?id=BPS%3Antp");
    const dialog = await screen.findByRole("dialog", {
      name: "Nilai Tukar Petani (NTP, 2018=100)",
    });
    const d = within(dialog);

    const rincian = d.getByRole("region", { name: "Rincian indikator" });
    assert.match(rincian.textContent ?? "", /bps_pertanian/);
    assert.match(rincian.textContent ?? "", /nilai_tukar_petani/);
    assert.match(rincian.textContent ?? "", /Jan 2025 – Nov 2026/);

    const tautan = d.getByRole("link", { name: /Buka tabel di situs BPS/ });
    assert.equal(
      tautan.getAttribute("href"),
      "https://www.bps.go.id/id/statistics-table/2/MTc0MSMy/nilai-tukar-petani.html",
    );
    assert.equal(tautan.getAttribute("target"), "_blank");
    assert.match(tautan.getAttribute("rel") ?? "", /noopener/);

    const jadwal = within(
      d.getByRole("region", { name: "Jadwal & validitas" }),
    );
    assert.ok(jadwal.getByText("Valid"));
    assert.ok(jadwal.getByText("±5 Jan 2027"));
    // Tarik terakhir dan tarik berhasil terakhir: run yang sama, dalam WIB.
    assert.equal(jadwal.getAllByText("22 Des 2026 12.40 WIB").length, 2);
    assert.ok(jadwal.getByText("Data baru"));
    assert.ok(jadwal.getByText(/Data masih berlaku/));

    assert.ok(d.getByRole("combobox", { name: "Wilayah grafik" }));

    const tabel = d.getByRole("table", {
      name: "Observasi per wilayah dan periode",
    });
    assert.deepEqual(
      within(tabel)
        .getAllByRole("rowheader")
        .map((th) => th.textContent),
      ["Provinsi Aceh", "Indonesia"],
    );
    assert.equal(within(tabel).getAllByRole("columnheader").length, 13);
    assert.equal(
      within(tabel).getAllByRole("columnheader")[1].textContent,
      "Nov 2026",
    );
    await user.click(
      d.getByRole("button", { name: "Tampilkan semua 23 periode" }),
    );
    assert.equal(within(tabel).getAllByRole("columnheader").length, 24);

    const riwayat = d.getByRole("list", { name: "Riwayat tarik" });
    assert.deepEqual(
      within(riwayat)
        .getAllByRole("listitem")
        .map(
          (li) => li.textContent?.match(/Data baru|Data identik|Gagal/)?.[0],
        ),
      ["Data baru", "Data identik", "Gagal"],
    );
  });

  it("Tarik ulang di detail memicu crawler untuk sumbernya lalu menonaktifkan tombol", async () => {
    pasang();
    const { user } = render("/data/indikator?id=BPS%3Antp");
    const dialog = await screen.findByRole("dialog", {
      name: "Nilai Tukar Petani (NTP, 2018=100)",
    });
    const tombol = within(dialog).getByRole("button", {
      name: "Tarik ulang sumber BPS",
    });
    await waitFor(() => assert.equal(tombol.hasAttribute("disabled"), false));
    await user.click(tombol);
    await waitFor(() => assert.equal(api.ke("POST", RUN).length, 1));
    assert.deepEqual(api.ke("POST", RUN)[0].body, {
      sumber: ["BPS"],
      force: false,
    });
    await waitFor(() => assert.equal(tombol.hasAttribute("disabled"), true));
    assert.match(tombol.textContent ?? "", /Menarik/);
    await waitFor(() =>
      assert.ok(api.ke("GET", DAFTAR).length >= 2, "katalog dimuat ulang"),
    );
  });

  it("404: pesan indikator tidak ada", async () => {
    pasang({
      [`GET /v1/indikator/BPS%3Ahilang`]: {
        __status: 404,
        body: { code: "NOT_FOUND", message: "tidak ada" },
      },
    });
    render("/data/indikator?id=BPS%3Ahilang");
    const dialog = await screen.findByRole("dialog", {
      name: "Detail indikator",
    });
    assert.ok(
      await within(dialog).findByText("Indikator ini tidak ada di katalog."),
    );
  });
});

describe("KatalogIndikatorPage: tab Jadwal & validitas", () => {
  it("wajib tarik di atas dan disorot, badge status Indonesia, tombol tarik ulang per sumber", async () => {
    pasang({
      [`GET ${JADWAL}`]: amplop({
        ...mockJadwalData(),
        items: [...BARIS_JADWAL_KONTRAK].reverse(),
      }),
    });
    const { user } = render("/data/indikator?tab=jadwal");
    await screen.findByText("Harga konsumen SP2KP");

    const rows = barisData();
    assert.equal(rows.length, BARIS_JADWAL_KONTRAK.length);
    assert.match(rows[0].textContent ?? "", /harga_konsumen/);
    assert.match(rows[1].textContent ?? "", /bps_inflasi/);
    for (const r of rows.slice(0, 2))
      assert.match(r.textContent ?? "", /Wajib tarik ulang/);
    for (const r of rows.slice(2))
      assert.doesNotMatch(r.textContent ?? "", /Wajib tarik ulang/);

    assert.ok(within(rows[0]).getByText("Gagal — wajib tarik"));
    assert.ok(within(rows[1]).getByText("Jatuh tempo — wajib tarik"));
    const pihps = await baris("Harga pangan harian PIHPS");
    assert.ok(pihps.getByText("Menunggu rilis sumber"));
    assert.ok(pihps.getByText("Harian, H+1"));
    assert.ok(pihps.getByText("Tarik berikutnya 23 Des 2026"));
    const konsumsi = await baris("Konsumsi & pendapatan (BPS WebAPI)");
    assert.ok(konsumsi.getByText("Tidak aktif"));
    const inflasi = await baris("Inflasi & IHK (BPS WebAPI)");
    assert.ok(inflasi.getByText("Okt 2026"));
    assert.ok(inflasi.getByText("5 Des 2026"));
    assert.ok(inflasi.getByText("±5 Des 2026"));
    assert.ok(inflasi.getByText("Data baru"));

    const ringkas = screen.getByRole("list", {
      name: "Ringkasan jadwal & validitas data",
    });
    assert.match(ringkas.textContent ?? "", /Dataset6/);
    assert.match(ringkas.textContent ?? "", /Wajib tarik ulang2/);

    const lapangan = await baris("Entri harga lapangan");
    assert.equal(
      lapangan
        .getByRole("button", { name: "Tarik ulang sumber LAPANGAN" })
        .hasAttribute("disabled"),
      true,
    );

    const sp2kp = within(rows[0]).getByRole("button", {
      name: "Tarik ulang sumber SP2KP",
    });
    await waitFor(() => assert.equal(sp2kp.hasAttribute("disabled"), false));
    await user.click(sp2kp);
    await waitFor(() => assert.equal(api.ke("POST", RUN).length, 1));
    assert.deepEqual(api.ke("POST", RUN)[0].body, {
      sumber: ["SP2KP"],
      force: false,
    });
    await waitFor(() =>
      assert.ok(api.ke("GET", JADWAL).length >= 2, "jadwal dimuat ulang"),
    );
  });

  it("crawler berjalan: semua tombol tarik ulang nonaktif dan ada keterangan", async () => {
    pasang({ [`GET ${JOBS}`]: amplop(snapshot(true, ["BPS"])) });
    render("/data/indikator?tab=jadwal");
    assert.ok(
      await screen.findByText(/Crawler sedang berjalan \(BPS WebAPI\)/),
    );
    await screen.findByText("Harga konsumen SP2KP");
    const tombol = screen.getAllByRole("button", {
      name: /^Tarik ulang sumber/,
    });
    assert.equal(tombol.length, BARIS_JADWAL_KONTRAK.length);
    for (const t of tombol) assert.equal(t.hasAttribute("disabled"), true);
    const inflasi = await baris("Inflasi & IHK (BPS WebAPI)");
    assert.match(
      inflasi.getByRole("button", { name: "Tarik ulang sumber BPS" })
        .textContent ?? "",
      /Menarik/,
    );
  });

  it("peran tanpa sumber.kelola/model.kelola melihat jadwal tanpa tombol tarik ulang", async () => {
    pasang();
    render("/data/indikator?tab=jadwal", {
      sesi: penggunaSesi({ role: "STRATEGIS_BI" }),
    });
    await screen.findByText("Harga konsumen SP2KP");
    assert.equal(
      screen.queryAllByRole("button", { name: /Tarik ulang/ }).length,
      0,
    );
  });

  it("peran tanpa izin tarik ulang juga tidak mendapat tombol di detail", async () => {
    pasang();
    render("/data/indikator?id=BPS%3Antp", {
      sesi: penggunaSesi({ role: "STRATEGIS_BI" }),
    });
    const dialog = await screen.findByRole("dialog", {
      name: "Nilai Tukar Petani (NTP, 2018=100)",
    });
    assert.ok(within(dialog).getByRole("region", { name: "Jadwal & validitas" }));
    assert.equal(
      within(dialog).queryAllByRole("button", { name: /Tarik ulang/ }).length,
      0,
    );
  });
});
