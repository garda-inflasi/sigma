import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { TugasKelola } from "@/lib/api/tugas-kelola";
import {
  bedaTugas,
  dariIsianWib,
  isianAwal,
  keIsianWib,
  periksaIsian,
} from "./form";

const asal: TugasKelola = {
  id: "7",
  judul: "Survei pagi",
  pasarId: "PSR-1",
  pasarNama: "Pasar 1",
  petugasId: "p-1",
  komoditas: ["BWM", "TLR"],
  tenggat: "2026-12-26T03:00:00+00:00",
  status: "BELUM",
  target: 2,
  terisi: 0,
  tipe: "KONSUMEN",
};
const KINI = Date.parse("2026-12-26T04:00:00Z");

describe("form tugas lapangan", () => {
  it("menampilkan dan membaca tenggat menurut WIB", () => {
    assert.equal(keIsianWib(asal.tenggat), "2026-12-26T10:00:00");
    assert.equal(keIsianWib("2026-12-26T20:00:00Z"), "2026-12-27T03:00:00");
    assert.equal(
      dariIsianWib("2026-12-26T10:00:00"),
      "2026-12-26T03:00:00.000Z",
    );
    assert.equal(dariIsianWib(""), null);
  });

  it("meminta semua isian, tetapi tenggat lama yang lewat boleh tetap", () => {
    const kosong = periksaIsian(isianAwal(null), null, KINI);
    assert.deepEqual(
      Object.keys(kosong).filter((k) => kosong[k as keyof typeof kosong]),
      ["judul", "pasar_id", "petugas_ids", "komoditas", "tenggat"],
    );
    const lama = isianAwal(asal);
    assert.equal(periksaIsian(lama, asal, KINI).tenggat, undefined);
    assert.match(periksaIsian(lama, null, KINI).tenggat!, /masa depan/);
  });

  it("hanya mengirim yang berubah", () => {
    const i = isianAwal(asal);
    assert.deepEqual(bedaTugas(asal, i), {});
    assert.deepEqual(
      bedaTugas(asal, {
        ...i,
        judul: " Survei siang ",
        petugas_ids: ["p-2"],
        tenggat: "2026-12-27T08:00:00",
      }),
      {
        judul: "Survei siang",
        petugas_id: "p-2",
        tenggat: "2026-12-27T01:00:00.000Z",
      },
    );
  });
});
