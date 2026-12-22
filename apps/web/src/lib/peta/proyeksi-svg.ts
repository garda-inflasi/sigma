/**
 * Proyeksi GeoJSON batas kab/kota ke koordinat SVG untuk peta ringan tanpa Leaflet (ringkasan eksekutif).
 *
 * Proyeksi equirectangular dengan faktor cos(lintang tengah) — cukup akurat untuk satu provinsi — lalu dipaskan ke
 * lebar viewBox. Titik disederhanakan (jarak radial dalam piksel viewBox) dan dibulatkan 1 desimal, sehingga ±8.000
 * titik berkas asli menjadi beberapa ribu dan path tetap ringan untuk dianimasikan.
 */

type Posisi = GeoJSON.Position;

export interface WilayahSvg {
  kode: string;
  nama: string;
  /** Path SVG (`fill-rule: evenodd` untuk lubang). */
  d: string;
  /** Titik berat cincin terbesar, untuk denyut, cincin neraca, dan label. */
  cx: number;
  cy: number;
  /** Luas cincin terbesar (px²), untuk skala simbol. */
  luas: number;
}

export interface PetaSvg {
  lebar: number;
  tinggi: number;
  wilayah: WilayahSvg[];
  /** Parameter proyeksi, untuk memproyeksikan titik lain (mis. garis aliran) dengan cara yang sama. */
  proyeksi: {
    minLng: number;
    maxLat: number;
    kx: number;
    skala: number;
    padding: number;
  };
}

export interface OpsiProyeksi {
  lebar?: number;
  padding?: number;
  /** Jarak minimum antartitik berurutan (px viewBox). */
  toleransi?: number;
  /** Cincin lebih kecil dari ini (px²) dibuang, kecuali cincin terbesar wilayah itu. */
  luasMinimum?: number;
}

const bulat1 = (n: number) => Math.round(n * 10) / 10;

/** Semua cincin poligon (luar dan lubang) sebuah geometri. */
function cincinDari(g: GeoJSON.Geometry | null | undefined): Posisi[][] {
  if (!g) return [];
  if (g.type === "Polygon") return g.coordinates;
  if (g.type === "MultiPolygon") return g.coordinates.flat();
  return [];
}

/** Luas bertanda (shoelace) dan titik berat sebuah cincin. */
function luasDanPusat(titik: [number, number][]) {
  let a = 0;
  let cx = 0;
  let cy = 0;
  for (let i = 0, j = titik.length - 1; i < titik.length; j = i++) {
    const [x0, y0] = titik[j];
    const [x1, y1] = titik[i];
    const f = x0 * y1 - x1 * y0;
    a += f;
    cx += (x0 + x1) * f;
    cy += (y0 + y1) * f;
  }
  a /= 2;
  if (Math.abs(a) < 1e-9) {
    const n = Math.max(titik.length, 1);
    return {
      luas: 0,
      cx: titik.reduce((s, t) => s + t[0], 0) / n,
      cy: titik.reduce((s, t) => s + t[1], 0) / n,
    };
  }
  return { luas: Math.abs(a), cx: cx / (6 * a), cy: cy / (6 * a) };
}

/** Penyederhanaan jarak radial: titik yang terlalu dekat dengan titik sebelumnya dibuang. */
export function sederhanakan(
  titik: [number, number][],
  toleransi: number,
): [number, number][] {
  if (titik.length <= 3) return titik;
  const t2 = toleransi * toleransi;
  const hasil: [number, number][] = [titik[0]];
  let [px, py] = titik[0];
  for (let i = 1; i < titik.length - 1; i++) {
    const [x, y] = titik[i];
    if ((x - px) ** 2 + (y - py) ** 2 >= t2) {
      hasil.push(titik[i]);
      px = x;
      py = y;
    }
  }
  hasil.push(titik[titik.length - 1]);
  return hasil;
}

export function proyeksiKeSvg(
  fc: GeoJSON.FeatureCollection,
  {
    lebar = 1000,
    padding = 12,
    toleransi = 0.9,
    luasMinimum = 6,
  }: OpsiProyeksi = {},
): PetaSvg {
  let minLng = Infinity;
  let maxLng = -Infinity;
  let minLat = Infinity;
  let maxLat = -Infinity;
  for (const f of fc.features) {
    for (const cincin of cincinDari(f.geometry)) {
      for (const [lng, lat] of cincin) {
        if (lng < minLng) minLng = lng;
        if (lng > maxLng) maxLng = lng;
        if (lat < minLat) minLat = lat;
        if (lat > maxLat) maxLat = lat;
      }
    }
  }
  if (!Number.isFinite(minLng) || maxLng <= minLng || maxLat <= minLat) {
    return {
      lebar,
      tinggi: lebar / 2,
      wilayah: [],
      proyeksi: { minLng: 0, maxLat: 0, kx: 1, skala: 1, padding },
    };
  }

  const kx = Math.cos((((minLat + maxLat) / 2) * Math.PI) / 180);
  const skala = (lebar - 2 * padding) / ((maxLng - minLng) * kx);
  const tinggi = Math.ceil((maxLat - minLat) * skala + 2 * padding);
  const proyeksi = { minLng, maxLat, kx, skala, padding };
  const proj = (lng: number, lat: number): [number, number] => [
    padding + (lng - minLng) * kx * skala,
    padding + (maxLat - lat) * skala,
  ];

  const wilayah: WilayahSvg[] = [];
  for (const f of fc.features) {
    const kode = String(f.properties?.kode ?? "");
    if (!kode) continue;
    const nama = String(f.properties?.nama ?? kode);
    const cincin = cincinDari(f.geometry)
      .map((c) => {
        const titik = sederhanakan(
          c.map(([lng, lat]) => proj(lng, lat)),
          toleransi,
        ).map(([x, y]) => [bulat1(x), bulat1(y)] as [number, number]);
        return { titik, ...luasDanPusat(titik) };
      })
      .filter((c) => c.titik.length >= 4);
    if (cincin.length === 0) continue;
    const terbesar = cincin.reduce((a, b) => (b.luas > a.luas ? b : a));
    const d = cincin
      .filter((c) => c === terbesar || c.luas >= luasMinimum)
      .map((c) => `M${c.titik.map(([x, y]) => `${x} ${y}`).join("L")}Z`)
      .join("");
    wilayah.push({
      kode,
      nama,
      d,
      cx: bulat1(terbesar.cx),
      cy: bulat1(terbesar.cy),
      luas: Math.round(terbesar.luas),
    });
  }
  return { lebar, tinggi, wilayah, proyeksi };
}

/** Memproyeksikan satu titik `[lng, lat]` dengan parameter peta yang sama. */
export function proyeksikanTitik(
  peta: Pick<PetaSvg, "proyeksi">,
  lng: number,
  lat: number,
): [number, number] {
  const { minLng, maxLat, kx, skala, padding } = peta.proyeksi;
  return [
    bulat1(padding + (lng - minLng) * kx * skala),
    bulat1(padding + (maxLat - lat) * skala),
  ];
}
