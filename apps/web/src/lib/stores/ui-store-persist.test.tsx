/**
 * Rehidrasi `garda-ui` dari localStorage (happy-dom): simpanan lama tanpa versi diatur ulang ke Prod (Real) sekali,
 * lalu pilihan eksplisit pengguna tetap bertahan antarmuat.
 */
import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";
import { getLingkunganData, useUi } from "./ui-store";

const KUNCI = "garda-ui";
const bacaSimpanan = () =>
  JSON.parse(window.localStorage.getItem(KUNCI) ?? "null") as {
    state: { sidebarCollapsed: boolean; lingkunganData: string };
    version: number;
  } | null;

beforeEach(() => {
  delete process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV;
  window.localStorage.clear();
  useUi.setState({ sidebarCollapsed: false, lingkunganData: "prod" });
});

describe("persist garda-ui", () => {
  it("state awal tanpa simpanan memakai Prod (Real)", async () => {
    await useUi.persist.rehydrate();
    assert.equal(useUi.getState().lingkunganData, "prod");
    assert.equal(getLingkunganData(), "prod");
  });

  it("simpanan versi 0 berisi staging dimigrasikan ke prod sekali; sidebar tetap", async () => {
    window.localStorage.setItem(
      KUNCI,
      JSON.stringify({ state: { sidebarCollapsed: true, lingkunganData: "staging" }, version: 0 }),
    );
    await useUi.persist.rehydrate();

    assert.equal(useUi.getState().lingkunganData, "prod");
    assert.equal(useUi.getState().sidebarCollapsed, true);
    assert.equal(getLingkunganData(), "prod");
    // Hasil migrasi langsung ditulis ulang dengan versi baru, jadi migrasi tidak berulang.
    assert.deepEqual(bacaSimpanan(), {
      state: { sidebarCollapsed: true, lingkunganData: "prod" },
      version: 1,
    });
  });

  it("pilihan Staging sesudah migrasi tersimpan dan bertahan saat dimuat ulang", async () => {
    window.localStorage.setItem(
      KUNCI,
      JSON.stringify({ state: { sidebarCollapsed: false, lingkunganData: "staging" }, version: 0 }),
    );
    await useUi.persist.rehydrate();
    assert.equal(useUi.getState().lingkunganData, "prod");

    useUi.getState().setLingkunganData("staging");
    assert.deepEqual(bacaSimpanan()?.state.lingkunganData, "staging");
    assert.equal(bacaSimpanan()?.version, 1);

    // Muat ulang: state memori kembali ke bawaan, lalu rehidrasi membaca pilihan tersimpan.
    useUi.setState({ lingkunganData: "prod" });
    window.localStorage.setItem(
      KUNCI,
      JSON.stringify({ state: { sidebarCollapsed: false, lingkunganData: "staging" }, version: 1 }),
    );
    await useUi.persist.rehydrate();
    assert.equal(useUi.getState().lingkunganData, "staging");
    assert.equal(getLingkunganData(), "staging");
  });
});
