import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen, waitFor } from "@testing-library/react";
import { contohPeristiwa } from "@/lib/kalender/__contoh";
import {
  amplop,
  galatApi,
  pasangFetchPalsu,
  penggunaSesi,
  renderHalaman,
  type FetchPalsu,
} from "@/test/render";
import {
  LegendaPenanda,
  elemenPenanda,
  susunPenanda,
  usePenandaKalender,
} from "./penanda-grafik";

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

const TANGGAL = ["2026-12-20", "2026-12-01"];
function Uji() {
  const penanda = usePenandaKalender(TANGGAL, "1171");
  return (
    <>
      <p>grafik</p>
      <LegendaPenanda penanda={penanda} />
    </>
  );
}

describe("penanda Kalender Aceh di grafik", () => {
  it("hanya yang disetujui, dipotong ke rentang grafik, bernomor menurut tanggal", () => {
    const p = susunPenanda(
      [
        contohPeristiwa({ id: "b" }),
        contohPeristiwa({
          id: "a",
          tanggal_mulai: "2026-11-01",
          tanggal_selesai: null,
        }),
        contohPeristiwa({ id: "c", status: "DRAF" }),
        contohPeristiwa({
          id: "d",
          tanggal_mulai: "2027-01-01",
          tanggal_selesai: "2027-01-01",
        }),
      ],
      "2026-12-01",
      "2026-12-20",
    );
    assert.deepEqual(
      p.map((x) => [x.nomor, x.id, x.dari, x.sampai]),
      [
        [1, "a", "2026-12-01", "2026-12-20"],
        [2, "b", "2026-12-10", "2026-12-11"],
      ],
    );
    assert.equal(
      elemenPenanda({ items: p, gagal: false }, Date.parse).length,
      2,
    );
  });

  it("meminta rentang grafik dan kabupaten terpilih", async () => {
    api = pasangFetchPalsu({
      "GET /v1/kalender": amplop([contohPeristiwa()]),
    });
    renderHalaman(<Uji />);
    assert.ok(await screen.findByText(/Peristiwa uji/));
    const q = api.ke("GET", "/v1/kalender")[0].query;
    assert.deepEqual(
      [q.get("dari"), q.get("sampai"), q.get("kabupaten"), q.get("status")],
      ["2026-12-01", "2026-12-20", "1171", "DISETUJUI"],
    );
  });

  it("gagal dimuat: grafik tetap ada dengan keterangan", async () => {
    api = pasangFetchPalsu({ "GET /v1/kalender": galatApi(500, "rusak") });
    renderHalaman(<Uji />);
    assert.ok(await screen.findByText(/tidak dapat dimuat/));
    assert.ok(screen.getByText("grafik"));
  });

  it("tanpa izin kalender.lihat tidak ada permintaan", async () => {
    api = pasangFetchPalsu({});
    renderHalaman(<Uji />, { sesi: penggunaSesi({ permissions: ["prediksi.lihat"] }) });
    await waitFor(() => assert.ok(screen.getByText("grafik")));
    assert.equal(api.panggilan.length, 0);
    assert.equal(screen.queryByRole("list"), null);
  });
});
