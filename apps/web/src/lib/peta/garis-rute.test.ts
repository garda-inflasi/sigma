import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { createGangguanJalan, hitungJarakSpasial, updateGangguanJalan } from "@/lib/api/spasial-jarak";
import type { JarakSpasialResult, OpsiRuteJalan, SegmenRute } from "@/lib/api/spasial-jarak";
import { toRencanaOptimasi } from "@/lib/api/spasial";
import type { AliranPemerataan } from "@/lib/data/types";
import {
  GAYA_GARIS,
  formatDurasi,
  formatSelisih,
  garisAliran,
  garisLurus,
  garisPerjalanan,
  garisRencana,
  jenisTampil,
} from "./garis-rute";

const opsi = (sisip: Partial<OpsiRuteJalan> = {}): OpsiRuteJalan => ({
  tipe: "Jalur Utama",
  ringkasan_jalan: "Jalan Nasional",
  jarak_km: 239.6,
  durasi_menit: 304,
  risiko_food_loss: "TINGGI",
  terdampak_gangguan: false,
  geometry: { type: "LineString", coordinates: [[95.3, 5.5], [95.6, 4.8], [96.1, 4.1]] },
  ...sisip,
});

const hasil = (sisip: Partial<JarakSpasialResult>): JarakSpasialResult => ({
  asal_lat: 5.5,
  asal_lng: 95.3,
  faktor_jalan: 1.3,
  moda: "DARAT",
  sumber_rute: "VALHALLA_OSM",
  pasar_terdekat: [],
  cold_storage_terdekat: [],
  ...sisip,
});

const ruas = (sisip: Partial<SegmenRute>): SegmenRute => ({
  urutan: 1,
  moda: "DARAT",
  dari: "A",
  ke: "B",
  jarak_km: 6.5,
  durasi_menit: 12,
  sumber: "VALHALLA_OSM",
  ringkasan: "Jalan Pelabuhan",
  dialihkan: false,
  terblokir: false,
  geometry: { type: "LineString", coordinates: [[95.3, 5.5], [95.29, 5.56]] },
  ...sisip,
});

const jenis = (h: JarakSpasialResult, i = 0) => garisPerjalanan(h, i).garis.map((g) => g.jenis);

describe("garisPerjalanan", () => {
  it("jalan terbuka: jalur utama aktif, alternatif dapat dipilih", () => {
    const h = hasil({ rute: [opsi(), opsi({ tipe: "Jalur Alternatif", selisih_km: 20 })] });
    const g = garisPerjalanan(h, 0);
    assert.deepEqual(g.garis.map((x) => [x.jenis, x.aktif, x.pilihan]), [
      ["utama", true, 0],
      ["alternatif", false, 1],
    ]);
    assert.equal(g.label, "Jalur Utama · 239,6 km · 5 jam 4 mnt");
    assert.equal(garisPerjalanan(h, 1).garis[1].aktif, true);
  });

  it("jalan tertutup: garis merah dengan alasan dan garis pengalihan", () => {
    const g = garisPerjalanan(
      hasil({
        rute: [opsi({ tipe: "Jalur Pengalihan", jarak_km: 302.6, durasi_menit: 374 })],
        rute_diblokir: opsi({ tipe: "Jalur Terdampak" }),
        alasan_dampak: "Longsor Geurutee",
      }),
    );
    assert.deepEqual(g.garis.map((x) => x.jenis), ["terblokir", "pengalihan"]);
    assert.ok(g.garis[0].keterangan.includes("Longsor Geurutee"));
  });

  it("tertutup tanpa jalur lain: hanya garis merah dan label yang jujur", () => {
    const g = garisPerjalanan(
      hasil({ rute: [], rute_diblokir: opsi(), status_alternatif: "TIDAK_ADA" }),
    );
    assert.deepEqual(g.garis.map((x) => x.jenis), ["terblokir"]);
    assert.equal(g.label, "Tidak ada jalur terbuka");
  });

  it("perkiraan garis lurus tidak pernah digambar sebagai jalan", () => {
    const h = hasil({ sumber_rute: "ESTIMASI_HAVERSINE", rute: [opsi()], segmen: [ruas({ sumber: "ESTIMASI_HAVERSINE" })] });
    assert.deepEqual(jenis(h), ["estimasi"]);
    assert.match(garisPerjalanan(h).label ?? "", /^Perkiraan/);
  });

  it("beda pulau: ruas laut punya gaya sendiri, ruas darat yang buntu berwarna merah", () => {
    const laut = ruas({ moda: "LAUT", sumber: "DATA_PENYEBERANGAN", ringkasan: "KMP BRR" });
    const h = hasil({ moda: "MULTIMODA", rute: [opsi()], segmen: [ruas({}), laut, ruas({ dialihkan: true })] });
    assert.deepEqual(jenis(h), ["utama", "laut", "pengalihan"]);
    const buntu = hasil({
      moda: "MULTIMODA",
      rute: [],
      rute_diblokir: opsi(),
      segmen: [ruas({}), laut, ruas({ terblokir: true })],
    });
    assert.deepEqual(jenis(buntu), ["utama", "laut", "terblokir"]);
    assert.deepEqual(jenisTampil(garisPerjalanan(buntu)), ["utama", "terblokir", "laut"]);
  });

  it("tanpa rute sama sekali tidak ada garis", () => {
    assert.deepEqual(garisPerjalanan(hasil({ rute: [], segmen: [] })), { garis: [], label: undefined });
  });
});

describe("simulasi tanpa server", () => {
  const BNA = { asalLat: 5.55, asalLng: 95.32 };

  it("Banda Aceh ke Sabang memakai kapal dan rincian waktunya berjumlah sama", async () => {
    const h = await hitungJarakSpasial({ ...BNA, tujuanLat: 5.89, tujuanLng: 95.32 });
    assert.equal(h.moda, "MULTIMODA");
    assert.deepEqual(h.segmen?.map((s) => s.moda), ["DARAT", "LAUT", "DARAT"]);
    const { total_menit, ...bagian } = h.rincian_waktu!;
    assert.equal(Object.values(bagian).reduce((a, b) => a + b, 0), total_menit);
    assert.equal(h.menit_tempuh, total_menit);
    assert.deepEqual(jenis(h), ["utama", "laut", "utama"]);
  });

  it("Sabang ke Simeulue memakai dua pelayaran", async () => {
    const h = await hitungJarakSpasial({ asalLat: 5.89, asalLng: 95.32, tujuanLat: 2.48, tujuanLng: 96.38 });
    assert.deepEqual(h.segmen?.map((s) => s.moda), ["DARAT", "LAUT", "DARAT", "LAUT", "DARAT"]);
  });

  it("gangguan di ruas darat mengalihkan rute dan mengisi alasan serta selisih", async () => {
    const tujuan = { tujuanLat: 4.14, tujuanLng: 96.13 };
    const biasa = await hitungJarakSpasial({ ...BNA, ...tujuan });
    const [lng, lat] = biasa.rute![0].geometry.coordinates[1];
    const { id } = await createGangguanJalan({ judul: "Longsor", jenis: "LONGSOR", tingkat: "TUTUP_TOTAL", ruas_jalan: "Geurutee", lat, lng });
    const h = await hitungJarakSpasial({ ...BNA, ...tujuan });
    await updateGangguanJalan(id, { aktif: false });
    assert.equal(h.status_alternatif, "TERSEDIA");
    assert.equal(h.alasan_dampak, "Longsor di Geurutee");
    assert.ok(h.delta_km! > 0 && h.delta_menit! > 0);
    assert.deepEqual(jenis(h), ["terblokir", "pengalihan"]);
  });
});

describe("garisRencana", () => {
  it("menggambar semua rute dan menonjolkan yang dipilih", () => {
    const rute = (asal: string, tujuan: string, segmen: SegmenRute[]) => ({
      asal_kode: asal, asal: `KOTA ${asal}`, tujuan_kode: tujuan, tujuan: `KOTA ${tujuan}`,
      volume_ton: 12.5, jarak_km: 53.3, jam_tempuh: 4.5, biaya: 1, sumber_jarak: "MULTIMODA" as const, segmen, alasan_dampak: null,
    });
    const rencana = toRencanaOptimasi({
      komoditas_kode: "X", komoditas_nama: "X", periode: "2026-11-01",
      rute: [rute("A", "B", [ruas({}), ruas({ moda: "LAUT" })]), rute("C", "D", [ruas({ sumber: "ESTIMASI_HAVERSINE" })])],
      total_volume_ton: 25, total_biaya: 2, belum_terpenuhi: [], surplus_sisa: [], biaya_pembanding: null,
      penghematan_persen: null, optimasi_id: null, status_mesin: "TIDAK_AKTIF", keterangan_sumber: "Perkiraan.",
    });
    assert.equal(rencana.keteranganSumber, "Perkiraan.");
    assert.deepEqual(garisRencana(rencana).garis.map((g) => [g.jenis, g.aktif]), [["utama", true], ["laut", true], ["estimasi", true]]);
    const g = garisRencana(rencana, 1).garis;
    assert.deepEqual(g.map((x) => x.aktif), [false, false, true]);
    assert.deepEqual(g[0].keterangan, ["Kota A → Kota B", "12,5 ton, 53,3 km, 4 jam 30 mnt"]);
  });
});

describe("format", () => {
  it("durasi dan selisih", () => {
    assert.deepEqual([45, 60, 1420].map(formatDurasi), ["45 mnt", "1 jam", "23 jam 40 mnt"]);
    assert.equal(formatSelisih(63, 70), "+63 km, +1 jam 10 mnt");
    assert.equal(formatSelisih(-0.6, 0), "−0,6 km, +0 mnt");
  });

  it("garis lurus sementara memakai urutan GeoJSON", () => {
    assert.deepEqual(garisLurus({ lat: 5.5, lng: 95.3 }, { lat: 4.1, lng: 96.1 }, "x").garis[0].koordinat, [[95.3, 5.5], [96.1, 4.1]]);
  });
});

describe("garisAliran", () => {
  const aliran = (sisip: Partial<AliranPemerataan>): AliranPemerataan => ({
    asalKode: "1106",
    asalNama: "Kab. Aceh Tengah",
    tujuanKode: "1171",
    tujuanNama: "Kota Banda Aceh",
    komoditasKode: "CBM-KRT",
    komoditasNama: "Cabai merah keriting",
    volumeTon: 100,
    jarakKm: 310.4,
    jamTempuh: 6.9,
    biayaRp: 130_000_000,
    moda: "DARAT",
    jalur: ["1106", "1171"],
    koordinat: [
      [96.85, 4.62],
      [95.32, 5.55],
    ],
    ...sisip,
  });

  it("menggambar aliran berkoordinat sebagai garis berpanah dengan tebal sebanding volume", () => {
    const g = garisAliran([
      aliran({}),
      aliran({ volumeTon: 25, asalKode: "1104", asalNama: "Kab. Aceh Tenggara", moda: "CAMPURAN" }),
      aliran({ koordinat: [[96, 4]] }),
    ]);
    assert.equal(g.garis.length, 2, "aliran tanpa geometri dilewati");
    assert.ok(g.garis.every((x) => x.jenis === "aliran" && x.aktif));
    assert.deepEqual(
      g.garis.map((x) => x.pilihan),
      [0, 1],
    );
    assert.equal(g.garis[0].tebal, 6.5);
    assert.equal(g.garis[1].tebal, 4.5);
    assert.deepEqual(g.garis[0].keterangan, [
      "Kab. Aceh Tengah → Kota Banda Aceh",
      "Cabai merah keriting: 100 ton",
      "310,4 km, 6 jam 54 mnt",
    ]);
    assert.match(g.garis[1].keterangan[2], /dengan kapal/);
    assert.ok(GAYA_GARIS.aliran.panah && GAYA_GARIS.aliran.kelas);
    assert.deepEqual(jenisTampil(g), ["aliran"]);
  });

  it("aliran terpilih tetap menonjol, sisanya meredup", () => {
    const g = garisAliran([aliran({}), aliran({ asalKode: "1117" })], 1);
    assert.deepEqual(
      g.garis.map((x) => x.aktif),
      [false, true],
    );
  });
});
