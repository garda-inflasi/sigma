import assert from "node:assert/strict";
import { afterEach, beforeEach, describe, it, mock } from "node:test";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { act, cleanup, render } from "@testing-library/react";
import { PenyegarHari } from "./penyegar-hari";
import { WaktuRelatif } from "./waktu-relatif";

const MENIT = 60_000;
const maju = (ms: number) =>
  act(async () => {
    mock.timers.tick(ms);
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });

describe("waktu yang ikut berjalan", () => {
  beforeEach(() => {
    // 24 Des 2026 23.58 WIB
    mock.timers.enable({ apis: ["setTimeout", "Date"], now: new Date("2026-12-24T16:58:00Z") });
  });
  afterEach(() => {
    cleanup();
    mock.timers.reset();
  });

  it("memperbarui teks relatif tanpa data baru", async () => {
    const { container } = render(<WaktuRelatif waktu="2026-12-24T16:57:00Z" />);
    assert.match(container.textContent ?? "", /^1 menit/);
    for (let i = 0; i < 4; i++) await maju(MENIT);
    assert.match(container.textContent ?? "", /^5 menit/);
  });

  it("mengambil ulang data tepat saat hari WIB berganti, sekali saja", async () => {
    const ambil = mock.fn(async () => "x");
    function Isi() {
      useQuery({ queryKey: ["x"], queryFn: ambil, staleTime: Infinity });
      return null;
    }
    const qc = new QueryClient();
    render(
      <QueryClientProvider client={qc}>
        <PenyegarHari />
        <Isi />
      </QueryClientProvider>,
    );
    await maju(MENIT);
    assert.equal(ambil.mock.callCount(), 1);
    await maju(MENIT);
    await maju(1);
    assert.equal(ambil.mock.callCount(), 2);
    for (let i = 0; i < 5; i++) await maju(MENIT);
    assert.equal(ambil.mock.callCount(), 2);
    qc.clear();
  });

  it("menyesuaikan diri saat tab dibuka lagi setelah laptop tidur", async () => {
    const { container } = render(<WaktuRelatif waktu="2026-12-24T16:57:00Z" />);
    mock.timers.setTime(new Date("2026-12-25T01:57:00Z").getTime());
    act(() => void document.dispatchEvent(new Event("visibilitychange")));
    assert.match(container.textContent ?? "", /^9 jam/);
  });
});
