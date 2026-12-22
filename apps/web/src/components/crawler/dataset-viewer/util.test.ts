import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  paramPratinjau,
  pathPratinjau,
  type GrupDatasetCrawler,
  type RunDatasetCrawler,
} from "@/lib/api/crawler-dataset";
import {
  formatUkuranByte,
  formatWaktuWib,
  kolomEkspor,
  namaBerkas,
  pendekSha,
  pilihGrup,
  runBerdata,
  statusRun,
  teksSel,
  urutkanBaris,
} from "./util";

const run = (sisip: Partial<RunDatasetCrawler>): RunDatasetCrawler => ({
  run_id: "r",
  sumber: "PIHPS",
  dataset: "harga",
  status: "FRESH",
  status_label: "FRESH",
  pemicu: "JADWAL",
  mulai: "2026-12-22T00:00:00Z",
  selesai: "2026-12-22T00:01:00Z",
  selesai_wib: null,
  crawl_date: "2026-12-22",
  last_available_date: "2026-12-21",
  jumlah_baru: 10,
  jumlah_diteruskan: 0,
  payload_sha256: "",
  pesan: "",
  arsip_tersedia: true,
  lokasi_arsip: null,
  ...sisip,
});

const grup = (
  sumber: string,
  dataset: string,
  selesai: string,
): GrupDatasetCrawler => ({
  sumber,
  dataset,
  jumlah_run: 1,
  run_terbaru: run({
    sumber,
    dataset,
    selesai,
    run_id: `${sumber}:${dataset}`,
  }),
});

describe("dataset viewer: fungsi murni", () => {
  it("memformat ukuran, waktu WIB, SHA, dan status run", () => {
    assert.equal(formatUkuranByte(512), "512 byte");
    assert.equal(formatUkuranByte(48_213), "47,1 KiB");
    assert.equal(formatUkuranByte(3 * 1024 * 1024 + 200_000), "3,2 MiB");
    assert.equal(formatUkuranByte(null), "—");
    assert.match(
      formatWaktuWib("2026-12-22T00:00:30Z"),
      /^22 Des 2026.*07[.:]00 WIB$/,
    );
    assert.equal(formatWaktuWib("bukan tanggal"), "—");
    assert.equal(pendekSha("9f2c6a41d0b8e7f35a1c"), "9f2c6a41d0b8…");
    assert.equal(pendekSha(" "), "—");
    assert.deepEqual(statusRun("STALE_CARRIED_FORWARD"), {
      tone: "waspada",
      label: "BASI",
    });
    assert.equal(statusRun("SKIPPED_DUPLICATE").label, "SKIPPED_DUPLICATE");
    assert.equal(statusRun("FRESH").tone, "normal");
    assert.equal(teksSel(null), "—");
    assert.equal(teksSel(false), "false");
    assert.equal(teksSel(0.1 + 0.2), "0.3");
  });

  it("mengurutkan halaman dengan angka sebagai angka dan nilai kosong di akhir", () => {
    const rows = [{ v: 10 }, { v: null }, { v: 9 }, { v: 100 }];
    assert.deepEqual(
      urutkanBaris(rows, "v", "naik").map((r) => r.v),
      [9, 10, 100, null],
    );
    assert.deepEqual(
      urutkanBaris(rows, "v", "turun").map((r) => r.v),
      [100, 10, 9, null],
    );
    const teks = [{ k: "1172" }, { k: "1101" }, { k: "Banda" }];
    assert.deepEqual(
      urutkanBaris(teks, "k", "naik").map((r) => r.k),
      ["1101", "1172", "Banda"],
    );
    assert.equal(urutkanBaris(rows, null, "naik"), rows);
  });

  it("menyusun query pratinjau tanpa isian kosong dan path run yang aman", () => {
    const p = paramPratinjau(
      { q: " beras ", kabupaten: "", periode_dari: "2026-12-01" },
      2,
      999,
    );
    assert.equal(
      p.toString(),
      "page=2&limit=200&q=beras&periode_dari=2026-12-01",
    );
    assert.equal(
      pathPratinjau("2026-12-22T07:LAPANGAN:entri_harga:JADWAL"),
      "/v1/crawler/datasets/2026-12-22T07%3ALAPANGAN%3Aentri_harga%3AJADWAL/preview",
    );
    assert.equal(pathPratinjau("../x"), "/v1/crawler/datasets/..%2Fx/preview");
  });

  it("kolom ekspor mengikuti kolom berkas dan nama berkas aman", () => {
    const kolom = kolomEkspor([
      { nama: "nilai", tipe: "angka" },
      { nama: "is_carried_forward", tipe: "boolean" },
      { nama: "kabupaten_kode", tipe: "teks" },
    ]);
    const baris = {
      nilai: 12_500,
      is_carried_forward: true,
      kabupaten_kode: null,
    };
    assert.deepEqual(
      kolom.map((k) => [k.header, k.value(baris)]),
      [
        ["nilai", 12_500],
        ["is_carried_forward", "true"],
        ["kabupaten_kode", ""],
      ],
    );
    assert.equal(
      namaBerkas(
        "dataset",
        "LAPANGAN",
        "entri_harga",
        "2026-12-22T07:LAPANGAN:../x",
      ),
      "dataset-LAPANGAN-entri_harga-2026-12-22T07_LAPANGAN_x",
    );
    assert.equal(namaBerkas("///"), "dataset");
  });

  it("memilih grup sasaran, atau dataset dengan run terbaru", () => {
    const g = [
      grup("BMKG", "cuaca", "2026-12-20T00:00:00Z"),
      grup("PIHPS", "harga", "2026-12-22T00:00:00Z"),
    ];
    assert.equal(
      pilihGrup(g, { sumber: "BMKG", dataset: "cuaca" })?.sumber,
      "BMKG",
    );
    assert.equal(pilihGrup(g, { sumber: "BMKG" })?.dataset, "cuaca");
    assert.equal(pilihGrup(g, {})?.sumber, "PIHPS");
    assert.equal(pilihGrup(g, { sumber: "TIDAK_ADA" })?.sumber, "PIHPS");
    assert.equal(pilihGrup([], {}), null);
  });

  it("run berdata hanya run selesai yang menyimpan baris", () => {
    const berjalan = run({ run_id: "a", selesai: null });
    const duplikat = run({
      run_id: "b",
      status: "SKIPPED_DUPLICATE",
      jumlah_baru: 0,
    });
    const segar = run({ run_id: "c" });
    const basi = run({
      run_id: "d",
      status: "STALE_CARRIED_FORWARD",
      jumlah_baru: 3,
    });
    assert.equal(runBerdata(berjalan, segar)?.run_id, "c");
    assert.equal(runBerdata(duplikat, null, basi)?.run_id, "d");
    assert.equal(runBerdata(duplikat, undefined), null);
    assert.equal(runBerdata(run({ status: "ERROR" })), null);
  });
});
