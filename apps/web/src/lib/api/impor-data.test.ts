import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { MODE_MOCK } from "./client";
import {
  JENIS_IMPOR,
  SPESIFIKASI_IMPOR,
  angkaImpor,
  imporData,
  ringkasanImpor,
  toHasilValidasi,
  toRingkasanImpor,
  validasiImpor,
} from "./impor-data";

describe("spesifikasi impor sesuai kontrak", () => {
  it("lima jenis berurutan dengan tabel dan sumber yang boleh", () => {
    assert.deepEqual(JENIS_IMPOR, [
      "inflasi",
      "andil",
      "neraca-pangan",
      "neraca-wilayah",
      "ruang-fiskal",
    ]);
    const ringkas = Object.fromEntries(
      JENIS_IMPOR.map((j) => [
        j,
        [SPESIFIKASI_IMPOR[j].tabel, [...SPESIFIKASI_IMPOR[j].sumber]],
      ]),
    );
    assert.deepEqual(ringkas, {
      inflasi: ["inflasi_bulanan", ["BPS", "BI"]],
      andil: ["andil_inflasi", ["BPS", "BI"]],
      "neraca-pangan": ["neraca_pangan", ["BAPANAS", "DINAS", "BPS"]],
      "neraca-wilayah": ["neraca_wilayah", ["BAPANAS", "DINAS", "BPS"]],
      "ruang-fiskal": ["ruang_fiskal", ["DJPB", "BPKA"]],
    });
  });

  it("kolom wajib dan opsional per jenis", () => {
    assert.deepEqual(SPESIFIKASI_IMPOR["neraca-pangan"].opsional, ["stok_ton"]);
    assert.deepEqual(SPESIFIKASI_IMPOR["neraca-wilayah"].opsional, [
      "delta_harga_pct",
    ]);
    assert.deepEqual(SPESIFIKASI_IMPOR["ruang-fiskal"].opsional, ["kode"]);
    assert.deepEqual(SPESIFIKASI_IMPOR["ruang-fiskal"].wajib, [
      "tahun",
      "instrumen",
      "pagu",
      "realisasi",
      "per_tanggal",
    ]);
    assert.deepEqual(SPESIFIKASI_IMPOR.andil.wajib, [
      "wilayah_kode",
      "periode",
      "komoditas_kode",
      "andil",
      "inflasi_pct",
    ]);
  });
});

describe("pemetaan respons", () => {
  it("validasi: daftar kosong bila tidak dikirim; valid hanya bila tanpa galat", () => {
    assert.deepEqual(toHasilValidasi("inflasi", null), {
      jenis: "inflasi",
      jumlah_baris: 0,
      valid: false,
      galat: [],
      pratinjau: [],
      akan_ditambah: 0,
      akan_diperbarui: 0,
    });
    const r = toHasilValidasi("andil", {
      jumlah_baris: 3,
      valid: true,
      galat: [{ baris: 2, kolom: null, pesan: "kunci ganda" }],
      pratinjau: [{ andil: 0.1 }],
    });
    assert.equal(r.valid, false);
    assert.deepEqual(r.galat, [
      { baris: 2, kolom: null, pesan: "kunci ganda" },
    ]);
  });

  it("ringkasan selalu lima jenis berurutan, nilai hilang menjadi nol/null", () => {
    const r = toRingkasanImpor([
      {
        jenis: "ruang-fiskal",
        jumlah_baris: 4,
        jumlah_demo: 0,
        periode_terbaru: "2026-12-15",
        diimpor_terakhir: null,
        sumber: ["DJPB"],
      },
      { jenis: "tak-dikenal", jumlah_baris: 9 },
    ]);
    assert.deepEqual(
      r.map((x) => x.jenis),
      [...JENIS_IMPOR],
    );
    assert.deepEqual(r[4], {
      jenis: "ruang-fiskal",
      jumlah_baris: 4,
      jumlah_demo: 0,
      periode_terbaru: "2026-12-15",
      diimpor_terakhir: null,
      sumber: ["DJPB"],
    });
    assert.deepEqual(r[0], {
      jenis: "inflasi",
      jumlah_baris: 0,
      jumlah_demo: 0,
      periode_terbaru: null,
      diimpor_terakhir: null,
      sumber: [],
    });
    assert.equal(toRingkasanImpor(null).length, 5);
  });

  it("angka impor: titik atau koma desimal, tanpa pemisah ribuan", () => {
    assert.equal(angkaImpor("12.5"), 12.5);
    assert.equal(angkaImpor("12,5"), 12.5);
    assert.equal(angkaImpor("-0,31"), -0.31);
    assert.equal(angkaImpor("1.250.000"), null);
    assert.equal(angkaImpor("1,250.5"), null);
    assert.equal(angkaImpor("abc"), null);
  });
});

describe("mode mock (tanpa backend)", () => {
  const baris = (periode: string, mtm = "0,31") => ({
    wilayah_kode: "11",
    periode,
    ihk: "108,52",
    inflasi_mtm: mtm,
    inflasi_yoy: "2,14",
    inflasi_ytd: "1,97",
  });

  it("validasi → impor → ringkasan; impor ulang kunci yang sama dihitung sebagai pembaruan", async () => {
    assert.equal(MODE_MOCK, true);
    const salah = await validasiImpor("inflasi", {
      sumber: "BPS",
      nama_berkas: "salah.csv",
      baris: [baris("2026-11", "naik"), baris("2026-11")],
    });
    assert.equal(salah.valid, false);
    assert.deepEqual(salah.galat, [
      { baris: 2, kolom: "inflasi_mtm", pesan: "bukan angka" },
      { baris: 3, kolom: null, pesan: "kunci ganda di dalam berkas" },
    ]);

    const permintaan = {
      sumber: "BPS" as const,
      nama_berkas: "ok.csv",
      baris: [baris("2026-10"), baris("2026-11-01")],
    };
    const cek = await validasiImpor("inflasi", permintaan);
    assert.equal(cek.valid, true);
    assert.equal(cek.akan_ditambah, 2);
    assert.equal(cek.pratinjau[1].periode, "2026-11-01");
    assert.equal(cek.pratinjau[0].inflasi_mtm, 0.31);

    const hasil = await imporData("inflasi", permintaan, "kunci-uji");
    assert.deepEqual(hasil, {
      jenis: "inflasi",
      jumlah_baris: 2,
      ditambah: 2,
      diperbarui: 0,
    });

    const status = (await ringkasanImpor())[0];
    assert.equal(status.jumlah_baris, 2);
    assert.equal(status.periode_terbaru, "2026-11-01");
    assert.deepEqual(status.sumber, ["BPS"]);

    const ulang = await validasiImpor("inflasi", {
      ...permintaan,
      baris: [baris("2026-11")],
    });
    assert.equal(ulang.akan_diperbarui, 1);
    assert.equal(ulang.akan_ditambah, 0);
  });
});
