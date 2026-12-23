import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, it } from "node:test";
import { screen, waitFor, within } from "@testing-library/react";
import { MotionConfig } from "motion/react";
import { toTambahanEksekutif } from "@/lib/api/eksekutif";
import { ringkasanEksekutifKosong } from "@/lib/api/ml-prod";
import { PATH_PEMERATAAN } from "@/lib/api/pemerataan";
import {
  mockAnalisisPemerataan,
  mockTambahanEksekutif,
} from "@/lib/api/pemerataan-mock";
import type { WilayahMl } from "@/lib/api/ml";
import type { RingkasanEksekutif } from "@/lib/data/types";
import { META_PREDIKSI } from "@/lib/peta/aceh";
import { ROLE_PERMISSIONS } from "@/lib/rbac/permissions";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import { RingkasanDewan } from "./ringkasan-dewan";

const GEOJSON = "/geojson/aceh-kabupaten.geojson";
const batas = JSON.parse(
  readFileSync(join(process.cwd(), "public", GEOJSON), "utf8"),
) as unknown;

const data: RingkasanEksekutif = {
  ...ringkasanEksekutifKosong(),
  ...toTambahanEksekutif(mockTambahanEksekutif()),
  dampakAgregat: {
    penurunanInflasiKabPp: [
      { kode: "1171", pp: 0.1234 },
      { kode: "1113", pp: 0.05 },
    ],
    penurunanInflasiProvinsiPp: 0.0187,
    andilNasionalBps: 0.0365,
    asumsi: ["Elastisitas harga terhadap pasokan −0,6 (asumsi)."],
  },
};

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const pasang = (geojson: unknown = batas) => {
  api = pasangFetchPalsu({
    [`GET ${GEOJSON}`]: geojson,
    [`GET ${PATH_PEMERATAAN}`]: amplop(mockAnalisisPemerataan()),
  });
};

const petaSvg = () =>
  screen.findByRole("group", {
    name: "Peta inflasi dan neraca 23 kabupaten/kota Aceh",
  });

describe("Ringkasan Dewan Pengarah: peta 23 kab/kota", () => {
  it("menampilkan 23 kab/kota bernama di peta; memilih satu menampilkan penyebab, tetangga, dan rekomendasinya", async () => {
    pasang();
    const { user, container } = renderHalaman(<RingkasanDewan data={data} />, {
      url: "/eksekutif?tab=daerah",
    });

    const peta = await petaSvg();
    const wilayah = within(peta).getAllByRole("button");
    assert.equal(wilayah.length, 23);
    const nama = wilayah.map((w) => w.getAttribute("aria-label") ?? "");
    assert.ok(
      nama.some((n) =>
        n.startsWith("Kota Banda Aceh: inflasi m-t-m +1,08%, defisit 150 ton"),
      ),
    );
    assert.ok(nama.some((n) => n.startsWith("Kab. Simeulue:")));
    // Prioritas teratas terpilih sejak awal.
    assert.equal(
      within(peta)
        .getByRole("button", { name: /^Kota Banda Aceh:/ })
        .getAttribute("aria-pressed"),
      "true",
    );
    // Cincin neraca: surplus utuh, defisit putus-putus.
    assert.ok(
      container.querySelectorAll('[data-cincin="DEFISIT"]').length >= 10,
    );
    assert.ok(
      container.querySelectorAll('[data-cincin="SURPLUS"]').length >= 5,
    );
    assert.ok(
      container.querySelectorAll(".garda-denyut-svg").length >= 3,
      "kab/kota bertekanan tinggi berdenyut",
    );

    await user.click(
      within(peta).getByRole("button", { name: /^Kab\. Gayo Lues:/ }),
    );
    assert.equal(
      within(peta)
        .getByRole("button", { name: /^Kab\. Gayo Lues:/ })
        .getAttribute("aria-pressed"),
      "true",
    );
    assert.ok(screen.getByRole("heading", { name: "Kab. Gayo Lues" }));
    const penyebab = screen.getByRole("list", {
      name: "Penyebab Kab. Gayo Lues",
    });
    assert.match(
      penyebab.textContent ?? "",
      /Longsor ruas Blangkejeren–Kutacane/,
    );

    const tetangga = await screen.findByRole("list", {
      name: "Tetangga Kab. Gayo Lues",
    });
    const aceTenggara = within(tetangga).getByRole("button", {
      name: /Kab\. Aceh Tenggara/,
    });
    assert.match(aceTenggara.textContent ?? "", /Pemasok potensial/);
    assert.match(tetangga.textContent ?? "", /Sama-sama defisit/);

    const aliran = screen.getByRole("list", { name: "Aliran Kab. Gayo Lues" });
    assert.match(
      aliran.textContent ?? "",
      /Dari Kab\. Aceh Tenggara: 26,4 ton cabai merah keriting/,
    );
    const rekomendasi = screen.getByRole("list", {
      name: "Rekomendasi Kab. Gayo Lues",
    });
    assert.match(
      rekomendasi.textContent ?? "",
      /Kirim 26,4 ton cabai merah keriting dari Kab\. Aceh Tenggara/,
    );
    assert.match(
      rekomendasi.textContent ?? "",
      /Mitigasi gangguan jalan\/cuaca/,
    );
    assert.match(
      screen.getByText("Inflasi kab/kota (m-t-m)").parentElement?.textContent ??
        "",
      /−0,05 pp/,
    );

    // Tetangga dapat dipilih langsung dari rincian.
    await user.click(aceTenggara);
    assert.ok(
      await screen.findByRole("heading", { name: "Kab. Aceh Tenggara" }),
    );
  });

  it("daftar prioritas dan dampak agregat kab → provinsi → nasional terformat", async () => {
    pasang();
    const { user } = renderHalaman(<RingkasanDewan data={data} />, {
      url: "/eksekutif?tab=daerah",
    });

    const daftar = screen.getByRole("list", {
      name: "Daftar prioritas perbaikan",
    });
    const kartu = within(daftar).getAllByRole("button");
    assert.equal(kartu.length, 6);
    assert.match(
      kartu[0].textContent ?? "",
      /1Kota Banda Aceh.*\+1,08%.*Defisit.*Penyebab: Defisit cabai 150 ton/,
    );
    assert.match(
      kartu[0].textContent ?? "",
      /Target turun.*poin %.*Estimasi biaya.*Rp/,
    );

    await user.click(kartu[1]);
    assert.ok(screen.getByRole("heading", { name: "Kab. Simeulue" }));
    assert.equal(kartu[1].getAttribute("aria-pressed"), "true");

    const rantai = screen.getByRole("list", { name: "Rantai dampak" });
    await waitFor(() => {
      assert.match(rantai.textContent ?? "", /Kab\/kota \(terbesar\)−0,12 pp/);
      assert.match(rantai.textContent ?? "", /Provinsi Aceh−0,019 pp/);
      assert.match(rantai.textContent ?? "", /Andil nasional−0,04 bps/);
    });
    assert.match(
      rantai.textContent ?? "",
      /Kota Banda Aceh; 2 kab\/kota turun/,
    );
    assert.match(
      screen.getByRole("list", { name: "Asumsi dampak" }).textContent ?? "",
      /Elastisitas harga terhadap pasokan −0,6/,
    );

    // Analisis tetangga: Moran's I, kategori, dan aliran teratas.
    assert.ok(await screen.findByLabelText("Moran's I 0,310"));
    assert.match(
      screen.getByRole("list", { name: "Kab/kota Episentrum" }).textContent ??
        "",
      /Kota Banda Aceh/,
    );
    assert.equal(
      within(
        screen.getByRole("list", { name: "Aliran pemerataan teratas" }),
      ).getAllByRole("listitem").length,
      5,
    );
  });

  it("matriks 23 petak menjadi cadangan bila batas wilayah gagal dimuat", async () => {
    pasang({ __status: 404, body: {} });
    const { user } = renderHalaman(<RingkasanDewan data={data} />, {
      url: "/eksekutif?tab=daerah",
    });

    const matriks = await screen.findByRole("list", {
      name: "Matriks 23 kabupaten/kota",
    });
    const petak = within(matriks).getAllByRole("button");
    assert.equal(petak.length, 23);
    assert.match(
      petak[0].getAttribute("aria-label") ?? "",
      /^Kota Banda Aceh:/,
      "urut skor risiko tertinggi",
    );
    assert.ok(screen.getByText(/ditampilkan sebagai matriks/));

    await user.click(
      within(matriks).getByRole("button", { name: /^Kota Sabang:/ }),
    );
    assert.ok(screen.getByRole("heading", { name: "Kota Sabang" }));
  });

  it("gerak dikurangi: tanpa denyut dan aliran bergerak, tanpa galat animasi", async () => {
    pasang();
    const { container, user } = renderHalaman(
      <MotionConfig reducedMotion="always">
        <RingkasanDewan data={data} />
      </MotionConfig>,
      { url: "/eksekutif?tab=daerah" },
    );
    const peta = await petaSvg();
    assert.equal(within(peta).getAllByRole("button").length, 23);
    assert.equal(container.querySelector('[data-lapisan="denyut"]'), null);
    assert.equal(container.querySelectorAll(".garda-denyut-svg").length, 0);
    assert.equal(screen.queryByText(/Berdenyut/), null);
    await user.click(
      within(peta).getByRole("button", { name: /^Kota Lhokseumawe:/ }),
    );
    assert.ok(screen.getByRole("heading", { name: "Kota Lhokseumawe" }));
    const busur = container.querySelectorAll('[data-lapisan="aliran"] path');
    assert.ok(busur.length >= 1, "aliran tetap digambar");
    assert.ok(
      [...busur].every((p) => !p.classList.contains("garda-aliran-svg")),
    );
  });

  it("tanpa izin spasial: tidak memanggil analisis tetangga dan menjelaskannya", async () => {
    pasang();
    const sesi = penggunaSesi({
      role: "STRATEGIS_FMIPA",
      permissions: ROLE_PERMISSIONS.STRATEGIS_FMIPA.filter(
        (p) => p !== "spasial.lihat",
      ),
    });
    renderHalaman(<RingkasanDewan data={data} />, {
      url: "/eksekutif?tab=daerah",
      sesi,
    });
    await petaSvg();
    assert.equal(api.ke("GET", PATH_PEMERATAAN).length, 0);
    assert.ok(
      screen.getByText("Analisis tetangga butuh izin melihat data spasial."),
    );
    assert.ok(screen.getByText("Butuh izin melihat data spasial."));
    // Rekomendasi tetap ada dari daftar prioritas.
    assert.match(
      screen.getByRole("list", { name: "Rekomendasi Kota Banda Aceh" })
        .textContent ?? "",
      /Kirim/,
    );
  });

  it("analisis tetangga yang gagal dimuat dijelaskan tanpa menghilangkan peta dan prioritas", async () => {
    api = pasangFetchPalsu({
      [`GET ${GEOJSON}`]: batas,
      [`GET ${PATH_PEMERATAAN}`]: galatApi(500, "galat internal"),
    });
    renderHalaman(<RingkasanDewan data={data} />, {
      url: "/eksekutif?tab=daerah",
    });
    assert.ok(
      await screen.findByText(
        "Analisis tetangga gagal dimuat; coba lagi beberapa saat.",
      ),
    );
    assert.ok(
      screen.getByText(
        "Analisis spasial gagal dimuat; coba lagi beberapa saat.",
      ),
    );
    assert.equal(within(await petaSvg()).getAllByRole("button").length, 23);
    assert.ok(screen.getByRole("list", { name: "Daftar prioritas perbaikan" }));
  });

  it("tanpa neraca: peta diwarnai prediksi model dan tidak pernah menyebut seimbang", async () => {
    pasang();
    const mock = mockTambahanEksekutif();
    const tanpaNeraca: RingkasanEksekutif = {
      ...data,
      ...toTambahanEksekutif({
        ...mock,
        daerah: mock.daerah?.map((d) => ({ ...d, status_neraca: "SEIMBANG", surplus_defisit_ton: 0 })),
        pemerataan_ringkas: { aliran_teratas: [], total_volume_ton: 0, total_biaya_rp: 0, neraca_tersedia: false },
      }),
    };
    const p = (horizon: number, perubahanPct: number, status: "defisit" | "waspada") => ({
      horizon, tanggal: null, perubahanPct, status, komoditas: "Cabai merah keriting", jumlahKomoditas: 10, dariModel: 2,
    });
    const wilayahMl = [
      { wilayahKode: "1171", prediksi: [p(7, 5.5, "waspada"), p(30, 23.1, "defisit")] },
    ] as unknown as WilayahMl[];
    const { user, container } = renderHalaman(
      <RingkasanDewan data={tanpaNeraca} wilayahMl={wilayahMl} />,
      { url: "/eksekutif?tab=daerah" },
    );
    const peta = await petaSvg();
    const bandaAceh = () => within(peta).getByRole("button", { name: /^Kota Banda Aceh:/ });
    assert.match(
      bandaAceh().getAttribute("aria-label") ?? "",
      /prediksi \+23,1% cabai merah keriting.*neraca belum ada/,
    );
    assert.equal(bandaAceh().getAttribute("fill"), META_PREDIKSI.defisit.warna);
    // Daerah tanpa prediksi abu-abu, bukan "stabil".
    assert.equal(
      within(peta).getByRole("button", { name: /^Kab\. Simeulue:/ }).getAttribute("fill"),
      META_PREDIKSI.tanpa_data.warna,
    );
    assert.equal(container.querySelectorAll("[data-cincin]").length, 0);
    assert.equal(screen.queryByRole("list", { name: "Legenda neraca" })?.textContent?.includes("Defisit") ?? false, false);

    await user.click(screen.getByRole("tab", { name: "7 hari" }));
    assert.equal(bandaAceh().getAttribute("fill"), META_PREDIKSI.waspada.warna);
  });

  it("API lama tanpa data daerah menampilkan keadaan kosong", () => {
    api = pasangFetchPalsu({
      [`GET ${PATH_PEMERATAAN}`]: galatApi(404, "tidak ada"),
    });
    renderHalaman(<RingkasanDewan data={ringkasanEksekutifKosong()} />, {
      url: "/eksekutif?tab=daerah",
    });
    assert.ok(screen.getByText(/Belum ada analisis per kab\/kota/));
    assert.equal(api.panggilan.length, 0);
  });
});
