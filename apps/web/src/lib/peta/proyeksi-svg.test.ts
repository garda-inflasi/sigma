import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, it } from "node:test";
import { proyeksiKeSvg, proyeksikanTitik, sederhanakan } from "./proyeksi-svg";

const fc = JSON.parse(
  readFileSync(
    join(process.cwd(), "public/geojson/aceh-kabupaten.geojson"),
    "utf8",
  ),
) as GeoJSON.FeatureCollection;

const jumlahTitikAsli = fc.features.reduce((s, f) => {
  const g = f.geometry as GeoJSON.Polygon | GeoJSON.MultiPolygon;
  const cincin = g.type === "Polygon" ? g.coordinates : g.coordinates.flat();
  return s + cincin.reduce((n, c) => n + c.length, 0);
}, 0);

describe("proyeksiKeSvg", () => {
  const peta = proyeksiKeSvg(fc);

  it("memproyeksikan 23 kab/kota ke dalam viewBox", () => {
    assert.equal(peta.wilayah.length, 23);
    assert.equal(peta.lebar, 1000);
    // Aceh lebih lebar daripada tinggi (±3,3° bujur × ±4,1° lintang, dikali cos lintang).
    assert.ok(peta.tinggi > 900 && peta.tinggi < 1400, `tinggi ${peta.tinggi}`);
    for (const w of peta.wilayah) {
      assert.match(w.d, /^M[\d.]+ [\d.]+L/);
      assert.ok(w.d.endsWith("Z"));
      assert.ok(
        w.cx >= 0 && w.cx <= peta.lebar && w.cy >= 0 && w.cy <= peta.tinggi,
        w.kode,
      );
      const angka = w.d.match(/-?[\d.]+/g)!.map(Number);
      assert.ok(
        angka.every((n) => n >= 0 && n <= Math.max(peta.lebar, peta.tinggi)),
        w.kode,
      );
    }
  });

  it("menyederhanakan titik dan membulatkan koordinat", () => {
    const titik = peta.wilayah.reduce(
      (s, w) => s + (w.d.match(/[ML]/g)?.length ?? 0),
      0,
    );
    assert.ok(
      titik < jumlahTitikAsli * 0.8,
      `${titik} dari ${jumlahTitikAsli}`,
    );
    assert.ok(
      peta.wilayah.every((w) => !/\.\d{2,}/.test(w.d)),
      "maksimal 1 desimal",
    );
  });

  it("titik berat jatuh di tempatnya: Banda Aceh di ujung utara, Simeulue di selatan dan barat Singkil", () => {
    const banda = peta.wilayah.find((w) => w.kode === "1171")!;
    const simeulue = peta.wilayah.find((w) => w.kode === "1101")!;
    const [bx, by] = proyeksikanTitik(peta, 95.32, 5.55);
    assert.ok(Math.hypot(banda.cx - bx, banda.cy - by) < 30);
    const singkil = peta.wilayah.find((w) => w.kode === "1102")!;
    assert.ok(simeulue.cy > banda.cy && simeulue.cx < singkil.cx);
  });

  it("koleksi kosong atau rusak tidak melempar galat", () => {
    assert.deepEqual(
      proyeksiKeSvg({ type: "FeatureCollection", features: [] }).wilayah,
      [],
    );
  });
});

describe("sederhanakan", () => {
  it("membuang titik yang terlalu dekat tetapi mempertahankan titik awal dan akhir", () => {
    const hasil = sederhanakan(
      [
        [0, 0],
        [0.1, 0],
        [0.2, 0],
        [5, 0],
        [5, 5],
        [0, 0],
      ],
      1,
    );
    assert.deepEqual(hasil, [
      [0, 0],
      [5, 0],
      [5, 5],
      [0, 0],
    ]);
  });
});
