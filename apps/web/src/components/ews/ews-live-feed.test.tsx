import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";
import { screen } from "@testing-library/react";
import { amplop, galatApi, pasangFetchPalsu, renderHalaman, type FetchPalsu } from "@/test/render";
import { EwsLiveFeed } from "./ews-live-feed";

let api: FetchPalsu;
afterEach(() => api?.pulihkan());

describe("EwsLiveFeed", () => {
  it("galat tidak pernah tampil sebagai 'semua alert sudah ditangani'", async () => {
    api = pasangFetchPalsu({ "GET /v1/ews": galatApi(500, "Gagal mengambil peringatan") });
    renderHalaman(<EwsLiveFeed />, { url: "/operasional" });

    assert.match((await screen.findByRole("alert")).textContent ?? "", /Peringatan dini gagal dimuat/);
    assert.equal(screen.queryByText("Semua alert sudah ditangani"), null);
  });

  it("tanpa alert aktif menyatakan semuanya sudah ditangani", async () => {
    api = pasangFetchPalsu({ "GET /v1/ews": amplop([]) });
    renderHalaman(<EwsLiveFeed />, { url: "/operasional" });

    assert.ok(await screen.findByText("Semua alert sudah ditangani"));
  });
});
