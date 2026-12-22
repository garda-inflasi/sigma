import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import {
  VERSI_UI_TERSIMPAN,
  defaultLingkunganData,
  migrasiUiTersimpan,
} from "./ui-store";

const asli = process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV;
afterEach(() => {
  if (asli === undefined) delete process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV;
  else process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV = asli;
});

describe("defaultLingkunganData", () => {
  it("bawaan Prod (Real) bila variabel tidak dipasang", () => {
    delete process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV;
    assert.equal(defaultLingkunganData(), "prod");
  });

  it("Staging hanya bila build memasang NEXT_PUBLIC_DEFAULT_DATA_ENV=staging", () => {
    process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV = "staging";
    assert.equal(defaultLingkunganData(), "staging");
  });

  it("nilai lain (prod, kosong, salah ketik) tetap Prod", () => {
    for (const v of ["prod", "", "STAGING", "demo"]) {
      process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV = v;
      assert.equal(defaultLingkunganData(), "prod", v);
    }
  });
});

describe("migrasiUiTersimpan", () => {
  it("versi simpanan dinaikkan ke 1", () => {
    assert.equal(VERSI_UI_TERSIMPAN, 1);
  });

  it("simpanan versi 0 yang berisi staging diatur ulang ke bawaan; sidebar dipertahankan", () => {
    delete process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV;
    assert.deepEqual(
      migrasiUiTersimpan({ sidebarCollapsed: true, lingkunganData: "staging" }, 0),
      { sidebarCollapsed: true, lingkunganData: "prod" },
    );
    assert.deepEqual(
      migrasiUiTersimpan({ sidebarCollapsed: false, lingkunganData: "prod" }, 0),
      { sidebarCollapsed: false, lingkunganData: "prod" },
    );
  });

  it("build Staging: simpanan versi 0 diatur ulang ke staging", () => {
    process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV = "staging";
    assert.deepEqual(
      migrasiUiTersimpan({ sidebarCollapsed: true, lingkunganData: "prod" }, 0),
      { sidebarCollapsed: true, lingkunganData: "staging" },
    );
  });

  it("simpanan rusak atau kosong jatuh ke nilai aman", () => {
    delete process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV;
    for (const rusak of [null, undefined, "teks", 42, { sidebarCollapsed: "ya", lingkunganData: "uat" }]) {
      assert.deepEqual(migrasiUiTersimpan(rusak, 0), {
        sidebarCollapsed: false,
        lingkunganData: "prod",
      });
    }
  });

  it("pilihan eksplisit di versi terkini tidak disentuh", () => {
    delete process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV;
    assert.deepEqual(
      migrasiUiTersimpan({ sidebarCollapsed: true, lingkunganData: "staging" }, 1),
      { sidebarCollapsed: true, lingkunganData: "staging" },
    );
  });
});
