import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { toNeraca, type NeracaResponse } from "@/lib/api/spasial";
import type { MarkerWilayah } from "./aceh";
import { keteranganPerkiraan, markerNeracaTon } from "./neraca-perkiraan";

const baris = (kabupaten_kode: string, ton: number, sumber = "PERKIRAAN"): NeracaResponse => ({
  komoditas_kode: "BRS-MED",
  komoditas_nama: "Beras medium",
  kabupaten_kode,
  wilayah: "KOTA BANDA ACEH",
  periode: "2023-01-01",
  surplus_defisit_ton: ton,
  delta_harga_pct: null,
  sumber,
  ...(sumber === "PERKIRAAN"
    ? { produksi_ton: 2.4, konsumsi_ton: 1246.2, tahun_produksi: 2023, tahun_konsumsi: 2026 }
    : {}),
});
const marker = (kode: string): MarkerWilayah => ({
  kode, nama: `Wilayah ${kode}`, lat: 5, lng: 95, delta: 0, komoditas: "", status: "tanpa_data", punyaPasar: false,
});

describe("neraca perkiraan", () => {
  it("penanda memakai ton bertanda; daerah tanpa angka tidak dianggap seimbang", () => {
    const m = markerNeracaTon(
      [marker("1171"), marker("1109"), marker("1101"), marker("1199")],
      [baris("1171", -1243.8), baris("1109", 7290.9), baris("1101", 0)].map(toNeraca),
    );
    assert.deepEqual(
      m.map((x) => [x.status, x.tampilan?.label, x.tampilan?.nilai]),
      [
        ["defisit", "Defisit", "−1.243,8 ton"],
        ["surplus", "Surplus", "+7.290,9 ton"],
        ["normal", "Seimbang", "0,0 ton"],
        ["tanpa_data", "Belum ada data", "–"],
      ],
    );
    assert.equal(m[0].tampilan?.aria, "Wilayah 1171: defisit −1.243,8 ton beras medium");
  });

  it("keterangan hanya muncul untuk perkiraan dan menyebut tahun datanya", () => {
    assert.match(keteranganPerkiraan([toNeraca(baris("1171", -1))]) ?? "", /bukan neraca resmi.*BPS 2023.*2026/);
    assert.equal(keteranganPerkiraan([toNeraca(baris("1171", -1, "BPS"))]), null);
    assert.equal(keteranganPerkiraan(undefined), null);
  });
});
