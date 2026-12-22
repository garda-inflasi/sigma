import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { toLampiranMl } from "@/lib/api/ml";
import { PREDIKSI_DETAIL_C05 } from "@/lib/api/__fixtures__/ml/nyata";
import {
  adaKonteks,
  toBarisModel,
  toBarisProyeksi,
  toKartuKendala,
  toKonteksProyeksi,
  toModelTerpilih,
  toProyeksiXai,
  type ModelResponse,
  type ProyeksiResponse,
  type RingkasanResponse,
} from "./prediksi";

describe("toKonteksProyeksi", () => {
  it("API lama tanpa konteks: kosong/null dan tidak basi", () => {
    const k = toKonteksProyeksi(undefined);
    assert.deepEqual(k, {
      cutoffData: null,
      tanggalDataTerakhir: null,
      umurDataHari: null,
      dataBasi: false,
      modelTerpilih: null,
      seriCrawler: [],
      seriLapangan: [],
      jalurProyeksi: [],
      kartuKendala: [],
      peringatan: [],
      kabupatenTersedia: [],
    });
    assert.equal(adaKonteks({}), false);
    assert.equal(adaKonteks({ peringatan: [] }), true);
  });

  it("membuang titik tidak sah, melepas rentang terbalik, dan tidak memakai proyeksi sebelum cutoff", () => {
    const k = toKonteksProyeksi({
      cutoff_data: "2026-12-21",
      umur_data_hari: 1,
      seri_crawler: [
        { tanggal: "2026-12-21", nilai: 41000, sumber: "SRC-BI" },
        { tanggal: "2026-12-20", nilai: 0, sumber: "SRC-BI" },
        { tanggal: "bukan-tanggal", nilai: 40000 },
      ],
      seri_lapangan: [{ tanggal: "2026-12-22", nilai: 41500, n: 2 }],
      jalur_proyeksi: [
        { horizon_hari: 0, tanggal: "2026-12-21", nilai: 41000 },
        {
          horizon_hari: 2,
          tanggal: "2026-12-23",
          nilai: 41300,
          bawah: 42000,
          atas: 40000,
        },
        {
          horizon_hari: 1,
          tanggal: "2026-12-22",
          nilai: 41200,
          bawah: 40000,
          atas: 42500,
        },
        { horizon_hari: 3, tanggal: "2026-12-24", nilai: -5 },
      ],
      kabupaten_tersedia: ["1174", "1171", "x"],
    });
    assert.deepEqual(k.seriCrawler, [
      { tanggal: "2026-12-21", nilai: 41000, sumber: "SRC-BI" },
    ]);
    assert.deepEqual(
      k.jalurProyeksi.map((t) => [t.tanggal, t.bawah, t.atas]),
      [
        ["2026-12-22", 40000, 42500],
        ["2026-12-23", null, null],
      ],
    );
    // Observasi lapangan sesudah cutoff membuat tanggal data terakhir lebih baru dari cutoff.
    assert.equal(k.tanggalDataTerakhir, "2026-12-22");
    assert.deepEqual(k.kabupatenTersedia, ["1171", "1174"]);
    assert.equal(k.dataBasi, false);
  });

  it("basi bila server menandai, umur > 7 hari, atau ada peringatan DATA_BASI", () => {
    assert.equal(toKonteksProyeksi({ data_basi: true }).dataBasi, true);
    assert.equal(toKonteksProyeksi({ umur_data_hari: 8 }).dataBasi, true);
    assert.equal(toKonteksProyeksi({ umur_data_hari: 7 }).dataBasi, false);
    const k = toKonteksProyeksi({
      peringatan: [
        { kode: "DATA_BASI", pesan: "basi" },
        { kode: "DATA_BASI", pesan: "ganda" },
        { kode: "", pesan: "tanpa kode" },
      ],
    });
    assert.equal(k.dataBasi, true);
    assert.deepEqual(k.peringatan, [{ kode: "DATA_BASI", pesan: "basi" }]);
  });
});

describe("toModelTerpilih dan toKartuKendala", () => {
  it("model tanpa nama dianggap tidak ada; proporsi negatif dijepit", () => {
    assert.equal(toModelTerpilih({}), null);
    const m = toModelTerpilih({
      family: "holt",
      mape_pct: 3,
      proporsi_sumber: { crawler: 1, lapangan: -0.2 },
      kandidat: [{ family: "naive", mape_pct: 4, menang: false }],
    });
    assert.equal(m?.nama, "holt");
    assert.deepEqual(m?.proporsiSumber, { crawler: 1, lapangan: 0 });
    assert.equal(m?.kandidat[0].nama, "naive");
  });

  it("kartu diurut |kontribusi| terbesar, arah ditebak dari tanda bila kosong, skor dijepit 0..1", () => {
    const k = toKartuKendala([
      { kelompok: "tren", judul: "Tren", kontribusi_pct: 0.5, skor: 3 },
      { kelompok: "CUACA", judul: "Hujan", kontribusi_pct: -2, skor: -1 },
      { judul: "Tanpa angka" },
      "bukan objek",
    ]);
    assert.deepEqual(
      k.map((x) => [x.judul, x.kelompok, x.arah, x.skor]),
      [
        ["Hujan", "CUACA", "TURUN", 0],
        ["Tren", "TREN", "NAIK", 1],
        ["Tanpa angka", "LAINNYA", "NETRAL", 0],
      ],
    );
  });
});

describe("pemetaan respons /v1/prediksi*", () => {
  const detail = {
    komoditas_kode: "CBM-KRT",
    komoditas_nama: "Cabai merah keriting",
    kabupaten_kode: "1174",
    kabupaten_nama: "KOTA LHOKSEUMAWE",
    horizon_hari: 14,
    harga_kini: 41000,
    perubahan_pct: 5,
    bawah_pct: -2,
    atas_pct: 12,
    seri: [],
    faktor: [],
    narasi: "x",
    model: { nama: "Holt", versi: "v1", mape: 3, dilatih: "2026-12-21" },
    rekomendasi: [],
    sumber: "SIKLUS_ML",
  } satisfies ProyeksiResponse;

  it("toProyeksiXai membawa wilayah, sumber, dan konteks hanya bila API mengirimnya", () => {
    const lama = toProyeksiXai(detail);
    assert.equal(lama.konteks, undefined);
    assert.equal(lama.kabupatenKode, "1174");
    const baru = toProyeksiXai({
      ...detail,
      cutoff_data: "2026-12-21",
      kabupaten_tersedia: ["1174"],
    });
    assert.equal(baru.konteks?.cutoffData, "2026-12-21");
    assert.equal(baru.sumber, "SIKLUS_ML");
  });

  it("toBarisProyeksi dan toBarisModel menambah field baru tanpa mengubah yang lama", () => {
    const r: RingkasanResponse = {
      komoditas_kode: "CBM-KRT",
      komoditas_nama: "Cabai",
      kabupaten_kode: "1171",
      horizon_hari: 14,
      harga_kini: 1,
      proyeksi: 2,
      perubahan_pct: 1,
      bawah_pct: 0,
      atas_pct: 2,
      model_versi: "v",
      mape: 1,
      sumber: "DEMO",
      cutoff_data: "2026-11-09",
      umur_data_hari: 43,
    };
    const b = toBarisProyeksi(r);
    assert.equal(b.demo, true);
    assert.equal(b.dataBasi, true);
    assert.equal(b.cutoffData, "2026-11-09");

    const m: ModelResponse = {
      id: "41",
      kode: "ML-C20261222T01Z-CBM-KRT",
      komoditas_kode: "CBM-KRT",
      komoditas_nama: "Cabai",
      nama: "Siklus ML · Holt",
      versi: "ml-C20261222T01Z",
      mape: 3.2,
      drift: 0,
      status: "KANDIDAT",
      dilatih_pada: "2026-12-22T01:00:00Z",
      sumber: "MODEL",
      catatan: "",
      baseline_mape: null,
      mape_realisasi: null,
      n_evaluasi: 0,
      asal_model: "SIKLUS_ML",
      label_sumber: "Siklus ML · C20261222T01Z",
      cycle_id: "C20261222T01Z",
      cutoff_data: "2026-12-21",
    };
    const bm = toBarisModel(m);
    // Kandidat siklus B adalah baris registri biasa: tetap bisa dipromosikan.
    assert.equal(bm.terbitan, false);
    assert.equal(bm.asalModel, "SIKLUS_ML");
    assert.equal(bm.cycleId, "C20261222T01Z");
    assert.equal(bm.cutoffData, "2026-12-21");
  });

  it("blok ML lama tanpa konteks tetap terbaca tanpa field konteks", () => {
    const l = toLampiranMl(PREDIKSI_DETAIL_C05);
    assert.equal(l.forecast?.item?.konteks, undefined);
  });
});
