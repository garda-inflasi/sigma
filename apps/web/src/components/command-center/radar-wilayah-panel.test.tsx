import assert from "node:assert/strict";
import { test } from "node:test";
import { render, screen } from "@testing-library/react";
import type { MarkerWilayah } from "@/lib/peta/aceh";
import { RadarWilayahPanel } from "./radar-wilayah-panel";

const wilayah = (kode: string, nama: string, status: MarkerWilayah["status"], komoditas = ""): MarkerWilayah => ({
  kode,
  nama,
  lat: 5,
  lng: 96,
  delta: status === "defisit" ? 21.4 : 0,
  komoditas,
  status,
  punyaPasar: true,
});

test("wilayah tanpa neraca disebut belum ada data, bukan stabil 0,0%", () => {
  render(
    <RadarWilayahPanel
      markers={[wilayah("1101", "Kab. Simeulue", "tanpa_data"), wilayah("1171", "Kota Banda Aceh", "defisit", "Cabai merah keriting")]}
      onSelectKab={() => {}}
    />,
  );

  const baris = screen.getAllByRole("button").map((b) => b.textContent);
  assert.deepEqual(baris, ["Kota Banda AcehCabai merah keriting+21,4%", "Kab. SimeulueBelum ada data–"]);
});
