import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  toRingkasanEksekutif,
  toTambahanEksekutif,
  type RingkasanEksekutifResponse,
} from "./eksekutif";
import { toRingkasanEksekutifProd } from "./ml-prod";
import {
  toAnalisisPemerataan,
  toPemerataanQuery,
  toSimulasiBody,
  type PemerataanResponse,
} from "./pemerataan";
import {
  mockAnalisisPemerataan,
  mockTambahanEksekutif,
} from "./pemerataan-mock";

const dasar: RingkasanEksekutifResponse = {
  demo: false,
  inflasi: null,
  neraca: null,
  fiskal: null,
  ews: {},
  intervensi: {},
  siklus_dominan: "normal",
};

describe("toAnalisisPemerataan", () => {
  it("memetakan kontrak lengkap ke model UI", () => {
    const a = toAnalisisPemerataan(mockAnalisisPemerataan());
    assert.equal(a.wilayah.length, 23);
    assert.ok(
      a.wilayah.every((w) => w.tetangga.length > 0),
      "tiap kab/kota punya ≥1 tetangga",
    );
    const simeulue = a.wilayah.find((w) => w.kode === "1101");
    assert.ok(simeulue?.tetangga.every((t) => t.jenis === "LAUT"));
    assert.ok(a.aliran.length > 0);
    assert.ok(a.aliran.every((x) => x.koordinat.length >= 2));
    assert.equal(a.moranGlobal?.nilai, 0.31);
    assert.deepEqual(
      a.paket.map((p) => p.prioritas),
      [...a.paket.map((p) => p.prioritas)].sort((x, y) => x - y),
    );
    assert.ok(a.metode.some((m) => m.kunci === "elastisitas"));
    assert.equal(a.skenario, undefined, "GET tidak membawa skenario");
  });

  it("toleran terhadap enum tak dikenal, field hilang, dan koordinat rusak", () => {
    const r = {
      periode: "2026-12-01",
      dibuat_pada: "2026-12-22T00:00:00Z",
      metode: {
        tekanan: "proksi",
        elastisitas: -0.6,
        kosong: "",
        obj: { a: 1 },
      },
      moran_global: null,
      wilayah: [
        {
          kode: "1171",
          nama: "Kota Banda Aceh",
          lat: 5.55,
          lng: 95.32,
          tekanan_pct: 1.1,
          inflasi_mtm_pct: null,
          z: 1,
          lag_z: 1,
          moran_i_lokal: 1,
          kategori: "ANEH",
          skor_rambatan: 0.4,
          status_neraca: "LEBIH",
          surplus_defisit_ton: -150,
          tetangga: [
            {
              kode: "1108",
              nama: "",
              jenis: "UDARA",
              jam_tempuh: 0.5,
              bobot: 1,
              status_neraca: "SURPLUS",
            },
          ],
        },
      ],
      aliran: [
        {
          asal_kode: "1108",
          asal_nama: "Kab. Aceh Besar",
          tujuan_kode: "1171",
          tujuan_nama: "Kota Banda Aceh",
          komoditas_kode: "BRS-MED",
          komoditas_nama: "Beras medium",
          volume_ton: 10,
          jarak_km: Number.NaN,
          jam_tempuh: 0.6,
          biaya_rp: 100,
          moda: "TELEPORTASI",
          koordinat: [
            [95.6, 5.3],
            [999, 5],
            ["x", 1],
            [95.32, 5.55],
          ],
        },
      ],
      paket: [
        {
          kabupaten_kode: "1171",
          kabupaten_nama: "Kota Banda Aceh",
          komoditas_kode: "BRS-MED",
          komoditas_nama: "Beras medium",
          prioritas: 1,
          langkah: [{ jenis: "SULAP", judul: "x", rincian: "y" }],
        },
      ],
    } as unknown as PemerataanResponse;
    const a = toAnalisisPemerataan(r);
    assert.equal(a.wilayah[0].kategori, "NETRAL");
    assert.equal(a.wilayah[0].statusNeraca, "SEIMBANG");
    assert.equal(a.wilayah[0].inflasiMtmPct, null);
    assert.deepEqual(a.wilayah[0].penyebab, []);
    assert.equal(a.wilayah[0].tetangga[0].jenis, "DARAT");
    assert.equal(a.wilayah[0].tetangga[0].nama, "1108");
    assert.equal(a.aliran[0].moda, "DARAT");
    assert.equal(a.aliran[0].jarakKm, 0);
    assert.deepEqual(a.aliran[0].koordinat, [
      [95.6, 5.3],
      [95.32, 5.55],
    ]);
    assert.equal(a.paket[0].langkah[0].jenis, "MITIGASI");
    assert.equal(a.paket[0].langkah[0].volumeTon, null);
    assert.deepEqual(a.paket[0].estimasi, {
      penurunanHargaPct: 0,
      penurunanInflasiKabPp: 0,
    });
    assert.deepEqual(a.dampak, {
      perKabupaten: [],
      provinsiPp: 0,
      nasionalBps: 0,
      catatan: "",
    });
    assert.equal(a.moranGlobal, null);
    assert.deepEqual(
      a.metode.map((m) => m.kunci),
      ["tekanan", "elastisitas", "obj"],
    );
  });

  it("memetakan skenario hasil simulasi", () => {
    const a = toAnalisisPemerataan(
      mockAnalisisPemerataan(
        { efektivitas: 0.5, gangguan_tambahan: ["1113"], maks_jam_tempuh: 10 },
        true,
      ),
    );
    assert.deepEqual(a.skenario, {
      efektivitas: 0.5,
      maksJamTempuh: 10,
      penyesuaian: [],
      gangguanTambahan: ["1113"],
    });
    assert.ok(a.aliran.every((x) => x.jamTempuh <= 10));
  });
});

describe("toPemerataanQuery & toSimulasiBody", () => {
  it("membuang parameter kueri yang tidak sah", () => {
    assert.equal(toPemerataanQuery(), "");
    assert.equal(
      toPemerataanQuery("CBM-KRT", "2026-12-01"),
      "?komoditas=CBM-KRT&periode=2026-12-01",
    );
    assert.equal(toPemerataanQuery("cbm'; drop", "kemarin"), "");
  });

  it("membangun body simulasi sesuai kontrak dan batasnya", () => {
    assert.deepEqual(toSimulasiBody({}), {});
    assert.deepEqual(
      toSimulasiBody({
        komoditasKode: "CBM-KRT",
        efektivitas: 0.8,
        maksJamTempuh: 12,
        penyesuaian: [
          { kabupatenKode: "1106", ton: -50 },
          { kabupatenKode: "", ton: 10 },
          { kabupatenKode: "1109", ton: 0 },
          { kabupatenKode: "1110", ton: Number.NaN },
        ],
        gangguanTambahan: ["1113", "1113", "<x>"],
      }),
      {
        komoditas_kode: "CBM-KRT",
        efektivitas: 0.8,
        maks_jam_tempuh: 12,
        penyesuaian: [{ kabupaten_kode: "1106", ton: -50 }],
        gangguan_tambahan: ["1113"],
      },
    );
    assert.deepEqual(toSimulasiBody({ efektivitas: 1.7, maksJamTempuh: 999 }), {
      efektivitas: 1,
    });
  });
});

describe("Ringkasan dewan pengarah di /v1/dashboard/eksekutif", () => {
  it("API lama tanpa field baru tidak memunculkan kuncinya", () => {
    const r = toRingkasanEksekutif(dasar);
    assert.equal("daerah" in r, false);
    assert.equal("prioritas" in r, false);
    assert.equal("dampakAgregat" in r, false);
    assert.equal("pemerataanRingkas" in r, false);
  });

  it("memetakan prioritas, 23 daerah, dampak agregat, dan aliran teratas", () => {
    const t = toTambahanEksekutif(mockTambahanEksekutif());
    assert.equal(t.daerah?.length, 23);
    assert.ok(t.daerah?.every((d) => d.skorRisiko >= 0 && d.skorRisiko <= 100));
    assert.ok(t.daerah?.some((d) => d.metode === "BPS_RESMI"));
    assert.deepEqual(
      t.prioritas?.map((p) => p.prioritas),
      [1, 2, 3, 4, 5, 6],
    );
    assert.equal(t.prioritas?.[0].kabupatenKode, "1171");
    assert.ok((t.dampakAgregat?.penurunanInflasiProvinsiPp ?? 0) > 0);
    assert.ok((t.dampakAgregat?.andilNasionalBps ?? 0) > 0);
    assert.ok((t.dampakAgregat?.asumsi.length ?? 0) > 0);
    assert.equal(t.pemerataanRingkas?.aliranTeratas.length, 5);
  });

  it("metode tak dikenal tidak pernah tampil sebagai inflasi resmi BPS; skor dijepit 0..100", () => {
    const t = toTambahanEksekutif({
      daerah: [
        {
          kabupaten_kode: "1171",
          kabupaten_nama: "Kota Banda Aceh",
          lat: 5.55,
          lng: 95.32,
          inflasi_mtm_pct: 1.1,
          status_neraca: "DEFISIT",
          surplus_defisit_ton: -10,
          skor_risiko: 140,
          kategori_spasial: "EPICENTER",
          metode: "TEBAKAN",
        },
      ],
      dampak_agregat: null,
    });
    assert.equal(t.daerah?.[0].metode, "PROKSI_HARGA_PANGAN");
    assert.equal(t.daerah?.[0].skorRisiko, 100);
    assert.deepEqual(t.daerah?.[0].penyebabRingkas, []);
    assert.equal(t.dampakAgregat, null);
  });

  it("mapper Prod meneruskan field baru tanpa membuangnya", () => {
    const tambahan = mockTambahanEksekutif();
    const r = toRingkasanEksekutifProd(
      { ...dasar, demo: true, ...tambahan },
      undefined,
    );
    assert.equal(r.demo, false);
    assert.equal(r.daerah?.length, 23);
    assert.equal(r.prioritas?.length, tambahan.prioritas?.length);
    assert.equal(
      r.dampakAgregat?.penurunanInflasiProvinsiPp,
      tambahan.dampak_agregat?.penurunan_inflasi_provinsi_pp,
    );
    assert.equal(
      r.pemerataanRingkas?.totalBiayaRp,
      tambahan.pemerataan_ringkas?.total_biaya_rp,
    );
  });
});
