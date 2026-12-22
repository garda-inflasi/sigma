import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import { mockMakroEksekutif } from "@/lib/api/indikator-mock";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { ExecutiveDashboard } from "./executive-dashboard";
import { TabMakro, hrefIndikator } from "./makro-eksekutif";

const MAKRO = "/v1/dashboard/eksekutif/makro";

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const kartu = async (nama: string) =>
  within(await screen.findByRole("article", { name: nama }));

describe("TabMakro: indikator makro BPS per kelompok", () => {
  it("kelompok urut kontrak, kartu dengan nilai, periode, perubahan POIN vs PERSEN, pembanding, jadwal", async () => {
    api = pasangFetchPalsu({ [`GET ${MAKRO}`]: amplop(mockMakroEksekutif()) });
    renderHalaman(<TabMakro />, { url: "/eksekutif?tab=makro" });

    await screen.findByRole("heading", { name: "Inflasi & harga", level: 2 });
    assert.deepEqual(
      screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent),
      ["Inflasi & harga", "Pertanian & pangan", "Ekonomi regional"],
    );

    const inflasi = await kartu("Inflasi tahunan (y-on-y)");
    assert.ok(inflasi.getByText("2,31%"));
    assert.ok(inflasi.getByText("Aceh · Okt 2026"));
    assert.ok(inflasi.getByText("+0,12 poin"));
    assert.ok(inflasi.getByText("Naik 0,12 poin dari periode sebelumnya"));
    assert.ok(inflasi.getByText("1,71%"));
    assert.match(
      inflasi.getByText(/^Rilis berikutnya/).textContent ?? "",
      /±5 Des 2026 \(periode Nov 2026\)/,
    );
    assert.ok(inflasi.getByText("Jatuh tempo — wajib tarik"));
    assert.ok(inflasi.getByText(/Tren 24 periode/));

    const ntp = await kartu("Nilai Tukar Petani (NTP, 2018=100)");
    assert.ok(ntp.getByText("128,92"));
    assert.ok(ntp.getByText("+0,02%"));
    assert.ok(ntp.getByText("Aceh · Nov 2026"));
    assert.ok(ntp.getByText("Valid"));
    assert.ok(ntp.getByText("Hanya tingkat provinsi"));
    assert.equal(ntp.queryByRole("button", { name: /Peringkat/ }), null);

    const catatan = screen.getByRole("complementary", {
      name: "Catatan indikator makro",
    });
    assert.match(
      catatan.textContent ?? "",
      /PDRB provinsi = jumlah 23 kab\/kota/,
    );
    assert.match(
      screen.getByText(/indikator BPS dalam/).textContent ?? "",
      /1 wajib tarik ulang/,
    );
  });

  it("catatan kaki agregat dan peringkat kab/kota yang bisa dibuka", async () => {
    api = pasangFetchPalsu({ [`GET ${MAKRO}`]: amplop(mockMakroEksekutif()) });
    const { user } = renderHalaman(<TabMakro />, {
      url: "/eksekutif?tab=makro",
    });

    const pdrb = await kartu("PDRB atas dasar harga berlaku");
    assert.ok(pdrb.getByText("Aceh · 2025"));
    assert.ok(pdrb.getByText("251.341"));
    assert.ok(pdrb.getByText("+5,56%"));
    assert.match(
      pdrb.getByText(/^\* Nilai provinsi = jumlah kab\/kota/).textContent ?? "",
      /BPS tidak menerbitkan baris provinsi/,
    );
    assert.equal(
      pdrb.queryByText(/^Indonesia:/),
      null,
      "tanpa pembanding nasional",
    );

    const tombol = pdrb.getByRole("button", { name: "Peringkat 2 kab/kota" });
    assert.equal(tombol.getAttribute("aria-expanded"), "false");
    await user.click(tombol);
    assert.equal(tombol.getAttribute("aria-expanded"), "true");
    const tabel = pdrb.getByRole("table", {
      name: "Peringkat kab/kota PDRB atas dasar harga berlaku",
    });
    assert.deepEqual(
      within(tabel)
        .getAllByRole("rowheader")
        .map((th) => th.textContent),
      ["Kota Banda Aceh", "Kabupaten Simeulue"],
    );
    assert.ok(within(tabel).getByText("24.568 miliar Rp"));

    const inflasi = await kartu("Inflasi tahunan (y-on-y)");
    await user.click(
      inflasi.getByRole("button", { name: "Peringkat 3 kab/kota" }),
    );
    const tabelInflasi = inflasi.getByRole("table", {
      name: "Peringkat kab/kota Inflasi tahunan (y-on-y)",
    });
    assert.deepEqual(
      within(tabelInflasi)
        .getAllByRole("row")
        .slice(1)
        .map((r) => r.textContent),
      ["1Kota Langsa3,12%", "2Kota Banda Aceh2,45%", "3Kota Lhokseumawe1,98%"],
    );
  });

  it("tautan detail ke katalog hanya untuk pemegang sumber.lihat", async () => {
    api = pasangFetchPalsu({ [`GET ${MAKRO}`]: amplop(mockMakroEksekutif()) });
    renderHalaman(<TabMakro />, { url: "/eksekutif?tab=makro" });
    const ntp = await kartu("Nilai Tukar Petani (NTP, 2018=100)");
    assert.equal(
      ntp
        .getByRole("link", {
          name: "Detail Nilai Tukar Petani (NTP, 2018=100)",
        })
        .getAttribute("href"),
      "/data/indikator?id=BPS%3Antp",
    );
    assert.equal(
      hrefIndikator("BPS:pdrb_adhb"),
      "/data/indikator?id=BPS%3Apdrb_adhb",
    );
  });

  it("peran tanpa sumber.lihat: kartu tanpa tautan katalog", async () => {
    api = pasangFetchPalsu({ [`GET ${MAKRO}`]: amplop(mockMakroEksekutif()) });
    renderHalaman(<TabMakro />, {
      url: "/eksekutif?tab=makro",
      sesi: penggunaSesi({ role: "MANAJER_KEBIJAKAN" }),
    });
    await kartu("Nilai Tukar Petani (NTP, 2018=100)");
    assert.equal(screen.queryAllByRole("link").length, 0);
  });

  it("kosong: keterangan dan tautan ke jadwal & validitas", async () => {
    api = pasangFetchPalsu({
      [`GET ${MAKRO}`]: amplop({
        dihitung_pada: null,
        kelompok: [],
        catatan: [],
      }),
    });
    renderHalaman(<TabMakro />, { url: "/eksekutif?tab=makro" });
    assert.ok(await screen.findByText("Belum ada indikator makro BPS"));
    assert.equal(
      screen
        .getByRole("link", { name: "Buka jadwal & validitas data" })
        .getAttribute("href"),
      "/data/indikator?tab=jadwal",
    );
  });

  it("galat: panel galat dengan coba lagi", async () => {
    let n = 0;
    api = pasangFetchPalsu({
      [`GET ${MAKRO}`]: () =>
        ++n === 1
          ? galatApi(500, "Basis data indikator tidak terjangkau")
          : amplop(mockMakroEksekutif()),
    });
    const { user } = renderHalaman(<TabMakro />, {
      url: "/eksekutif?tab=makro",
    });
    const alert = await screen.findByRole("alert");
    assert.match(alert.textContent ?? "", /Indikator makro gagal dimuat/);
    assert.match(
      alert.textContent ?? "",
      /Basis data indikator tidak terjangkau/,
    );
    await user.click(within(alert).getByRole("button", { name: /Coba lagi/ }));
    assert.ok(
      await screen.findByRole("heading", { name: "Inflasi & harga", level: 2 }),
    );
  });
});

describe("ExecutiveDashboard: tab Makro", () => {
  it("tab Makro sesudah Neraca & fiskal, memuat /makro dengan header lingkungan data", async () => {
    api = pasangFetchPalsu({ [`GET ${MAKRO}`]: amplop(mockMakroEksekutif()) });
    renderHalaman(<ExecutiveDashboard />, { url: "/eksekutif?tab=makro" });

    const tabs = screen.getAllByRole("tab").map((t) => t.textContent);
    assert.equal(tabs.at(-1), "Makro");
    assert.equal(tabs.at(-2), "Neraca & fiskal");
    assert.equal(
      screen.getByRole("tab", { name: "Makro" }).getAttribute("aria-selected"),
      "true",
    );

    await screen.findByRole("heading", {
      name: "Pertanian & pangan",
      level: 2,
    });
    await waitFor(() => assert.equal(api.ke("GET", MAKRO).length, 1));
    const header = Object.entries(api.ke("GET", MAKRO)[0].headers).find(
      ([k]) => k.toLowerCase() === "x-garda-data-env",
    );
    assert.ok(header && ["prod", "staging"].includes(header[1]), String(header));
  });
});
