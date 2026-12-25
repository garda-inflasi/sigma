// Harus sebelum modul Next lain: memasang AsyncLocalStorage global yang dibutuhkan penyimpanan permintaan Next.
import { denganCookie } from "./request-scope-testing";
import assert from "node:assert/strict";
import { afterEach, before, beforeEach, describe, it } from "node:test";
import { NextRequest } from "next/server";
import { ACCESS_COOKIE, CSRF_COOKIE } from "./cookie-policy";

const COOKIE = `${ACCESS_COOKIE}=jwt-akses; ${CSRF_COOKIE}=csrf-1`;
const fetchAsli = globalThis.fetch;
let teruskanAdmin: (typeof import("./admin-api"))["teruskanAdmin"];
let userApi: (typeof import("./api-client"))["userApi"];
let panggilan: { url: string; headers: Headers; body: unknown }[] = [];

before(async () => {
  process.env.GO_API_BASE_URL = "http://go.test/v1";
  ({ teruskanAdmin } = await import("./admin-api"));
  ({ userApi } = await import("./api-client"));
});
beforeEach(() => {
  process.env.ADMIN_CLIENT_KEY = "kunci-uji";
  delete process.env.APP_ALLOWED_ORIGINS;
  panggilan = [];
  globalThis.fetch = (async (url: string, init: RequestInit) => {
    panggilan.push({ url, headers: new Headers(init.headers), body: init.body });
    return Response.json({ code: "200", message: "OK", data: { items: [] } }, { headers: { "X-Rahasia": "1" } });
  }) as typeof fetch;
});
afterEach(() => {
  globalThis.fetch = fetchAsli;
  delete process.env.ADMIN_CLIENT_KEY;
});

function minta(jalur: string[], metode = "GET", headers: Record<string, string> = {}, cookie = COOKIE) {
  const request = new NextRequest(`http://localhost/api/admin/v1/${jalur.join("/")}?limit=2`, {
    method: metode,
    headers: { host: "localhost", cookie, ...headers },
    ...(metode === "GET" ? {} : { body: '{"nama":"x"}' }),
  });
  return denganCookie(cookie, () => teruskanAdmin(request, jalur));
}

describe("penerus rute admin", () => {
  it("menyertakan kunci klien dan token, lalu meneruskan jawaban tanpa membocorkan kunci", async () => {
    const res = await minta(["audit", "a/b"]);
    assert.equal(res.status, 200);
    assert.deepEqual(await res.json(), { code: "200", message: "OK", data: { items: [] } });
    assert.equal(res.headers.get("x-rahasia"), null);
    assert.equal(res.headers.get("x-client-key"), null);
    assert.equal(panggilan[0].url, "http://go.test/v1/audit/a%2Fb?limit=2");
    assert.equal(panggilan[0].headers.get("x-client-key"), "kunci-uji");
    assert.equal(panggilan[0].headers.get("authorization"), "Bearer jwt-akses");
  });

  it("menolak rute di luar audit dan master langsung", async () => {
    for (const jalur of [["users"], ["master", "komoditas"], ["audit", "..", "users"], ["audit-lain"]]) {
      assert.equal((await minta(jalur)).status, 404, jalur.join("/"));
    }
    assert.equal(panggilan.length, 0);
  });

  it("penulisan wajib ber-CSRF dan semua permintaan wajib ber-sesi", async () => {
    const jalur = ["master", "langsung", "pasar"];
    assert.equal((await minta(jalur, "POST")).status, 403);
    assert.equal((await minta(jalur, "GET", {}, "")).status, 401);
    assert.equal(panggilan.length, 0);
    const res = await minta(jalur, "POST", { "x-csrf-token": "csrf-1", origin: "http://localhost" });
    assert.equal(res.status, 200);
    assert.equal(panggilan[0].body, '{"nama":"x"}');
  });
});

describe("klien API BFF", () => {
  it("mengirim kunci klien; tanpa setelan tidak ada header-nya", async () => {
    await userApi.list("tok");
    delete process.env.ADMIN_CLIENT_KEY;
    await userApi.list("tok");
    assert.deepEqual(panggilan.map((p) => p.headers.get("x-client-key")), ["kunci-uji", null]);
  });
});
