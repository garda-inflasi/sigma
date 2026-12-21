import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, within } from "@testing-library/react";
import { useState } from "react";
import type { JarakSpasialResult, OpsiRuteJalan, SegmenRute } from "@/lib/api/spasial-jarak";
import type { GarisUkurPeta } from "@/lib/peta/garis-rute";
import type { MarkerWilayah } from "@/lib/peta/aceh";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  renderHalaman,
  type FetchPalsu,
  type PermintaanFetch,
} from "@/test/render";
import { KalkulatorJarakPanel } from "./kalkulator-jarak";

const JARAK = "GET /v1/spasial/jarak";
const GANGGUAN = "GET /v1/spasial/gangguan-jalan";

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const wilayah = [
  { kode: "1171", nama: "Kota Banda Aceh", lat: 5.55, lng: 95.32 },
  { kode: "1172", nama: "Kota Sabang", lat: 5.89, lng: 95.32 },
].map((w) => ({
  ...w,
  delta: 0,
  komoditas: "",
  status: "normal",
  punyaPasar: true,
})) as MarkerWilayah[];

const opsi = (sisip: Partial<OpsiRuteJalan> = {}): OpsiRuteJalan => ({
  tipe: "Jalur Utama",
  ringkasan_jalan: "Jalan Banda Aceh Meulaboh",
  jarak_km: 239.6,
  durasi_menit: 304,
  risiko_food_loss: "TINGGI",
  terdampak_gangguan: false,
  geometry: { type: "LineString", coordinates: [[95.3, 5.5], [95.6, 4.8], [96.1, 4.1]] },
  ...sisip,
});

const jawaban = (sisip: Partial<JarakSpasialResult>): JarakSpasialResult => ({
  asal_lat: 5.55,
  asal_lng: 95.32,
  tujuan_lat: 5.89,
  tujuan_lng: 95.32,
  faktor_jalan: 1.3,
  jarak_lurus_km: 37.8,
  moda: "DARAT",
  sumber_rute: "VALHALLA_OSM",
  status_mesin: "TERHUBUNG",
  keterangan_sumber: "Jaringan jalan OpenStreetMap.",
  rute: [opsi()],
  rute_diblokir: null,
  segmen: [],
  gangguan_terkait: [],
  pasar_terdekat: [],
  cold_storage_terdekat: [],
  ...sisip,
});

let garis: GarisUkurPeta | null = null;
function Wadah() {
  const [idx, setIdx] = useState(0);
  return (
    <KalkulatorJarakPanel
      titikLain={[]}
      wilayah={wilayah}
      onChangeGaris={(g) => {
        garis = g;
      }}
      ruteTerpilihIdx={idx}
      onSelectRute={setIdx}
    />
  );
}

async function pilihBandaAcehSabang() {
  const { user } = renderHalaman(<Wadah />, { url: "/peta" });
  for (const [titik, nama] of [
    ["Titik asal", "Kota Banda Aceh"],
    ["Titik tujuan", "Kota Sabang"],
  ]) {
    await user.click(screen.getByRole("combobox", { name: titik }));
    await user.click(await screen.findByRole("option", { name: nama }));
    assert.equal(screen.getByRole("combobox", { name: titik }).textContent, nama);
  }
  return user;
}

describe("KalkulatorJarakPanel", () => {
  it("jalan tertutup: alasan, selisih, dan garis merah di samping pengalihan", async () => {
    api = pasangFetchPalsu({
      [GANGGUAN]: amplop([]),
      [JARAK]: amplop(
        jawaban({
          jalur_utama_diblokir: true,
          status_alternatif: "TERSEDIA",
          alasan_dampak: "Longsor Geurutee (longsor, tutup total)",
          delta_km: 63,
          delta_menit: 70,
          rute: [opsi({ tipe: "Jalur Pengalihan", jarak_km: 302.6, durasi_menit: 374, selisih_km: 63, selisih_menit: 70 })],
          rute_diblokir: opsi({ tipe: "Jalur Terdampak", terdampak_gangguan: true }),
        }),
      ),
    });
    await pilihBandaAcehSabang();

    const pesan = (await screen.findByText("Jalur utama terblokir, rute dialihkan")).closest("[role=status]")!;
    assert.match(pesan.textContent ?? "", /Longsor Geurutee/);
    assert.match(pesan.textContent ?? "", /\+63 km, \+1 jam 10 mnt/);
    assert.deepEqual(garis?.garis.map((g) => g.jenis), ["terblokir", "pengalihan"]);
  });

  it("jalan tertutup tanpa pengganti dinyatakan terus terang", async () => {
    api = pasangFetchPalsu({
      [GANGGUAN]: amplop([]),
      [JARAK]: amplop(
        jawaban({
          jalur_utama_diblokir: true,
          status_alternatif: "TIDAK_ADA",
          pesan_alternatif: "Tidak ada jalan lain yang menghindari titik gangguan.",
          rute: [],
          rute_diblokir: opsi({ tipe: "Jalur Terdampak" }),
        }),
      ),
    });
    await pilihBandaAcehSabang();

    assert.ok(await screen.findByText("Jalur utama terblokir dan tidak ada jalur lain"));
    assert.ok(screen.getByText("Tidak ada jalan lain yang menghindari titik gangguan."));
    assert.equal(screen.queryByText(/Waktu tempuh/), null);
    assert.equal(garis?.label, "Tidak ada jalur terbuka");
  });

  it("beda pulau: ruas, rincian waktu, dan angka perkiraan dengan sumbernya", async () => {
    const ruas = (sisip: Partial<SegmenRute>): SegmenRute => ({
      urutan: 1,
      moda: "DARAT",
      dari: "KOTA BANDA ACEH",
      ke: "Pelabuhan Ulee Lheue",
      jarak_km: 6.5,
      durasi_menit: 12,
      sumber: "VALHALLA_OSM",
      ringkasan: "Jalan Sultan Iskandar Muda",
      dialihkan: false,
      terblokir: false,
      geometry: { type: "LineString", coordinates: [[95.32, 5.55], [95.29, 5.56]] },
      ...sisip,
    });
    api = pasangFetchPalsu({
      [GANGGUAN]: amplop([]),
      [JARAK]: amplop(
        jawaban({
          moda: "MULTIMODA",
          rute: [opsi({ jarak_km: 53.3, durasi_menit: 273 })],
          segmen: [
            ruas({}),
            ruas({
              urutan: 2,
              moda: "LAUT",
              dari: "Pelabuhan Ulee Lheue",
              ke: "Pelabuhan Balohan",
              jarak_km: 33.3,
              durasi_menit: 120,
              sumber: "DATA_PENYEBERANGAN",
              penyeberangan: {
                kode: "ULEE-LHEUE--BALOHAN",
                nama_kapal: "KMP BRR",
                jenis_kapal: "RORO",
                waktu_tunggu_menit: 60,
                waktu_bongkar_muat_menit: 60,
                frekuensi_harian: 4,
                jeda_jadwal_jam: 6,
                kolom_estimasi: ["waktu_tunggu_pelabuhan_menit"],
                sumber: "https://contoh.test/pergub",
                keterangan: "Pergub Aceh 08/2020",
              },
            }),
            ruas({ urutan: 3, dari: "Pelabuhan Balohan", ke: "KOTA SABANG", durasi_menit: 21 }),
          ],
          rincian_waktu: {
            darat_asal_menit: 12,
            tunggu_menit: 60,
            layar_menit: 120,
            bongkar_muat_menit: 60,
            darat_antara_menit: 0,
            darat_tujuan_menit: 21,
            total_menit: 273,
          },
        }),
      ),
    });
    await pilihBandaAcehSabang();

    const daftar = await screen.findByRole("list", { name: "Ruas perjalanan" });
    const isi = within(daftar).getAllByRole("listitem");
    assert.equal(isi.length, 3);
    assert.match(isi[0].textContent ?? "", /Kota Banda Aceh → Pelabuhan Ulee Lheue/);
    assert.match(isi[1].textContent ?? "", /sekitar 4 kali sehari/);
    assert.match(isi[1].textContent ?? "", /Angka perkiraan: waktu tunggu/);
    assert.equal(within(isi[1]).getByRole("link").getAttribute("href"), "https://contoh.test/pergub");
    const waktu = screen.getByLabelText("Rincian waktu").textContent ?? "";
    for (const teks of ["Berlayar2 jam", "Bongkar muat1 jam", "Total4 jam 33 mnt"])
      assert.ok(waktu.includes(teks), teks);
    assert.deepEqual(garis?.garis.map((g) => g.jenis), ["utama", "laut", "utama"]);
  });

  it("mesin rute mati: angka disebut perkiraan dan garisnya bukan garis jalan", async () => {
    api = pasangFetchPalsu({
      [GANGGUAN]: amplop([]),
      [JARAK]: amplop(
        jawaban({
          sumber_rute: "ESTIMASI_HAVERSINE",
          status_mesin: "TIDAK_MERESPONS",
          keterangan_sumber: "Mesin rute tidak merespons; garis lurus, bukan jalan sebenarnya.",
        }),
      ),
    });
    await pilihBandaAcehSabang();

    assert.ok(await screen.findByText(/bukan jalan sebenarnya/));
    assert.ok(screen.getByText("Perkiraan garis lurus"));
    assert.deepEqual(garis?.garis.map((g) => g.jenis), ["estimasi"]);
  });

  it("galat server: pesan dengan tombol coba lagi, lalu rute tampil", async () => {
    let panggilan = 0;
    api = pasangFetchPalsu({
      [GANGGUAN]: amplop([]),
      // Permintaan pertama tanpa tujuan hanya mencari fasilitas terdekat.
      [JARAK]: (req: PermintaanFetch) =>
        req.query.has("tujuan_lat") && ++panggilan === 1
          ? galatApi(400, "Koordinat di luar Aceh")
          : amplop(jawaban({})),
    });
    const user = await pilihBandaAcehSabang();

    assert.match((await screen.findByRole("alert")).textContent ?? "", /Koordinat di luar Aceh/);
    assert.match(garis?.label ?? "", /^Rute gagal dihitung/);
    await user.click(screen.getByRole("button", { name: "Coba lagi" }));
    assert.ok(await screen.findByText("Jaringan jalan OpenStreetMap"));
    assert.deepEqual(garis?.garis.map((g) => g.jenis), ["utama"]);
  });
});
