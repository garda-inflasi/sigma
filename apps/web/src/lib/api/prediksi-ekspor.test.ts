import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  namaBerkasProyeksi,
  unduhProyeksiCsv,
  urlEksporProyeksi,
} from "./prediksi-ekspor";

describe("namaBerkasProyeksi", () => {
  it("memakai kode komoditas", () => {
    assert.equal(namaBerkasProyeksi("CBM-KRT"), "proyeksi_CBM-KRT.csv");
  });
});

describe("urlEksporProyeksi", () => {
  it("membawa kab/kota terpilih bila ada", () => {
    assert.match(
      urlEksporProyeksi("CBM-KRT"),
      /\/v1\/prediksi\/CBM-KRT\/export$/,
    );
    assert.match(
      urlEksporProyeksi("CBM-KRT", "1174"),
      /\/v1\/prediksi\/CBM-KRT\/export\?kabupaten=1174$/,
    );
  });
});

describe("unduhProyeksiCsv", () => {
  it("menolak dengan pesan jelas saat tanpa backend (mode mock)", async () => {
    await assert.rejects(unduhProyeksiCsv("CBM-KRT"), /backend/);
  });
});
