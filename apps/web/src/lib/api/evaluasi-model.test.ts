import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  cariUkuran,
  kesimpulan,
  putusan,
  type BarisUkuran,
} from "./evaluasi-model";

const angka = (mape: number) => ({
  mape,
  mae_rp: null,
  rmse_rp: null,
  bias_pct: 0,
  cakupan_80_pct: 80,
  lebar_rentang_pct: 10,
  pinball_p10_pct: 1,
  pinball_p90_pct: 1,
});
const baris = (
  model: number,
  acuan: number,
  selisih: [number, number] | null,
): BarisUkuran => ({
  lingkup_hari: "SEMUA",
  horizon_hari: 0,
  n_titik: 100,
  n_minggu: 30,
  ukuran: {
    model: angka(model),
    harga_terakhir: angka(acuan),
    rasio: model / acuan,
    dasar_rasio: "MAPE",
    ik95: selisih && { mape: [4, 6], selisih_mape: selisih },
    ik95_alasan: selisih ? null : "hanya 3 minggu",
  },
});

describe("kesimpulan evaluasi", () => {
  it("menyebut lebih baik atau lebih buruk hanya bila interval selisih tidak memuat 0", () => {
    assert.equal(
      kesimpulan(baris(4.9, 5.3, [-0.6, -0.1])),
      "Prediksi rata-rata meleset 4,9%; lebih baik daripada harga terakhir (5,3%).",
    );
    assert.equal(
      kesimpulan(baris(5.52, 5.34, [0.12, 0.25])),
      "Prediksi rata-rata meleset 5,5%; lebih buruk daripada harga terakhir (5,3%).",
    );
    assert.equal(
      kesimpulan(baris(5.1, 5.3, [-0.5, 0.1])),
      "Prediksi rata-rata meleset 5,1%; belum terbukti berbeda dari harga terakhir (5,3%).",
    );
  });

  it("interval yang menyentuh 0 atau belum bisa dihitung tidak membuktikan apa pun", () => {
    assert.equal(putusan(baris(5, 6, [-1, 0])), "belum-terbukti");
    assert.equal(putusan(baris(6, 5, [0, 1])), "belum-terbukti");
    assert.equal(putusan(baris(1, 9, null)), "belum-terbukti");
  });

  it("menambah desimal bila dua angka berbeda tampak sama setelah dibulatkan", () => {
    assert.match(kesimpulan(baris(5.34, 5.31, [0.01, 0.05])), /5,34%.*5,31%/);
  });

  it("mencari baris menurut jarak dan lingkup hari", () => {
    const b = baris(5, 6, null);
    assert.equal(cariUkuran([b], 0), b);
    assert.equal(cariUkuran([b], 0, "HARI_BESAR"), undefined);
    assert.equal(cariUkuran([b], 7), undefined);
  });
});
