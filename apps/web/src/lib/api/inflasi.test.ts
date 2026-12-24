import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  barisTahun,
  daftarTahun,
  type DataInflasi,
  type PrediksiInflasi,
  type WilayahInflasi,
} from "./inflasi";

const w: WilayahInflasi = {
  kode: "1171",
  nama: "Kota Banda Aceh",
  bulanan: [
    {
      periode: "2025-12-01",
      mtm: 3.08,
      ihk: 112.9,
      ytd: { nilai: 6.1, metode: "RESMI" },
      yoy: null,
    },
    {
      periode: "2026-11-01",
      mtm: -0.3,
      ihk: 114.55,
      ytd: { nilai: 1.46, metode: "RASIO_IHK" },
      yoy: { nilai: 4.58, metode: "RASIO_IHK" },
    },
  ],
  tahunan: [
    { tahun: 2025, nilai: 6.1, metode: "RESMI", selesai: true },
    { tahun: 2026, nilai: 1.46, metode: "RASIO_IHK", selesai: false },
  ],
};
const p = {
  wilayah_kode: "1171",
  periode: "2026-12-01",
  mtm: 0.41,
  mtm_bawah: -0.36,
  mtm_atas: 1.18,
  yoy: 1.88,
  ytd: 1.88,
} as PrediksiInflasi;

describe("tabel inflasi per tahun", () => {
  it("membedakan angka resmi, hitungan, dan prediksi; bulan tanpa data tetap kosong", () => {
    const b = barisTahun(w, 2026, "yoy", [p]);
    assert.equal(b.bulan[0], null);
    assert.deepEqual(b.bulan[10], {
      nilai: 4.58,
      jenis: "HITUNG",
      metode: "RASIO_IHK",
    });
    assert.deepEqual(b.bulan[11], { nilai: 1.88, jenis: "PREDIKSI" });
    assert.equal(b.tahunan?.selesai, false);

    const m = barisTahun(w, 2026, "mtm", [p]);
    assert.equal(m.bulan[10]?.jenis, "RESMI");
    assert.deepEqual(m.bulan[11]?.rentang, [-0.36, 1.18]);
    // Indeks tidak diprediksi, dan prediksi wilayah lain tidak ikut.
    assert.equal(barisTahun(w, 2026, "ihk", [p]).bulan[11], null);
    assert.equal(
      barisTahun(w, 2026, "mtm", [{ ...p, wilayah_kode: "1174" }]).bulan[11],
      null,
    );
  });

  it("begitu BPS merilis, angka resmi menggantikan prediksi bulan itu", () => {
    const rilis = {
      ...w,
      bulanan: [
        ...w.bulanan,
        { periode: "2026-12-01", mtm: 0.5, ihk: null, ytd: null, yoy: null },
      ],
    };
    assert.deepEqual(barisTahun(rilis, 2026, "mtm", [p]).bulan[11], {
      nilai: 0.5,
      jenis: "RESMI",
    });
  });

  it("tahun terbaru dulu, termasuk tahun yang baru berisi prediksi", () => {
    const d = {
      wilayah: [w],
      prediksi: [{ ...p, periode: "2027-01-01" }],
    } as unknown as DataInflasi;
    assert.deepEqual(daftarTahun(d), [2027, 2026, 2025]);
  });
});
