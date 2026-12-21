import assert from "node:assert/strict";
import { test } from "node:test";
import { render, screen } from "@testing-library/react";
import TrenMiniChart from "./tren-mini-chart";

test("gagal memuat tren tidak disamakan dengan belum ada data", () => {
  const { rerender } = render(<TrenMiniChart data={undefined} isLoading={false} error={new Error("putus")} />);
  assert.ok(screen.getByText("Tren harga gagal dimuat"));
  assert.equal(screen.queryByText("Belum ada data tren tervalidasi"), null);

  rerender(<TrenMiniChart data={[]} isLoading={false} />);
  assert.ok(screen.getByText("Belum ada data tren tervalidasi"));
});
