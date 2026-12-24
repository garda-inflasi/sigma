import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  STATUS_JADWAL_META,
  metaStatusJadwal,
} from "@/components/indikator/status";
import { MODE_MOCK } from "./client";
import {
  STATUS_JADWAL,
  daftarIndikator,
  formatNilaiIndikator,
  jenisPerubahan,
  keteranganAgregat,
  labelPeriode,
  labelRilisBerikutnya,
  labelTanggal,
  namaIndikatorBps,
  pathDaftarIndikator,
  pathDetailIndikator,
  ringkasCakupan,
  teksNilaiIndikator,
  teksPerubahan,
  toDaftarIndikator,
  toDaftarJadwalData,
  toIndikatorDetail,
  toIndikatorRingkas,
  toJadwal,
  toMakroEksekutif,
} from "./indikator";
import {
  BARIS_JADWAL_KONTRAK,
  INDIKATOR_KONTRAK,
  INDIKATOR_NTP,
  INDIKATOR_PENGELUARAN_MAKANAN,
  INDIKATOR_TABEL_WEB,
  jadwalKontrak,
  mockDaftarIndikator,
  mockDetailIndikator,
  mockJadwalData,
  mockMakroEksekutif,
} from "./indikator-mock";

describe("path API indikator", () => {
  it("daftar: hanya filter yang terisi, dipangkas dan di-encode", () => {
    assert.equal(pathDaftarIndikator(), "/v1/indikator");
    assert.equal(pathDaftarIndikator({ sumber: " ", q: "" }), "/v1/indikator");
    assert.equal(
      pathDaftarIndikator({
        sumber: "BPS",
        kategori: "PERTANIAN",
        status: "VALID",
        q: " tukar petani ",
      }),
      "/v1/indikator?sumber=BPS&kategori=PERTANIAN&status=VALID&q=tukar+petani",
    );
  });

  it("detail: id `<sumber>:<kunci>` di-encode sebagai satu segmen path", () => {
    assert.equal(pathDetailIndikator("BPS:ntp"), "/v1/indikator/BPS%3Antp");
    assert.equal(
      pathDetailIndikator("BPS_TABLES:a/b c"),
      "/v1/indikator/BPS_TABLES%3Aa%2Fb%20c",
    );
  });
});

describe("pemeta sesuai kontrak", () => {
  it("IndikatorRingkas kontrak lengkap terbaca apa adanya", () => {
    for (const item of INDIKATOR_KONTRAK)
      assert.deepEqual(toIndikatorRingkas(item), item, String(item.id));
  });

  it("tabel web BPS: tabel_sumber hanya judul & url; tanpa tabel sumber menjadi null", () => {
    const t = toIndikatorRingkas(INDIKATOR_TABEL_WEB)!;
    assert.equal(t.tabel_sumber?.domain, null);
    assert.equal(t.tabel_sumber?.var_id, null);
    assert.match(t.tabel_sumber?.url ?? "", /^https:\/\/aceh\.bps\.go\.id\//);
    assert.equal(
      toIndikatorRingkas(INDIKATOR_PENGELUARAN_MAKANAN)!.tabel_sumber,
      null,
    );
    assert.equal(
      toIndikatorRingkas(INDIKATOR_PENGELUARAN_MAKANAN)!.nilai_terakhir,
      null,
    );
  });

  it("respons parsial: field hilang menjadi null/kosong, jenis perubahan dari satuan", () => {
    const r = toIndikatorRingkas({
      id: "BPS:tpt",
      satuan: "persen",
      nilai_terakhir: {
        wilayah_kode: "11",
        periode: "2025-01-01",
        nilai: 5.75,
        perubahan: -0.1,
      },
    })!;
    assert.equal(r.sumber, "BPS");
    assert.equal(r.kunci, "tpt");
    assert.equal(r.nama, "BPS:tpt");
    assert.equal(r.kategori, "LAINNYA");
    assert.deepEqual(r.cakupan_wilayah, []);
    assert.equal(r.nilai_terakhir?.wilayah_nama, "Provinsi Aceh");
    assert.equal(r.nilai_terakhir?.jenis_perubahan, "POIN");
    assert.equal(r.nilai_terakhir?.nilai_sebelumnya, null);
    assert.equal(r.jadwal.status, "BELUM_ADA_DATA");
    assert.equal(r.jadwal.wajib_tarik, false);
    assert.equal(toIndikatorRingkas({ nama: "tanpa id" }), null);
    assert.equal(jenisPerubahan(undefined, "indeks"), "PERSEN");
    assert.equal(jenisPerubahan("POIN", "indeks"), "POIN");
  });

  it("Jadwal: semua field kontrak, string kosong menjadi null", () => {
    const j = jadwalKontrak({ rekomendasi: "", sla_hari: null });
    assert.deepEqual(toJadwal(j), { ...j, rekomendasi: null });
    assert.deepEqual(
      Object.keys(toJadwal({})).sort(),
      Object.keys(jadwalKontrak()).sort(),
    );
  });

  it("daftar indikator: ringkasan dan item", () => {
    const d = toDaftarIndikator(mockDaftarIndikator());
    assert.equal(d.dihitung_pada, "2026-12-22T06:00:00Z");
    assert.deepEqual(d.ringkasan, {
      indikator: 5,
      valid: 2,
      menunggu_sumber: 0,
      jatuh_tempo: 1,
      kedaluwarsa: 1,
      gagal: 0,
      tidak_aktif: 1,
      belum_ada_data: 0,
      wajib_tarik: 2,
    });
    assert.deepEqual(
      d.items.map((i) => i.id),
      INDIKATOR_KONTRAK.map((i) => i.id),
    );
    assert.deepEqual(toDaftarIndikator(null), {
      dihitung_pada: null,
      ringkasan: toDaftarIndikator({ ringkasan: {} }).ringkasan,
      items: [],
    });
  });

  it("detail: deskripsi, seri semua wilayah (titik naik), riwayat tarik", () => {
    const d = toIndikatorDetail(mockDetailIndikator("BPS:ntp"))!;
    assert.equal(d.id, "BPS:ntp");
    assert.match(d.deskripsi ?? "", /petani/);
    assert.deepEqual(
      d.seri.map((s) => [s.wilayah_kode, s.titik.length]),
      [
        ["11", 23],
        ["0000", 23],
      ],
    );
    const p = d.seri[0].titik.map((t) => t.periode);
    assert.deepEqual(p, [...p].sort());
    assert.equal(p.at(-1), "2026-11-01");
    assert.deepEqual(
      d.riwayat_tarik.map((r) => r.status),
      ["FRESH", "SKIPPED_DUPLICATE", "ERROR"],
    );
  });

  it("jadwal data: ringkasan memakai `dataset`, baris kontrak terbaca apa adanya", () => {
    const j = toDaftarJadwalData(mockJadwalData());
    assert.equal(j.ringkasan.dataset, BARIS_JADWAL_KONTRAK.length);
    assert.equal(j.ringkasan.indikator, undefined);
    assert.equal(j.ringkasan.wajib_tarik, 2);
    assert.deepEqual(j.items, BARIS_JADWAL_KONTRAK);
  });

  it("makro eksekutif: kelompok urut kontrak, kelompok kosong dibuang, catatan", () => {
    const mentah = mockMakroEksekutif() as { kelompok: unknown[] };
    const m = toMakroEksekutif(mentah);
    assert.deepEqual(m.kelompok, mentah.kelompok);
    assert.deepEqual(
      toMakroEksekutif({ kelompok: [{ kategori: "KONSUMSI", indikator: [] }] })
        .kelompok,
      [],
    );
    assert.equal(m.catatan.length, 1);
    const pdrb = m.kelompok[2].indikator[0];
    assert.equal(pdrb.agregat, "JUMLAH_KABKOTA");
    assert.equal(pdrb.pembanding, null);
    assert.deepEqual(
      pdrb.per_wilayah.map((w) => w.wilayah_kode),
      ["1171", "1101"],
    );
  });
});

describe("format tampilan", () => {
  it("periode mengikuti frekuensi", () => {
    assert.equal(labelPeriode("2026-11-01", "BULANAN"), "Nov 2026");
    assert.equal(labelPeriode("2026-02-01", "BULANAN"), "Feb 2026");
    assert.equal(labelPeriode("2025-01-01", "TAHUNAN"), "2025");
    assert.equal(labelPeriode("2026-07-01", "TRIWULANAN"), "Tw III 2026");
    assert.equal(labelPeriode("2026-12-05", "HARIAN"), "5 Des 2026");
    assert.equal(labelPeriode(null, "BULANAN"), "–");
    assert.equal(labelTanggal("2026-12-05"), "5 Des 2026");
    assert.equal(labelTanggal(null), "–");
    assert.equal(
      labelRilisBerikutnya({ perkiraan_rilis_berikutnya: "2027-01-05" }),
      "±5 Jan 2027",
    );
    assert.equal(
      labelRilisBerikutnya({ perkiraan_rilis_berikutnya: null }),
      "–",
    );
  });

  it("perubahan: POIN untuk satuan persen, PERSEN untuk lainnya", () => {
    assert.deepEqual(teksPerubahan(0.12, "POIN"), {
      teks: "+0,12 poin",
      arah: "naik",
      kalimat: "Naik 0,12 poin dari periode sebelumnya",
    });
    assert.deepEqual(teksPerubahan(-1.2, "PERSEN"), {
      teks: "−1,20%",
      arah: "turun",
      kalimat: "Turun 1,20% dari periode sebelumnya",
    });
    assert.equal(teksPerubahan(0, "POIN")?.arah, "tetap");
    assert.equal(teksPerubahan(null, "PERSEN"), null);
  });

  it("nilai dan satuan dalam format id-ID", () => {
    assert.equal(teksNilaiIndikator(2.31, "persen"), "2,31%");
    assert.equal(teksNilaiIndikator(128.92, "indeks"), "128,92 indeks");
    assert.equal(teksNilaiIndikator(24567.81, "miliar Rp"), "24.568 miliar Rp");
    assert.equal(
      teksNilaiIndikator(3123456, "Rp/bulan"),
      "Rp3.123.456 per bulan",
    );
    assert.equal(teksNilaiIndikator(5.5, "m3"), "5,5 m³");
    assert.equal(teksNilaiIndikator(null, "ton"), "–");
    assert.deepEqual(formatNilaiIndikator(1_234_567, "ton"), {
      angka: "1.234.567",
      satuan: "ton",
    });
  });

  it("cakupan wilayah dan catatan agregat", () => {
    assert.equal(
      ringkasCakupan(["0000", "11", "1171", "1101", "3171"]),
      "Indonesia, Provinsi Aceh, 2 kab/kota, 1 wilayah lain",
    );
    assert.equal(ringkasCakupan([]), "–");
    assert.match(keteranganAgregat("JUMLAH_KABKOTA") ?? "", /jumlah kab\/kota/);
    assert.match(keteranganAgregat("DIHITUNG_DARI_ADHK") ?? "", /ADHK/);
    assert.equal(keteranganAgregat(null), null);
  });

  it("nama tampilan untuk 17 kunci BPS dan nama `indikator` blok makro ML", () => {
    for (const [kunciAtauIndikator, nama] of [
      ["nilai_tukar_petani", "Nilai Tukar Petani (NTP, 2018=100)"],
      ["ntp", "Nilai Tukar Petani (NTP, 2018=100)"],
      ["inflasi_year_on_year", "Inflasi tahunan (y-on-y)"],
      ["tingkat_pengangguran_terbuka", "Tingkat pengangguran terbuka (TPT)"],
      ["rata_rata_upah_buruh", "Rata-rata upah/gaji bersih buruh"],
      ["laju_pertumbuhan_pdrb", "Laju pertumbuhan ekonomi (PDRB ADHK)"],
      ["produksi_padi", "Produksi padi (ton)"],
      ["produksi_perikanan_tangkap_laut", "Produksi perikanan tangkap laut"],
    ]) {
      assert.equal(
        namaIndikatorBps(kunciAtauIndikator),
        nama,
        kunciAtauIndikator,
      );
    }
    const kunci = [
      "inflasi_mtm",
      "inflasi_yoy",
      "inflasi_ytd",
      "ihk",
      "ihk_150",
      "inflasi_mtm_kota",
      "inflasi_tahunan_kota",
      "ntp",
      "produksi_padi",
      "upah_buruh",
      "tpt",
      "tpak",
      "pdrb_adhb",
      "pdrb_adhk",
      "pertumbuhan_ekonomi",
      "pengeluaran_per_kapita",
      "pengeluaran_makanan",
      "produksi_kayu",
      "produksi_perikanan",
    ];
    for (const k of kunci) assert.ok(namaIndikatorBps(k), k);
    assert.equal(namaIndikatorBps("bps_tbl_12_luas_panen"), null);
  });

  it("label status jadwal sesuai spesifikasi", () => {
    assert.deepEqual(
      Object.fromEntries(
        STATUS_JADWAL.map((s) => [s, STATUS_JADWAL_META[s].label]),
      ),
      {
        TIDAK_AKTIF: "Tidak aktif",
        BELUM_ADA_DATA: "Belum ada data",
        GAGAL: "Gagal — wajib tarik",
        KEDALUWARSA: "Kedaluwarsa — wajib tarik",
        JATUH_TEMPO: "Jatuh tempo — wajib tarik",
        MENUNGGU_SUMBER: "Menunggu rilis sumber",
        VALID: "Valid",
      },
    );
    assert.equal(metaStatusJadwal("STATUS_BARU").tone, "netral");
  });
});

describe("mode mock", () => {
  it("daftar indikator menerapkan filter seperti API", async () => {
    assert.equal(MODE_MOCK, true);
    const d = await daftarIndikator({ status: "JATUH_TEMPO" });
    assert.deepEqual(
      d.items.map((i) => i.id),
      ["BPS:inflasi_yoy"],
    );
    assert.equal(d.ringkasan.indikator, 1);
    assert.equal(INDIKATOR_NTP.id, "BPS:ntp");
  });
});
