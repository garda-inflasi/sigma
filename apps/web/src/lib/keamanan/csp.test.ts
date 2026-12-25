import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { NextRequest } from "next/server";
import { middleware } from "@/middleware";
import { susunCsp } from "./csp";

const naskah = (csp: string) => csp.split("; ").find((d) => d.startsWith("script-src"))!;

describe("Content-Security-Policy", () => {
  it("produksi: skrip hanya dari origin sendiri atau dengan nonce", () => {
    assert.equal(naskah(susunCsp("abc", false)), "script-src 'self' 'nonce-abc'");
  });

  it("eval hanya untuk next dev", () => {
    assert.match(naskah(susunCsp("abc", true)), /'unsafe-eval'/);
    assert.doesNotMatch(susunCsp("abc", false), /unsafe-eval/);
  });

  it("halaman mendapat nonce baru tiap permintaan, diteruskan ke server, dan nonce kiriman klien diabaikan", () => {
    const minta = () =>
      middleware(new NextRequest("http://localhost/masuk", { headers: { "x-nonce": "dari-klien" } }));
    const [a, b] = [minta(), minta()];
    const nonce = a.headers.get("x-middleware-request-x-nonce")!;
    assert.match(nonce, /^[A-Za-z0-9+/]{22}==$/);
    assert.ok(a.headers.get("content-security-policy")!.includes(`'nonce-${nonce}'`));
    assert.notEqual(nonce, b.headers.get("x-middleware-request-x-nonce"));
  });
});
