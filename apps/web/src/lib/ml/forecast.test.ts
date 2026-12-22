import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { toLampiranMl } from "@/lib/api/ml";
import {
  PREDIKSI_DETAIL_C05,
  PREDIKSI_RINGKAS_C05,
} from "@/lib/api/__fixtures__/ml/nyata";
import {
  akhiranSatuan,
  barisDariForecast,
  hariIniWib,
  perubahanPersen,
  seriGrafikGabungan,
  ringkasForecastPerWilayah,
  seriGrafikForecast,
} from "./forecast";

const detail = toLampiranMl(PREDIKSI_DETAIL_C05).forecast!.item!;
const ringkas = toLampiranMl(PREDIKSI_RINGKAS_C05).forecastRingkas!;

describe("seriGrafikForecast", () => {
  it("riwayat asli, jangkar harga terakhir, lalu P50 dan pita P10–P90 tiap horizon", () => {
    const seri = seriGrafikForecast(detail);
    const ts = seri.map((s) => s.ts);
    assert.deepEqual(
      ts,
      [...ts].sort((a, b) => a - b),
    );
    const jangkar = seri.find((s) => s.tanggal === detail.tanggalTerakhir)!;
    assert.equal(jangkar.aktual, detail.hargaTerakhir);
    assert.deepEqual(jangkar.rentang, [
      detail.hargaTerakhir,
      detail.hargaTerakhir,
    ]);
    const proyeksi = seri.filter((s) => s.aktual === undefined);
    assert.equal(proyeksi.length, 3);
    for (const [i, t] of detail.kurva.entries()) {
      assert.equal(proyeksi[i].p50, t.p50);
      assert.deepEqual(proyeksi[i].rentang, [t.p10, t.p90]);
    }
  });

  it("titik tanpa P50 tidak digambar dan pita tanpa P10/P90 dikosongkan", () => {
    const seri = seriGrafikForecast({
      riwayat: [{ tanggal: "2026-11-22", nilai: null }],
      hargaTerakhir: null,
      tanggalTerakhir: null,
      kurva: [
        {
          horizon: 7,
          tanggal: "2026-12-01",
          p10: null,
          p50: 10,
          p90: 12,
          perubahanP50Pct: null,
        },
        {
          horizon: 14,
          tanggal: "2026-12-08",
          p10: 9,
          p50: null,
          p90: 11,
          perubahanP50Pct: null,
        },
      ],
    });
    assert.equal(seri.length, 1);
    assert.equal(seri[0].rentang, undefined);
  });
});

describe("olahan forecast", () => {
  it("ringkasan per wilayah memakai kesegaran harga terakhir dan menandai persistensi", () => {
    const rows = ringkasForecastPerWilayah(ringkas.items, "2026-11-24");
    assert.equal(rows.length, 1);
    const r = rows[0];
    assert.equal(r.kabupatenKode, "1171");
    assert.equal(r.jumlahKomoditas, ringkas.items.length);
    assert.equal(r.tanggalTerakhir, "2026-11-23");
    assert.equal(r.umurHari, 1);
    assert.equal(
      r.jumlahPersistensi,
      ringkas.items.filter((f) => f.model.adalahBaseline).length,
    );
  });

  it("baris tabel lama dari forecast H+14", () => {
    const b = barisDariForecast(detail);
    const t14 = detail.kurva.find((t) => t.horizon === 14)!;
    assert.equal(b.id, "CBM-KRT");
    assert.equal(b.proyeksi, Math.round(t14.p50!));
    assert.equal(b.pct, t14.perubahanP50Pct);
    assert.equal(b.demo, false);
  });

  it("harga terakhir yang tidak tercatat tetap null, tidak menjadi 0", () => {
    const b = barisDariForecast({
      ...detail,
      hargaTerakhir: null,
      kurva: detail.kurva.map((t) => ({ ...t, perubahanP50Pct: null })),
      metrik: { ...detail.metrik, mape: null },
    });
    assert.deepEqual(
      [b.kini, b.pct, b.lo, b.hi, b.mape],
      [null, null, null, null, null],
    );
    assert.ok(b.proyeksi! > 0);
  });

  it("perubahanPersen satu desimal; null tanpa pembanding", () => {
    assert.equal(perubahanPersen(105_260, 100_000), 5.3);
    assert.equal(perubahanPersen(null, 100_000), null);
    assert.equal(perubahanPersen(100_000, 0), null);
  });

  it("satuan dan hari WIB", () => {
    assert.equal(akhiranSatuan("Rp/kg"), "/kg");
    assert.equal(akhiranSatuan("persen"), " persen");
    assert.equal(hariIniWib(new Date("2026-11-24T17:30:00Z")), "2026-11-25");
  });
});

describe("seriGrafikGabungan", () => {
  it("merata-rata crawler per hari, menaruh lapangan, jangkar cutoff, dan proyeksi sesudah cutoff", () => {
    const seri = seriGrafikGabungan({
      aktual: [{ tanggal: "2026-12-18", nilai: 39000 }],
      crawler: [
        { tanggal: "2026-12-20", nilai: 40000, sumber: "PIHPS" },
        { tanggal: "2026-12-20", nilai: 41000, sumber: "SRC-BI" },
        { tanggal: "2026-12-21", nilai: 0, sumber: "PIHPS" },
      ],
      lapangan: [{ tanggal: "2026-12-19", nilai: 40200, n: 3 }],
      proyeksi: [
        { tanggal: "2026-12-21", nilai: 99999, bawah: null, atas: null },
        { tanggal: "2026-12-22", nilai: 41100, bawah: 40000, atas: 42000 },
        { tanggal: "2026-12-23", nilai: 41200, bawah: 43000, atas: 40000 },
      ],
      jangkar: { tanggal: "2026-12-21", nilai: 41000 },
    });
    assert.deepEqual(
      seri.map(({ ts: _, ...t }) => t),
      [
        { tanggal: "2026-12-19", lapangan: 40200, lapanganN: 3 },
        { tanggal: "2026-12-20", crawler: 40500 },
        { tanggal: "2026-12-21", proyeksi: 41000, rentang: [41000, 41000] },
        { tanggal: "2026-12-22", proyeksi: 41100, rentang: [40000, 42000] },
        { tanggal: "2026-12-23", proyeksi: 41200 },
      ],
    );
  });

  it("riwayat lama dipakai bila tidak ada seri crawler maupun lapangan", () => {
    const seri = seriGrafikGabungan({
      aktual: [
        { tanggal: "2026-12-18", nilai: 39000 },
        { tanggal: "2026-12-19", nilai: null },
      ],
    });
    assert.deepEqual(
      seri.map((t) => [t.tanggal, t.aktual]),
      [["2026-12-18", 39000]],
    );
  });
});
