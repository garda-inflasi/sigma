import assert from "node:assert/strict";
import { afterEach, before, describe, it } from "node:test";
import { NextRequest } from "next/server";

type Rute = { POST: (r: NextRequest) => Promise<Response> };
let mulai: Rute;
let selesai: Rute;

before(async () => {
  process.env.GO_API_BASE_URL = "http://go.test/v1";
  mulai = await import("@/app/api/auth/passkey/masuk/mulai/route");
  selesai = await import("@/app/api/auth/passkey/masuk/selesai/route");
});

const fetchAsli = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = fetchAsli;
});

const permintaan = (ip: string, isi: unknown, cookie = "") =>
  new NextRequest("http://localhost/api/auth/passkey/masuk", {
    method: "POST",
    headers: { "x-forwarded-for": ip, "content-type": "application/json", cookie },
    body: JSON.stringify(isi),
  });

function jawabApi(status: number, isi: unknown) {
  const kiriman: unknown[] = [];
  globalThis.fetch = (async (_: unknown, init?: RequestInit) => {
    kiriman.push(JSON.parse(String(init?.body)));
    return Response.json(isi, { status });
  }) as typeof fetch;
  return kiriman;
}

describe("BFF passkey: masuk", () => {
  it("tantangan hanya ada di cookie httpOnly, tidak di isi jawaban", async () => {
    jawabApi(200, {
      code: "200",
      data: { tantangan: "rahasia-1", opsi: { challenge: "AQID" } },
    });
    const res = await mulai.POST(permintaan("198.51.100.1", {}));
    assert.equal(res.status, 200);
    assert.deepEqual(await res.json(), { opsi: { challenge: "AQID" } });
    const cookie = res.headers.get("set-cookie") ?? "";
    assert.match(cookie, /garda_passkey=rahasia-1/);
    assert.match(cookie, /HttpOnly/i);
    assert.match(cookie, /SameSite=strict/i);
  });

  it("menukar tanda tangan dengan sesi, membuang tantangan, dan menolak tujuan luar", async () => {
    const kiriman = jawabApi(200, {
      code: "200",
      data: {
        access_token: "akses",
        refresh_token: "segar",
        user: { id: "u1", wajib_ganti_password: false },
      },
    });
    const res = await selesai.POST(
      permintaan(
        "198.51.100.2",
        { kredensial: { id: "k" }, redirect: "https://palsu.id" },
        "garda_passkey=rahasia-1",
      ),
    );
    assert.deepEqual(kiriman, [{ tantangan: "rahasia-1", kredensial: { id: "k" } }]);
    assert.deepEqual(await res.json(), { tujuan: "/" });
    const cookie = res.headers.get("set-cookie") ?? "";
    assert.match(cookie, /garda_access=akses/);
    assert.match(cookie, /garda_passkey=;/);
  });

  it("tanpa cookie tantangan ditolak sebelum menyentuh API; penolakan API tidak memberi sesi", async () => {
    const kiriman = jawabApi(401, { code: "UNAUTHORIZED", message: "Passkey tidak dikenali." });
    const isi = { kredensial: { id: "k" } };
    assert.equal((await selesai.POST(permintaan("198.51.100.3", isi))).status, 400);
    assert.equal(kiriman.length, 0);
    const res = await selesai.POST(permintaan("198.51.100.3", isi, "garda_passkey=x"));
    assert.equal(res.status, 401);
    assert.equal((await res.json()).message, "Passkey tidak dikenali.");
    assert.doesNotMatch(res.headers.get("set-cookie") ?? "", /garda_access/);
  });
});
