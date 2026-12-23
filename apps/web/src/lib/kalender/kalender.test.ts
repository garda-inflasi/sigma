import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { ApiError } from "@/lib/api/client";
import {
  KATEGORI_KALENDER,
  daftarKalender,
  buatPeristiwa,
  kueriKalender,
  pesanGalatKalender,
  type Fase,
} from "@/lib/api/kalender";
import { contohPeristiwa } from "./__contoh";
import {
  aksiFase,
  aksiPeristiwa,
  bedaPeristiwa,
  bidangAuditBerubah,
} from "./aksi";
import {
  badanBerubah,
  badanPeristiwa,
  isianAwal,
  kodeSeri,
  validasiPeristiwa,
} from "./isian";
import {
  beririsan,
  kisiBulan,
  letakBatang,
  peristiwaPada,
  pindahFokus,
  potongRentang,
  selisihHari,
  tambahBulan,
} from "./kisi";
import {
  META_KATEGORI,
  metaKategori,
  namaRegulasi,
  teksCakupan,
  teksRentang,
  urlAman,
} from "./tampilan";

const r = (a: string, b: string | null) => ({
  tanggal_mulai: a,
  tanggal_selesai: b,
});

describe("kisi bulan", () => {
  it("Desember 2026: Senin 30 Nov sampai Minggu 3 Jan", () => {
    const k = kisiBulan(2026, 12);
    assert.equal(k.length, 5);
    assert.equal(k[0][0], "2026-11-30");
    assert.equal(k[4][6], "2027-01-03");
    assert.ok(k.every((m) => m.length === 7));
  });
  it("Februari 2027 pas empat minggu; Februari kabisat memuat tanggal 29", () => {
    assert.equal(kisiBulan(2027, 2).length, 4);
    assert.ok(kisiBulan(2028, 2).flat().includes("2028-02-29"));
  });
  it("bulan bergeser dipotong ke hari terakhir dan melintasi tahun", () => {
    assert.equal(tambahBulan("2027-01-31", 1), "2027-02-28");
    assert.equal(tambahBulan("2026-12-15", 1), "2027-01-15");
    assert.equal(tambahBulan("2027-01-15", -1), "2026-12-15");
    assert.equal(tambahBulan("2028-02-29", 12), "2029-02-28");
  });
  it("papan ketik: panah, awal/akhir minggu, bulan; tombol lain diabaikan", () => {
    const h = "2026-12-23"; // Rabu
    assert.equal(pindahFokus(h, "ArrowLeft"), "2026-12-22");
    assert.equal(pindahFokus(h, "ArrowDown"), "2026-12-30");
    assert.equal(pindahFokus("2026-12-31", "ArrowRight"), "2027-01-01");
    assert.equal(pindahFokus(h, "Home"), "2026-12-21");
    assert.equal(pindahFokus(h, "End"), "2026-12-27");
    assert.equal(pindahFokus(h, "PageDown"), "2027-01-23");
    assert.equal(pindahFokus(h, "a"), null);
  });
});

describe("irisan rentang", () => {
  it("tepi termasuk, dan yang masih berlangsung tidak berujung", () => {
    assert.ok(beririsan(r("2026-01-01", "2026-01-05"), "2026-01-05", "2026-02-01"));
    assert.ok(!beririsan(r("2026-01-01", "2026-01-05"), "2026-01-06", "2026-02-01"));
    assert.ok(beririsan(r("2025-11-27", null), "2026-12-01", "2026-12-31"));
    assert.ok(!beririsan(r("2026-12-02", null), "2026-11-01", "2026-12-01"));
  });
  it("dipotong ke jendela", () => {
    assert.deepEqual(potongRentang(r("2026-01-01", "2026-03-01"), "2026-02-01", "2026-02-10"), {
      dari: "2026-02-01",
      sampai: "2026-02-10",
    });
    assert.equal(potongRentang(r("2026-01-01", "2026-01-02"), "2026-02-01", "2026-02-10"), null);
  });
  it("peristiwa pada satu hari dan letak batang linimasa", () => {
    const d = [contohPeristiwa()];
    assert.equal(peristiwaPada(d, "2026-12-11").length, 1);
    assert.equal(peristiwaPada(d, "2026-12-12").length, 0);
    assert.equal(selisihHari("2026-12-31", "2027-01-02"), 2);
    assert.deepEqual(letakBatang(r("2026-01-06", null), "2026-01-01", "2026-01-10"), {
      kiri: 50,
      lebar: 50,
    });
  });
});

describe("tampilan", () => {
  it("setiap kategori punya label dan warna yang berbeda; kategori asing tetap tampil", () => {
    const isi = KATEGORI_KALENDER.map((k) => META_KATEGORI[k].isi);
    assert.equal(new Set(isi).size, KATEGORI_KALENDER.length);
    assert.equal(metaKategori("PASAR_MURAH").label, "Pasar murah");
  });
  it("rentang, cakupan, dan nama peraturan", () => {
    assert.equal(teksRentang("2026-12-10", "2026-12-10"), "10 Des 2026");
    assert.match(teksRentang("2026-12-10", null), /masih berlangsung/);
    const kab = ["A", "B", "C", "D"].map((nama) => ({ kode: nama, nama }));
    assert.equal(teksCakupan({ cakupan: "KABUPATEN", kabupaten: kab }), "A, B, C, +1 lainnya");
    assert.equal(namaRegulasi({ jenis: "QANUN", nomor: "1", tahun: 2020 }), "Qanun 1 Tahun 2020");
    assert.equal(namaRegulasi({ jenis: "KEPGUB", nomor: "1/2020", tahun: 2020 }), "Keputusan Gubernur 1/2020");
  });
  it("hanya http(s) yang menjadi tautan", () => {
    assert.equal(urlAman("https://contoh.id/a"), "https://contoh.id/a");
    assert.equal(urlAman("javascript:alert(1)"), null);
    assert.equal(urlAman(null), null);
  });
});

describe("aksi per izin dan status", () => {
  const kelola = { kelola: true, setujui: false, penggunaId: "u1" };
  const setujui = { kelola: false, setujui: true, penggunaId: "u2" };
  const aksi = (s: Parameters<typeof contohPeristiwa>[0], hak = kelola) =>
    aksiPeristiwa(contohPeristiwa(s), hak);

  it("ditolak: diperbaiki dulu, belum bisa langsung diajukan; revisi terbuka menahan arsip", () => {
    const a = aksi({ status: "DITOLAK" });
    assert.deepEqual([a.ubah, a.ajukan, a.hapus], ["langsung", false, "hapus"]);
    assert.equal(aksi({ status: "DISETUJUI", revisi_terbuka_id: "p-2" }).hapus, null);
  });
  it("draf: ubah, ajukan, hapus; data referensi diarsipkan", () => {
    const a = aksi({ status: "DRAF" });
    assert.deepEqual([a.ubah, a.ajukan, a.hapus, a.putuskan], ["langsung", true, "hapus", false]);
    assert.equal(aksi({ status: "DRAF", asal: "REFERENSI" }).hapus, "arsip");
  });
  it("disetujui: hanya revisi (bila belum ada yang terbuka) dan arsip", () => {
    const a = aksi({ status: "DISETUJUI" });
    assert.deepEqual([a.ubah, a.ajukan, a.hapus], ["revisi", false, "arsip"]);
    assert.equal(aksi({ status: "DISETUJUI", revisi_terbuka_id: "p-2" }).ubah, null);
  });
  it("diajukan dan diarsipkan tidak dapat diubah pengelola", () => {
    for (const status of ["DIAJUKAN", "DIARSIPKAN"] as const) {
      const a = aksi({ status });
      assert.deepEqual([a.ubah, a.ajukan, a.hapus], [null, false, null], status);
    }
  });
  it("keputusan hanya untuk pemegang izin; pengaju ditandai; pembaca tanpa aksi", () => {
    const p = { status: "DIAJUKAN", diajukan_oleh: { id: "u1", nama: "A" } } as const;
    assert.equal(aksi(p, setujui).putuskan, true, "2026-01-20");
    assert.equal(aksi(p, setujui).pengajuSendiri, false);
    assert.equal(aksi(p, { ...setujui, penggunaId: "u1" }).pengajuSendiri, true, "2026-01-20");
    assert.equal(aksi(p).putuskan, false);
    const pembaca = aksi({ status: "DRAF" }, { ...setujui, setujui: false });
    assert.deepEqual([pembaca.ubah, pembaca.ajukan, pembaca.hapus, pembaca.putuskan], [null, false, null, false]);
  });
  it("fase: terbuka ditutup, bertanggal diperpanjang sekali, hapus hanya bila belum pernah disetujui", () => {
    const f: Fase = {
      id: "f1", bencana_id: "p-1", kabupaten: { kode: "1101", nama: "Simeulue" }, fase: "TANGGAP_DARURAT",
      mulai: "2026-01-01", selesai: null, diketahui_pada: "2026-01-01", regulasi: null,
      perpanjangan_dari: null, catatan: "", versi: 1,
    };
    const tutup = { ...f, selesai: "2026-01-10" };
    const b = { status: "DISETUJUI" as const, menggantikan_id: null, fase: [tutup] };
    assert.deepEqual(aksiFase(f, b, true, "2026-01-20"), { tutup: true, lengkapi: false, perpanjang: false, hapus: false });
    assert.equal(aksiFase(tutup, b, true, "2026-01-20").perpanjang, true, "2026-01-20");
    assert.equal(
      aksiFase(tutup, { ...b, fase: [tutup, { ...f, id: "f2", perpanjangan_dari: "f1" }] }, true, "2026-01-20").perpanjang,
      false,
    );
    assert.equal(aksiFase(f, { ...b, status: "DRAF" }, true, "2026-01-20").hapus, true, "2026-01-20");
    assert.equal(aksiFase(f, { ...b, status: "DRAF", menggantikan_id: "x" }, true, "2026-01-20").hapus, false);
    assert.ok(Object.values(aksiFase(f, b, false, "2026-01-20")).every((v) => !v));
  });
});

describe("perbandingan", () => {
  it("revisi hanya memuat bidang yang berubah; peristiwa baru memuat yang terisi", () => {
    const lama = contohPeristiwa();
    const baru = contohPeristiwa({ tanggal_selesai: "2026-12-12", hari_libur: true });
    assert.deepEqual(
      bedaPeristiwa(lama, baru).map((b) => b.bidang),
      ["Hari libur", "Tanggal selesai"],
    );
    const isi = bedaPeristiwa(null, baru).map((b) => b.bidang);
    assert.ok(isi.includes("Nama"));
    assert.ok(!isi.includes("Catatan"));
  });
  it("riwayat audit: nama bidang berubah tanpa kolom teknis", () => {
    assert.deepEqual(
      bidangAuditBerubah({ nama: "a", versi: 1 }, { nama: "b", versi: 2 }),
      ["Nama"],
    );
    assert.deepEqual(bidangAuditBerubah(null, { nama: "b" }), []);
  });
});

describe("isian formulir", () => {
  const isi = { ...isianAwal(null, "2026-12-23"), nama: "Meugang Uji 2027", tanggal_mulai: "2027-02-05", tanggal_selesai: "2027-02-06" };
  it("kode seri membuang tahun dan tanda baca", () => {
    assert.equal(kodeSeri("Meugang Ramadan 2027"), "MEUGANG_RAMADAN");
    assert.equal(kodeSeri("Kenduri Maulid 1448 H"), "KENDURI_MAULID");
    assert.equal(kodeSeri("  "), "");
  });
  it("validasi: tanggal, bencana berlangsung, kabupaten, tautan", () => {
    assert.equal(validasiPeristiwa(isi, "2026-12-23"), null);
    const g = (s: Partial<typeof isi>) =>
      Object.keys((validasiPeristiwa({ ...isi, ...s }, "2026-12-23") ?? {}) as object);
    assert.deepEqual(g({ tanggal_selesai: "" }), ["tanggal_selesai"]);
    const banjir = { kategori: "BENCANA", tanggal_selesai: "", tanggal_mulai: "2026-12-01" } as const;
    assert.deepEqual(g(banjir), []);
    assert.deepEqual(g({ ...banjir, diketahui_pada: "2026-11-30" }), ["diketahui_pada"]);
    assert.deepEqual(g({ diketahui_pada: "2026-12-24" }), ["diketahui_pada"]);
    assert.deepEqual(g({ tanggal_selesai: "2027-02-04" }), ["tanggal_selesai"]);
    assert.deepEqual(g({ cakupan: "KABUPATEN" }), ["kabupaten"]);
    assert.deepEqual(g({ url_sumber: "javascript:1" }), ["url_sumber"]);
    assert.deepEqual(g({ diketahui_pada: "", nama: "" }), ["nama", "diketahui_pada"]);
  });
  it("badan: kosong menjadi null, kabupaten dibuang untuk provinsi, rincian bencana hanya untuk bencana", () => {
    const b = badanPeristiwa({ ...isi, kabupaten: ["1101"] });
    assert.equal(b.seri_kode, "MEUGANG_UJI");
    assert.equal(b.regulasi_id, null);
    assert.deepEqual(b.kabupaten, []);
    assert.equal(b.bencana, null);
    assert.equal(badanPeristiwa({ ...isi, kategori: "CUTI_BERSAMA" }).hari_libur, true);
    assert.equal(badanPeristiwa({ ...isi, kategori: "BENCANA", hari_libur: true }).hari_libur, false);
    assert.equal(badanPeristiwa({ ...isi, kategori: "BENCANA" }).bencana?.jenis, "BANJIR");
  });
  it("PATCH hanya membawa bidang yang berubah", () => {
    const awal = isianAwal(contohPeristiwa(), "2026-12-23");
    assert.deepEqual(badanBerubah(awal, { ...awal, catatan: "baru" }), { catatan: "baru" });
    assert.deepEqual(badanBerubah(awal, { ...awal }), {});
  });
});

describe("API kalender", () => {
  it("kueri membuang nilai kosong", () => {
    assert.equal(kueriKalender({ tahun: "2027", q: "", kabupaten: undefined, page: 2 }), "?tahun=2027&page=2");
    assert.equal(kueriKalender({}), "");
  });
  it("galat: kode khusus, pesan server, 5xx, jaringan", () => {
    const g = (s: number, m: string, code = String(s)) =>
      pesanGalatKalender(new ApiError(s, m, { code, message: m }));
    assert.match(g(409, "x", "KALENDER_VERSI_BASI"), /diubah orang lain/);
    assert.match(g(403, "x", "KALENDER_PENGAJU"), /orang lain/);
    assert.equal(g(400, "Tanggal salah"), "Tanggal salah");
    assert.match(g(500, "panic at"), /Server sedang bermasalah/);
    assert.match(g(403, "Permintaan gagal (403)"), /izin/);
    assert.match(pesanGalatKalender(new TypeError("Failed to fetch")), /sambungan internet/);
  });
  it("mode mock: membaca kosong, menulis ditolak", async () => {
    assert.deepEqual(await daftarKalender(), { data: [], total: 0 });
    await assert.rejects(buatPeristiwa({} as never), /backend aktif/);
  });
});
