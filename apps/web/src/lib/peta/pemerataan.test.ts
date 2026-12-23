import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { toTambahanEksekutif } from "@/lib/api/eksekutif";
import { toAnalisisPemerataan } from "@/lib/api/pemerataan";
import {
  mockAnalisisPemerataan,
  mockTambahanEksekutif,
} from "@/lib/api/pemerataan-mock";
import { META_PREDIKSI } from "./aceh";
import {
  META_NERACA,
  SKALA_INFLASI,
  SKALA_RISIKO,
  WARNA_TANPA_DATA,
  aliranTersedia,
  detailDaerah,
  formatBps,
  formatPenurunan,
  formatPersenBertanda,
  formatPp,
  formatTonNeraca,
  kelompokKategori,
  markerDaerah,
  markerDariPemerataan,
  peranTetangga,
  tekananTinggi,
  warnaSkala,
} from "./pemerataan";

const ringkasan = toTambahanEksekutif(mockTambahanEksekutif());
const analisis = toAnalisisPemerataan(mockAnalisisPemerataan());

describe("skala warna", () => {
  it("memilih langkah sesuai batas bawah", () => {
    assert.equal(warnaSkala(SKALA_INFLASI, -1), SKALA_INFLASI[0].warna);
    assert.equal(warnaSkala(SKALA_INFLASI, 0), SKALA_INFLASI[1].warna);
    assert.equal(warnaSkala(SKALA_INFLASI, 0.25), SKALA_INFLASI[2].warna);
    assert.equal(warnaSkala(SKALA_INFLASI, 1.4), SKALA_INFLASI[4].warna);
    assert.equal(warnaSkala(SKALA_RISIKO, 75), SKALA_RISIKO[3].warna);
    assert.equal(warnaSkala(SKALA_INFLASI, null), WARNA_TANPA_DATA);
    assert.equal(warnaSkala(SKALA_INFLASI, Number.NaN), WARNA_TANPA_DATA);
  });

  it("menandai tekanan tinggi dari skor risiko atau inflasi m-t-m", () => {
    assert.equal(tekananTinggi({ skorRisiko: 80, inflasiMtmPct: 0.1 }), true);
    assert.equal(tekananTinggi({ skorRisiko: 10, inflasiMtmPct: 1.2 }), true);
    assert.equal(tekananTinggi({ skorRisiko: 40, inflasiMtmPct: null }), false);
  });
});

describe("format", () => {
  it("penurunan bertanda minus, kenaikan bertanda plus", () => {
    assert.equal(formatPp(0.1234), "−0,12 pp");
    assert.equal(formatPp(0.0187, 3), "−0,019 pp");
    assert.equal(formatBps(0.0365), "−0,04 bps");
    assert.equal(formatPenurunan(-0.5, "pp", 1), "+0,5 pp");
    assert.equal(formatPp(0), "0,00 pp");
    assert.equal(formatPersenBertanda(0.88), "+0,88%");
    assert.equal(formatPersenBertanda(-0.18), "−0,18%");
    assert.equal(formatPersenBertanda(null), "–");
    assert.equal(formatTonNeraca(-150), "defisit 150 ton");
    assert.equal(formatTonNeraca(420.5), "surplus 420,5 ton");
    assert.equal(formatTonNeraca(0), "seimbang");
  });

  it("peran tetangga dari status neracanya", () => {
    assert.equal(peranTetangga("SURPLUS").label, "Pemasok potensial");
    assert.equal(peranTetangga("DEFISIT").label, "Sama-sama defisit");
  });
});

describe("detailDaerah", () => {
  it("menggabungkan daerah, tetangga, aliran, paket, dan dampak", () => {
    const d = detailDaerah("1171", ringkasan, analisis);
    assert.ok(d);
    assert.equal(d.daerah.nama, "Kota Banda Aceh");
    assert.ok(d.tetangga.length >= 2);
    assert.ok(
      d.tetangga.some((t) => t.jenis === "LAUT"),
      "Sabang lewat kapal",
    );
    // Tetangga urut bobot terbesar (terdekat) lebih dulu.
    assert.deepEqual(
      d.tetangga.map((t) => t.bobot),
      [...d.tetangga.map((t) => t.bobot)].sort((a, b) => b - a),
    );
    assert.ok(
      d.masuk.length >= 2 && d.masuk.every((a) => a.tujuanKode === "1171"),
    );
    assert.ok(d.keluar.every((a) => a.asalKode === "1171"));
    assert.ok(d.langkah.some((l) => l.jenis === "REDISTRIBUSI"));
    assert.ok((d.penurunanInflasiPp ?? 0) > 0);
  });

  it("tanpa analisis spasial memakai aliran teratas dan aksi prioritas", () => {
    const d = detailDaerah("1171", ringkasan, undefined);
    assert.ok(d);
    assert.deepEqual(d.tetangga, []);
    assert.deepEqual(d.langkah, []);
    assert.ok(d.aksiPrioritas);
    assert.deepEqual(
      aliranTersedia(ringkasan, undefined),
      ringkasan.pemerataanRingkas?.aliranTeratas,
    );
  });

  it("kode tak dikenal menghasilkan null", () => {
    assert.equal(detailDaerah("9999", ringkasan, analisis), null);
  });
});

describe("kelompokKategori & markerDariPemerataan", () => {
  it("membagi 23 kab/kota per kategori spasial", () => {
    const k = kelompokKategori(ringkasan.daerah, analisis);
    const total = Object.values(k).reduce((s, x) => s + x.length, 0);
    assert.equal(total, 23);
    assert.ok(k.EPICENTER.some((w) => w.kode === "1171"));
    assert.ok(k.PENYANGGA_SURPLUS.some((w) => w.kode === "1106"));
    assert.equal(
      Object.values(kelompokKategori(ringkasan.daerah, undefined)).reduce(
        (s, x) => s + x.length,
        0,
      ),
      23,
    );
  });

  it("status pin /peta dari neraca dan tekanan", () => {
    const m = markerDariPemerataan(analisis.wilayah);
    assert.equal(m.length, 23);
    assert.equal(m.find((x) => x.kode === "1171")?.status, "defisit");
    assert.equal(m.find((x) => x.kode === "1106")?.status, "surplus");
    assert.match(
      m.find((x) => x.kode === "1171")?.komoditas ?? "",
      /Cabai merah keriting/,
    );
  });
});

describe("markerDaerah", () => {
  const daerah = ringkasan.daerah ?? [];
  const p = (perubahanPct: number, status: "defisit" | "waspada") => ({
    horizon: 30, tanggal: null, perubahanPct, status, komoditas: "Cabai merah keriting", jumlahKomoditas: 10, dariModel: 2,
  });

  it("warna dan angka mengikuti mode", () => {
    const satu = (mode: "inflasi" | "risiko") =>
      markerDaerah(daerah, mode).find((m) => m.kode === "1171")!.tampilan!;
    const d = daerah.find((x) => x.kode === "1171")!;
    assert.equal(satu("inflasi").nilai, "+1,08%");
    assert.equal(satu("inflasi").warna, warnaSkala(SKALA_INFLASI, d.inflasiMtmPct));
    assert.equal(satu("risiko").nilai, `${d.skorRisiko}/100`);
    assert.equal(satu("risiko").warna, warnaSkala(SKALA_RISIKO, d.skorRisiko));
  });

  it("cincin hanya untuk surplus dan defisit; denyut untuk tekanan tinggi", () => {
    const markers = markerDaerah(daerah, "inflasi");
    assert.equal(markers.length, 23);
    markers.forEach((m, i) => {
      const { statusNeraca } = daerah[i];
      const ada = statusNeraca === "SURPLUS" || statusNeraca === "DEFISIT";
      assert.equal(m.tampilan!.cincin?.warna, ada ? META_NERACA[statusNeraca].warna : undefined);
      assert.equal(!!m.tampilan!.cincin?.putus, statusNeraca === "DEFISIT");
      assert.equal(m.tampilan!.denyut, tekananTinggi(daerah[i]));
    });
    assert.ok(markers.some((m) => m.tampilan!.cincin));
    assert.ok(markers.some((m) => m.tampilan!.denyut));
  });

  it("mode prediksi: warna sama dengan /peta dan tanpa prediksi abu-abu, bukan stabil", () => {
    const markers = markerDaerah(daerah, "prediksi", new Map([["1171", p(23.1, "defisit")]]));
    const ada = markers.find((m) => m.kode === "1171")!;
    assert.equal(ada.status, "defisit");
    assert.equal(ada.tampilan!.warna, META_PREDIKSI.defisit.warna);
    assert.equal(ada.tampilan!.nilai, "+23,1%");
    const kosong = markers.find((m) => m.kode !== "1171")!;
    assert.equal(kosong.status, "tanpa_data");
    assert.equal(kosong.tampilan!.warna, META_PREDIKSI.tanpa_data.warna);
    assert.equal(kosong.tampilan!.nilai, "–");
  });
});
