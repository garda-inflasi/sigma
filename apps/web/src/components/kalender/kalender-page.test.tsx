import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { Bencana, Dampak, Peristiwa } from "@/lib/api/kalender";
import { contohDetail, contohPeristiwa } from "@/lib/kalender/__contoh";
import { hariIniWib } from "@/lib/ml/forecast";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
  type OpsiRender,
} from "@/test/render";
import { KalenderPage } from "./kalender-page";

const PATH = "/v1/kalender";
const hariIni = hariIniWib();
const TAHUN = Number(hariIni.slice(0, 4));

const lengkap = (perlu = false) => ({
  tahun: TAHUN + 1,
  perlu_perhatian: perlu,
  belum_ada: perlu ? [{ seri_kode: "UJI_A", nama: "Uji A" }] : [],
  perkiraan: [],
  tanpa_dasar_hukum: [],
  belum_disetujui: [],
  jumlah: { disetujui: 0, libur_nasional: 0, cuti_bersama: 0 },
});

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

/** Daftar palsu yang menghormati filter status, supaya antrean dan kalender berbeda isi. */
function pasang(items: Peristiwa[], sisip: Record<string, unknown> = {}) {
  api = pasangFetchPalsu({
    [`GET ${PATH}`]: (req: { query: URLSearchParams }) => {
      const s = req.query.get("status")?.split(",");
      return amplop(items.filter((p) => !s || s.includes(p.status)));
    },
    [`GET ${PATH}/kelengkapan`]: amplop(lengkap()),
    [`GET ${PATH}/regulasi`]: amplop([]),
    ...sisip,
  });
}

const routerHidup: OpsiRender["router"] = {
  replace: (h) => window.history.replaceState(null, "", h),
  push: (h) => window.history.pushState(null, "", h),
};
const render = (
  tab = "",
  role: "MANAJER_DATA" | "STRATEGIS_BPS" | "ADMIN_SISTEM" = "MANAJER_DATA",
  id = "u-1",
) =>
  renderHalaman(<KalenderPage />, {
    url: `/data/kalender${tab}`,
    router: routerHidup,
    sesi: penggunaSesi({ role, id }),
  });

const peristiwaHariIni = (s: Partial<Peristiwa> = {}) =>
  contohPeristiwa({
    tanggal_mulai: hariIni,
    tanggal_selesai: hariIni,
    ...s,
  });

describe("Tab Kalender", () => {
  it("menampilkan peristiwa hari ini dan panah memindahkan fokus", async () => {
    pasang([peristiwaHariIni({ kepastian: "PERKIRAAN" })]);
    render();
    const kisi = await screen.findByRole("grid");
    const sel = await within(kisi).findByRole("gridcell", {
      name: /1 peristiwa: Peristiwa uji \(perkiraan\)/,
    });
    assert.equal(sel.getAttribute("tabindex"), "0");
    assert.ok(
      within(
        screen.getByRole("list", { name: "Peristiwa pada tanggal terpilih" }),
      ).getByText("Perkiraan"),
    );
    sel.focus();
    fireEvent.keyDown(sel, { key: "ArrowRight" });
    await waitFor(() => {
      const aktif = document.activeElement as HTMLElement;
      assert.equal(aktif.getAttribute("role"), "gridcell");
      assert.ok((aktif.dataset.tanggal ?? "") > hariIni);
    });
    assert.equal(api.ke("GET", PATH)[0].query.has("status"), true);
  });

  it("galat tampil sebagai galat, bukan kalender kosong", async () => {
    pasang([], { [`GET ${PATH}`]: galatApi(500, "rusak") });
    render();
    assert.ok(await screen.findByText("Kalender gagal dimuat"));
    assert.equal(screen.queryByRole("grid"), null);
  });

  it("peringatan kelengkapan hanya bila perlu perhatian", async () => {
    pasang([], { [`GET ${PATH}/kelengkapan`]: amplop(lengkap(true)) });
    render();
    assert.ok(await screen.findByText(`Kalender ${TAHUN + 1} belum lengkap`));
  });

  it("tampilan tahun membuka bulan yang dipilih", async () => {
    pasang([]);
    const { user } = render();
    await user.click(await screen.findByRole("tab", { name: "Tahun" }));
    await user.click(await screen.findByRole("button", { name: /Buka Maret/ }));
    assert.ok(
      await screen.findByRole("grid", { name: `Kalender Maret ${TAHUN}` }),
    );
  });
});

describe("Formulir peristiwa", () => {
  it("menambah: validasi klien dulu, lalu POST dan membuka detailnya", async () => {
    const jadi = contohDetail({ id: "p-9", nama: "Acara uji", status: "DRAF" });
    pasang([], {
      [`POST ${PATH}`]: amplop(jadi),
      [`GET ${PATH}/p-9`]: amplop(jadi),
      [`GET ${PATH}/p-9/riwayat`]: amplop([]),
    });
    const { user } = render("?tab=daftar");
    await user.click(
      await screen.findByRole("button", { name: "Tambah peristiwa" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    await user.click(dialog.getByRole("button", { name: "Simpan draf" }));
    assert.ok(await dialog.findByText("Nama wajib diisi."));
    assert.equal(api.ke("POST", PATH).length, 0);

    await user.type(dialog.getByLabelText(/Nama peristiwa/), "Acara uji 2027");
    await user.type(dialog.getByLabelText(/Tanggal mulai/), "05022027");
    await user.click(dialog.getByRole("button", { name: "Simpan draf" }));
    await waitFor(() => assert.equal(api.ke("POST", PATH).length, 1));
    const badan = api.ke("POST", PATH)[0].body as Record<string, unknown>;
    assert.equal(badan.seri_kode, "ACARA_UJI");
    assert.equal(badan.tanggal_mulai, "2027-02-05");
    assert.equal(badan.tanggal_selesai, "2027-02-05");
    assert.ok(await screen.findByRole("button", { name: "Ajukan" }));
  });

  it("mengubah yang disetujui: menjelaskan revisi, mengirim versi dan hanya bidang yang berubah", async () => {
    const p = contohDetail({ id: "p-1" });
    pasang([], {
      [`GET ${PATH}/p-1`]: amplop(p),
      [`GET ${PATH}/p-1/riwayat`]: amplop([]),
      [`PATCH ${PATH}/p-1`]: galatApi(409, "basi", "KALENDER_VERSI_BASI"),
    });
    const { user } = render("?id=p-1");
    await user.click(await screen.findByRole("button", { name: "Buat revisi" }));
    const dialog = within(
      await screen.findByRole("dialog", { name: /Buat revisi/ }),
    );
    assert.ok(dialog.getByText(/isinya tidak ditimpa/));
    await user.type(dialog.getByLabelText(/Catatan/), "cek");
    await user.click(dialog.getByRole("button", { name: "Simpan revisi" }));
    assert.ok(await dialog.findByText(/sudah diubah orang lain/));
    assert.deepEqual(api.ke("PATCH", `${PATH}/p-1`)[0].body, {
      catatan: "cek",
      versi: 3,
    });
  });
});

describe("Persetujuan", () => {
  const usulan = contohPeristiwa({
    id: "p-2",
    status: "DIAJUKAN",
    menggantikan_id: "p-1",
    tanggal_selesai: "2026-12-12",
    diajukan_oleh: { id: "u-1", nama: "Pengaju Uji" },
  });
  const detail = contohDetail({ ...usulan, sebelumnya: contohPeristiwa() });

  it("membandingkan sebelum/sesudah lalu menyetujui dengan versi", async () => {
    pasang([usulan], {
      [`GET ${PATH}/p-2`]: amplop(detail),
      [`POST ${PATH}/p-2/setujui`]: amplop({ ...usulan, status: "DISETUJUI" }),
    });
    const { user } = render("?tab=persetujuan", "STRATEGIS_BPS", "u-2");
    const tabel = await screen.findByRole("table", {
      name: "Perbandingan sebelum dan sesudah",
    });
    assert.match(tabel.textContent ?? "", /11 Des 2026.*12 Des 2026/);
    await user.click(screen.getByRole("button", { name: "Setujui" }));
    await waitFor(() =>
      assert.deepEqual(api.ke("POST", `${PATH}/p-2/setujui`)[0]?.body, {
        versi: 3,
      }),
    );
  });

  it("pengaju sendiri: tombol nonaktif dengan penjelasan", async () => {
    pasang([usulan], { [`GET ${PATH}/p-2`]: amplop(detail) });
    render("?tab=persetujuan", "ADMIN_SISTEM", "u-1");
    assert.ok(await screen.findByText(/Anda yang mengajukan usulan ini/));
    for (const name of ["Setujui", "Tolak"])
      assert.ok(
        screen.getByRole("button", { name }).hasAttribute("disabled"),
        name,
      );
  });

  it("perbandingan gagal dimuat: belum boleh menyetujui", async () => {
    pasang([usulan], { [`GET ${PATH}/p-2`]: galatApi(500, "rusak") });
    render("?tab=persetujuan", "STRATEGIS_BPS", "u-2");
    assert.ok(await screen.findByText(/Perbandingan gagal dimuat/));
    assert.ok(
      screen.getByRole("button", { name: "Setujui" }).hasAttribute("disabled"),
    );
  });
});

describe("Bencana, dasar hukum, dan dampak", () => {
  it("fase bertanggal akhir dapat diperpanjang sebagai baris baru", async () => {
    const b: Bencana = {
      ...contohPeristiwa({
        kategori: "BENCANA",
        nama: "Bencana uji",
        cakupan: "KABUPATEN",
        kabupaten: [{ kode: "1101", nama: "Simeulue" }],
        bencana: {
          jenis: "BANJIR",
          keparahan: "BERAT",
          dampak_pasokan: "",
          sumber_data: "",
        },
      }),
      gangguan_jalan: [],
      fase: [
        {
          id: "f-1",
          bencana_id: "p-1",
          kabupaten: { kode: "1101", nama: "Simeulue" },
          fase: "TANGGAP_DARURAT",
          mulai: "2026-12-01",
          selesai: "2026-12-10",
          diketahui_pada: "2026-12-01",
          regulasi: null,
          perpanjangan_dari: null,
          catatan: "",
          versi: 1,
        },
      ],
    };
    pasang([], {
      [`GET ${PATH}/bencana`]: amplop([b]),
      [`POST ${PATH}/fase/f-1/perpanjang`]: amplop(b.fase[0]),
    });
    const { user } = render("?tab=bencana");
    await user.click(await screen.findByText("Simeulue", { selector: "summary *" }));
    await user.click(screen.getByRole("button", { name: "Perpanjang" }));
    const dialog = within(await screen.findByRole("dialog"));
    const sampai = dialog.getByLabelText(/Diperpanjang sampai/);
    await user.type(sampai, "10122026");
    await user.click(dialog.getByRole("button", { name: "Perpanjang" }));
    assert.ok(await dialog.findByText(/sesudah tanggal selesai yang lama/));
    await user.clear(sampai);
    await user.type(sampai, "20122026");
    await user.click(dialog.getByRole("button", { name: "Perpanjang" }));
    await waitFor(() =>
      assert.deepEqual(api.ke("POST", `${PATH}/fase/f-1/perpanjang`)[0]?.body, {
        selesai: "2026-12-20",
        diketahui_pada: hariIni,
        regulasi_id: null,
        catatan: "",
      }),
    );
  });

  it("dasar hukum yang masih dipakai tidak dapat dihapus", async () => {
    pasang([contohPeristiwa()], {
      [`GET ${PATH}/regulasi`]: amplop([
        {
          id: "r-1",
          jenis: "QANUN",
          nomor: "UJI-1",
          tahun: 2020,
          tentang: "Peraturan uji",
          tanggal_penetapan: null,
          tanggal_berlaku: null,
          url_sumber: null,
          status: "BERLAKU",
          pengganti_id: null,
          catatan: "",
          versi: 1,
          jumlah_peristiwa: 1,
        },
      ]),
    });
    const { user } = render("?tab=regulasi");
    await user.click(
      await screen.findByRole("button", { name: "Qanun UJI-1 Tahun 2020" }),
    );
    const panel = within(await screen.findByRole("dialog"));
    assert.ok(await panel.findByText("Peristiwa uji"));
    assert.ok(panel.getByRole("button", { name: "Hapus" }).hasAttribute("disabled"));
  });

  it("dampak: kurang dari cukup menulis 'Data belum cukup', bukan grafik", async () => {
    const d: Dampak = {
      versi: 7,
      siklus_terakhir: null,
      akurasi: { peristiwa: { mape: 4.2, n: 12 }, biasa: null },
      seri: [{ seri_kode: "UJI", nama: "Seri uji", jumlah_kejadian: 2 }],
      pergerakan: [
        {
          seri_kode: "UJI",
          komoditas_kode: "GLA",
          komoditas_nama: "Gula pasir",
          jumlah_kejadian: 2,
          cukup: false,
          titik: [{ hari: 0, perubahan_pct: 1 }],
        },
      ],
    };
    pasang([], { [`GET ${PATH}/dampak`]: amplop(d) });
    render("?tab=dampak");
    assert.ok(await screen.findByText("Data belum cukup"));
    assert.ok(screen.getByText(/Baru 2 kejadian/));
    assert.ok(screen.getByText("4,2%"));
    assert.equal(screen.queryByRole("figure"), null);
  });

  it("dampak: cukup menampilkan jumlah kejadian dan tabel angkanya", async () => {
    pasang([], {
      [`GET ${PATH}/dampak`]: amplop({
        versi: 7,
        siklus_terakhir: null,
        akurasi: null,
        seri: [{ seri_kode: "UJI", nama: "Seri uji", jumlah_kejadian: 3 }],
        pergerakan: [
          {
            seri_kode: "UJI",
            komoditas_kode: "GLA",
            komoditas_nama: "Gula pasir",
            jumlah_kejadian: 3,
            cukup: true,
            titik: [
              { hari: -14, perubahan_pct: 0 },
              { hari: 0, perubahan_pct: 2.5 },
            ],
          },
        ],
      } satisfies Dampak),
    });
    render("?tab=dampak");
    const grafik = await screen.findByRole("figure");
    assert.match(grafik.textContent ?? "", /3 kejadian/);
    assert.match(grafik.textContent ?? "", /Hari H.*\+2,5%/);
  });
});

/** happy-dom mempertahankan huruf besar nama header. */
const kunciIdempoten = (headers: Record<string, string>) =>
  Object.entries(headers).find(
    ([k]) => k.toLowerCase() === "idempotency-key",
  )?.[1];

describe("Impor", () => {
  it("pratinjau dulu tanpa kunci, galat per baris menahan impor; lolos → Idempotency-Key", async () => {
    let valid = false;
    pasang([], {
      [`POST ${PATH}/impor`]: () =>
        amplop({
          jumlah_baris: 1,
          valid,
          galat: valid
            ? []
            : [{ baris: 2, kolom: "tanggal_mulai", pesan: "bukan tanggal" }],
          pratinjau: [],
          ditambah: valid ? 1 : 0,
        }),
    });
    const { user } = render("?tab=daftar");
    await user.click(await screen.findByRole("button", { name: "Impor" }));
    const dialog = within(await screen.findByRole("dialog"));
    const berkas = new File(
      [
        "seri_kode,nama,kategori,hari_libur,tanggal_mulai,tanggal_selesai,kepastian,diketahui_pada,cakupan\nUJI,Uji,EVENT,tidak,x,2027-01-01,PERKIRAAN,2026-01-01,PROVINSI\n",
      ],
      "uji.csv",
      { type: "text/csv" },
    );
    const input = dialog.getByLabelText(/Berkas CSV/);
    await user.upload(input, berkas);
    assert.ok(await dialog.findByText("bukan tanggal"));
    const tombol = dialog.getByRole("button", { name: /Impor 1 baris/ });
    assert.ok(tombol.hasAttribute("disabled"));
    const [cek] = api.ke("POST", `${PATH}/impor`);
    assert.equal((cek.body as { pratinjau: boolean }).pratinjau, true);
    assert.equal(kunciIdempoten(cek.headers), undefined);

    valid = true;
    await user.upload(input, berkas);
    await waitFor(() => assert.equal(tombol.hasAttribute("disabled"), false));
    await user.click(tombol);
    await waitFor(() => {
      const akhir = api.ke("POST", `${PATH}/impor`).at(-1)!;
      assert.equal((akhir.body as { pratinjau: boolean }).pratinjau, false);
      assert.match(kunciIdempoten(akhir.headers) ?? "", /^[0-9a-f-]{36}$/);
    });
  });
});
