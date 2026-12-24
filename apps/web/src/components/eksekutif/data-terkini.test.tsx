import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { render } from "@testing-library/react";
import type { LampiranMl } from "@/lib/api/ml";
import { DataTerkini } from "./data-terkini";

const sumber = (dataset: string, lastAvailableDate: string | null) => ({
  dataset,
  lastAvailableDate,
});

describe("DataTerkini", () => {
  it("menyebut harga terbaru yang dilatih, bulan inflasi, dan waktu latih", () => {
    const lampiran = {
      siklus: { cycleTimestamp: "2026-12-25T00:12:00Z" },
      kesegaran: {
        sumber: [
          sumber("pihps_harga_pangan_harian", "2026-12-24"),
          sumber("sp2kp_kemendag_harian", "2026-12-23"),
          // Arsip yang tidak dilatih tidak ikut menentukan.
          sumber("sp2kp_harga_pasar_aceh", "2026-12-25"),
        ],
      },
    } as unknown as LampiranMl;
    const { container } = render(
      <DataTerkini lampiran={lampiran} inflasi="2026-11-01T12:00:00" />,
    );
    const teks = container.textContent ?? "";
    assert.match(teks, /Harga pangan sampai ?24 Des 2026/);
    assert.match(teks, /Inflasi BPS sampai ?Nov 2026/);
    assert.match(teks, /Model dilatih ?25 Des.* 07[.:]12 WIB/);
  });

  it("memesan tempat selama muatan pertama, tanpa teks", () => {
    const { container } = render(
      <DataTerkini lampiran={undefined} inflasi={undefined} memuat />,
    );
    assert.equal(container.textContent, "");
    assert.equal(container.firstElementChild?.children.length, 3);
  });

  it("tidak tampil bila belum ada yang bisa disebut", () => {
    const { container } = render(
      <DataTerkini lampiran={undefined} inflasi={undefined} />,
    );
    assert.equal(container.textContent, "");
  });
});
