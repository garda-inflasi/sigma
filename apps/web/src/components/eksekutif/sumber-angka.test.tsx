import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { render, screen } from "@testing-library/react";
import { LABEL_SUMBER_ANGKA, toRingkasanEksekutif } from "@/lib/api/eksekutif";
import type { RingkasanEksekutif } from "@/lib/data/types";
import { FiscalSpace } from "./fiscal-space";
import { FoodBalance } from "./food-balance";
import { InflationHero } from "./inflation-hero";

const fiskal = (sumber: NonNullable<RingkasanEksekutif["fiskal"]>["sumber"]): NonNullable<RingkasanEksekutif["fiskal"]> => ({
  sumber,
  pagu: 1_000_000_000,
  realisasi: 400_000_000,
  skor: 72,
  status: "MEMADAI",
  perTanggal: "2026-12-15T12:00:00",
  instrumen: [{ nama: "Operasi pasar murah", pagu: 1_000_000_000, realisasi: 400_000_000 }],
});

const inflasi = (sumber: NonNullable<RingkasanEksekutif["inflasi"]>["sumber"]): NonNullable<RingkasanEksekutif["inflasi"]> => ({
  periode: "2026-11-01T12:00:00",
  sumber,
  diimporPada: "2026-12-20T09:00:00Z",
  yoy: 2.14,
  mtm: 0.31,
  ytd: 1.97,
  sasaran: { bawah: 1.5, atas: 3.5 },
  seri: [{ bulan: "2026-11-01T12:00:00", yoy: 2.14 }],
  penyumbang: [],
});

describe("label sumber angka resmi", () => {
  it("DINAS dan BPKA dikenali, bukan dijatuhkan ke DEMO", () => {
    assert.equal(LABEL_SUMBER_ANGKA.DINAS, "Dinas Pangan / Distanbun Aceh");
    assert.equal(LABEL_SUMBER_ANGKA.BPKA, "BPKA Aceh");
    assert.equal(LABEL_SUMBER_ANGKA.DJPB, "Kanwil DJPb");
    const r = toRingkasanEksekutif({
      demo: false,
      inflasi: null,
      neraca: { periode: "2026-11-01", sumber: "DINAS", items: [] },
      fiskal: {
        sumber: "BPKA",
        per_tanggal: "2026-12-15",
        pagu: 10,
        realisasi: 5,
        skor: 50,
        status: "TERBATAS",
        instrumen: [],
      },
      ews: {},
      intervensi: {},
      siklus_dominan: "normal",
    });
    assert.equal(r.neraca?.sumber, "DINAS");
    assert.equal(r.fiskal?.sumber, "BPKA");
  });

  it("ruang fiskal berlabel sesuai sumbernya", () => {
    const { rerender } = render(<FiscalSpace data={fiskal("BPKA")} />);
    assert.ok(screen.getByText("BPKA Aceh, per 15 Des 2026"));
    rerender(<FiscalSpace data={fiskal("DJPB")} />);
    assert.ok(screen.getByText("Kanwil DJPb, per 15 Des 2026"));
    rerender(<FiscalSpace data={fiskal("DEMO")} />);
    assert.ok(screen.getByText("Data demo, per 15 Des 2026"));
  });

  it("neraca pangan dan hero inflasi memakai nama sumber", () => {
    render(<FoodBalance data={[]} sumber="DINAS" />);
    assert.ok(
      screen.getByText("Produksi terhadap kebutuhan bulanan provinsi, Dinas Pangan / Distanbun Aceh"),
    );
    render(<InflationHero data={inflasi("BI")} />);
    assert.ok(screen.getByText(/^BI, diimpor 20 Des 2026/));
  });
});
