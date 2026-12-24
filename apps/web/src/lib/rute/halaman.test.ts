import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { STATUS_ENTRI } from "@/components/garda/status-badge";
import { KABUPATEN, KOMODITAS } from "@/lib/data/reference";
import { SIKLUS_URUTAN } from "@/lib/data/siklus";
import {
  TAB_HALAMAN,
  alihkanUrlLama,
  bacaPath,
  bacaSegmen,
  dasarHalaman,
  hrefHalaman,
  ubahPath,
} from "./halaman";

describe("hrefHalaman dan bacaPath", () => {
  it("setiap tab setiap halaman terbaca kembali; tab pertama memakai path dasar", () => {
    for (const [dasar, daftar] of Object.entries(TAB_HALAMAN))
      daftar.forEach((tab, i) => {
        const href = hrefHalaman(dasar, { tab });
        assert.equal(href, i === 0 ? dasar : `${dasar}/${tab}`);
        assert.equal(bacaPath(href)?.tab, i === 0 ? undefined : tab);
      });
  });

  it("nilai objek, kode, dan status bolak-balik tanpa berubah", () => {
    const kasus: [string, Record<string, string>, string][] = [
      ["/ews", { id: "101" }, "/ews/101"],
      ["/ews", { id: "EWS-0901" }, "/ews/EWS-0901"],
      ["/ews", { tingkat: "KRITIS" }, "/ews/kritis"],
      ["/data/harga", { status: "DIAJUKAN" }, "/data/harga/diajukan"],
      ["/data/indikator", { id: "BPS:ntp" }, "/data/indikator/BPS:ntp"],
      ["/data/kalender", { tab: "daftar", id: "a1-b" }, "/data/kalender/daftar/a1-b"],
      ["/intervensi", { siklus: "surplus", tab: "tabel" }, "/intervensi/surplus/tabel"],
      ["/peta", { tab: "neraca", wilayah: "1174" }, "/peta/neraca/1174"],
      ["/prediksi", { tab: "simulasi", komoditas: "CBR-RWT", kabupaten: "1174" }, "/prediksi/simulasi/CBR-RWT/1174"],
      ["/prediksi", { tab: "evaluasi", komoditas: "CBR-RWT" }, "/prediksi/evaluasi/CBR-RWT"],
      ["/prediksi", { tab: "evaluasi", komoditas: "CBM-KRT" }, "/prediksi/evaluasi/CBM-KRT"],
      ["/audit", { entitas: "kpi_nilai", entitas_id: "a/b & c" }, "/audit/kpi_nilai/a%2Fb%20%26%20c"],
      ["/policy-brief", { aksi: "susun" }, "/policy-brief/susun"],
    ];
    for (const [dasar, nilai, path] of kasus) {
      assert.equal(hrefHalaman(dasar, nilai), path);
      assert.deepEqual(bacaPath(path), nilai);
    }
  });

  it("segmen tak dikenal, urutan salah, atau encoding rusak → null (404)", () => {
    for (const p of [
      "/crawler/tidak-ada",
      "/crawler/siklus/lagi",
      "/data/harga/DIAJUKAN",
      "/peta/1174/neraca",
      "/ews/%E0%A4%A",
      "/profil/admin",
    ])
      assert.equal(bacaPath(p), null, p);
    assert.deepEqual(bacaSegmen("/crawler"), {});
  });

  it("aturan memuat setiap siklus, status entri, kabupaten, dan komoditas aplikasi", () => {
    for (const siklus of SIKLUS_URUTAN)
      assert.equal(bacaPath(`/intervensi/${siklus}`)?.siklus, siklus);
    for (const status of Object.keys(STATUS_ENTRI))
      assert.equal(bacaPath(hrefHalaman("/data/harga", { status }))?.status, status);
    for (const { kode } of KABUPATEN)
      assert.equal(bacaPath(`/peta/${kode}`)?.wilayah, kode);
    for (const { kode } of KOMODITAS)
      assert.equal(bacaPath(`/prediksi/${kode}`)?.komoditas, kode);
  });
});

describe("ubahPath", () => {
  it("berpindah tab menutup objek, tetapi mempertahankan pilihan wilayah dan komoditas", () => {
    assert.equal(ubahPath("/data/kalender/p-1", { tab: "daftar" }), "/data/kalender/daftar");
    assert.equal(ubahPath("/peta/1174", { tab: "neraca" }), "/peta/neraca/1174");
    assert.equal(ubahPath("/prediksi/model/CBR-RWT", { tab: "proyeksi" }), "/prediksi/CBR-RWT");
    assert.equal(ubahPath("/data/kalender/daftar/p-1", { id: undefined }), "/data/kalender/daftar");
  });
});

describe("alihkanUrlLama", () => {
  it("param lama menjadi path; saringan lain tetap di query", () => {
    const kasus: [string, string][] = [
      ["/crawler?tab=siklus", "/crawler/siklus"],
      ["/crawler?tab=ngawur", "/crawler"],
      ["/crawler?tab=monitoring", "/crawler"],
      ["/crawler/monitoring", "/crawler"],
      ["/operasional?tab=harga&dari=2026-01-01", "/operasional/harga?dari=2026-01-01"],
      ["/pengguna?tab=matriks&status=AKTIF", "/pengguna/matriks?status=AKTIF"],
      ["/data/harga?status=DIAJUKAN", "/data/harga/diajukan"],
      ["/ews?id=EWS-2000", "/ews/EWS-2000"],
      ["/ews?severity=KRITIS", "/ews/kritis"],
      ["/prediksi?tab=evaluasi&komoditas=CBM-KRT", "/prediksi/evaluasi/CBM-KRT"],
      ["/prediksi/model/CBM-KRT", "/prediksi/model"],
      ["/data/indikator?id=BPS%3Antp", "/data/indikator/BPS:ntp"],
      ["/intervensi?siklus=tekanan&tab=tabel", "/intervensi/tekanan/tabel"],
      ["/peta?tab=neraca&wilayah=1174", "/peta/neraca/1174"],
      ["/prediksi?komoditas=CBR-RWT&wilayah=1174", "/prediksi/CBR-RWT/1174"],
      ["/prediksi/model?cycle_id=C1&tab=simulasi", "/prediksi/model?cycle_id=C1"],
      ["/policy-brief?susun=1", "/policy-brief/susun"],
      ["/audit?entitas=pengguna&entitas_id=u-1&hasil=GAGAL", "/audit/pengguna/u-1?hasil=GAGAL"],
    ];
    for (const [lama, baru] of kasus) {
      const u = new URL(lama, "http://x");
      assert.equal(alihkanUrlLama(u.pathname, u.search), baru, lama);
      const b = new URL(baru, "http://x");
      assert.equal(alihkanUrlLama(b.pathname, b.search), null, `tanpa putaran: ${baru}`);
    }
  });

  it("URL yang sudah benar, halaman lain, dan param autentikasi tidak disentuh", () => {
    for (const [p, q] of [
      ["/pengguna", "?status=AKTIF&page=2"],
      ["/audit", "?entitas_id=u-1"],
      ["/masuk", "?lanjut=%2Fcrawler%3Ftab%3Dsiklus"],
      ["/api/v1/ews", "?id=1&tab=x"],
      ["/lapangan/input", "?pasar=p&komoditas=CBM-KRT"],
      ["/crawler/tidak-ada", "?tab=siklus"],
    ])
      assert.equal(alihkanUrlLama(p, q), null, p + q);
  });
});

it("dasarHalaman mengikuti batas segmen", () => {
  assert.equal(dasarHalaman("/data/harga/diajukan"), "/data/harga");
  assert.equal(dasarHalaman("/petani"), "/petani");
  assert.equal(dasarHalaman("/master/pasar"), "/master/pasar");
});
