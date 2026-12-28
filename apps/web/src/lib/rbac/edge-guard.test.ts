import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { ROLE_PERMISSIONS } from "./permissions";
import { ROLE_IDS, ROLES, type Role } from "./roles";
import { ROUTE_ACCESS, canAccessRoute } from "./routes";
import { ACCESS_DENIED_PATH, decideEdge, isPublicRoute, tujuanSemula } from "./edge-guard";
import { decodeJwtPayload, readEdgeClaims } from "@/lib/auth/edge-claims";

const NOW = 1_800_000_000;

function jwt(payload: object): string {
  const b64 = (o: object) =>
    Buffer.from(JSON.stringify(o)).toString("base64url");
  return `${b64({ alg: "HS256" })}.${b64(payload)}.tanda-tangan`;
}

function tokenFor(role: Role, extra: object = {}): string {
  return jwt({
    role,
    permissions: ROLE_PERMISSIONS[role],
    exp: NOW + 600,
    ...extra,
  });
}

const decide = (
  pathname: string,
  accessToken?: string,
  refreshToken?: string,
  pulihBaru?: boolean,
) => decideEdge({ pathname, accessToken, refreshToken, pulihBaru, nowSeconds: NOW });

describe("klaim edge", () => {
  it("membaca role, permissions, exp, wajib_ganti_password, wajib_setup_mfa", () => {
    const c = readEdgeClaims(
      jwt({
        role: "ADMIN_SISTEM",
        permissions: ["audit.lihat"],
        exp: 5,
        wajib_ganti_password: true,
        wajib_setup_mfa: true,
      }),
    );
    assert.deepEqual(c, {
      role: "ADMIN_SISTEM",
      permissions: ["audit.lihat"],
      exp: 5,
      wajibGantiPassword: true,
      wajibSetupMfa: true,
    });
  });

  it("klaim wajib hanya berlaku bila bernilai true (bukan string)", () => {
    const c = readEdgeClaims(
      jwt({ role: "ADMIN_SISTEM", wajib_ganti_password: "true", wajib_setup_mfa: 1 }),
    );
    assert.equal(c?.wajibGantiPassword, false);
    assert.equal(c?.wajibSetupMfa, false);
  });

  it("menolak token rusak atau peran tidak dikenal", () => {
    assert.equal(readEdgeClaims("bukan-jwt"), null);
    assert.equal(readEdgeClaims("a.%%%.c"), null);
    assert.equal(readEdgeClaims(jwt({ role: "TUKANG" })), null);
    assert.equal(readEdgeClaims(undefined), null);
    assert.equal(
      decodeJwtPayload(`x.${Buffer.from("[1]").toString("base64url")}.z`),
      null,
    );
  });

  it("izin yang bukan array string dianggap tidak ada", () => {
    assert.equal(
      readEdgeClaims(jwt({ role: "ADMIN_SISTEM", permissions: [1, 2] }))
        ?.permissions,
      null,
    );
  });

  it("mendekode muatan UTF-8", () => {
    assert.equal(
      decodeJwtPayload(jwt({ name: "Café Ünïcode ✓" }))?.name,
      "Café Ünïcode ✓",
    );
  });
});

describe("rute publik dan alur masuk tidak terblokir", () => {
  for (const path of [
    "/masuk",
    "/lupa-password",
    "/reset-password",
    "/aktivasi",
    "/akses-ditolak",
    "/offline",
    "/healthz",
    "/api/auth/login",
    "/api/auth/aktivasi",
    "/api/auth/mfa/validate",
    "/api/auth/passkey/masuk/mulai",
    "/api/auth/passkey/masuk/selesai",
    "/api/auth/sso/google",
    "/api/auth/sso/google/callback",
    "/api/auth/refresh",
    "/_next/static/chunk.js",
  ]) {
    it(`${path} lolos tanpa token`, () => {
      assert.deepEqual(decide(path), { kind: "next" });
    });
  }

  it("batas prefiks: /masuk-palsu bukan rute publik", () => {
    assert.equal(isPublicRoute("/masuk-palsu"), false);
  });

  it("batas prefiks aktivasi: /aktivasi-palsu dan /api/auth/aktivasi-palsu bukan rute publik", () => {
    assert.equal(isPublicRoute("/aktivasi-palsu"), false);
    assert.equal(isPublicRoute("/api/auth/aktivasi-palsu"), false);
  });

  it("/daftar tidak lagi publik (halamannya tidak ada)", () => {
    assert.equal(isPublicRoute("/daftar"), false);
  });

  it("batas prefiks SSO: /api/auth/sso-palsu bukan rute publik", () => {
    assert.equal(isPublicRoute("/api/auth/sso-palsu"), false);
  });

  it("hanya langkah masuk passkey yang publik; daftar, kelola, dan hapus butuh sesi", () => {
    for (const path of [
      "/api/auth/passkey",
      "/api/auth/passkey/daftar/mulai",
      "/api/auth/passkey/daftar/selesai",
      "/api/auth/passkey/masuk-palsu",
    ])
      assert.equal(decide(path).kind, "json", path);
  });

  it("hanya langkah OTP yang publik di /api/auth/mfa; setup dan verifikasi butuh sesi", () => {
    assert.equal(isPublicRoute("/api/auth/mfa/setup"), false);
    assert.equal(decide("/api/auth/mfa/verify").kind, "json");
  });

  it("/ganti-password terbuka bagi peran apa pun yang sudah masuk, termasuk yang wajib ganti sandi", () => {
    for (const role of ROLE_IDS) {
      assert.deepEqual(decide("/ganti-password", tokenFor(role)), {
        kind: "next",
      });
      assert.deepEqual(
        decide(
          "/ganti-password",
          tokenFor(role, { wajib_ganti_password: true }),
        ),
        { kind: "next" },
      );
    }
  });

  it("awalan tanpa batas segmen tidak ikut terbuka bagi akun wajib ganti sandi", () => {
    const t = tokenFor("ADMIN_SISTEM", { wajib_ganti_password: true });
    assert.deepEqual(decide("/ganti-passwordX", t), {
      kind: "redirect",
      path: "/ganti-password",
      query: { lanjut: "/ganti-passwordX" },
    });
    const api = decide("/api/authX/me", t);
    assert.equal(api.kind === "json" && api.status, 403);
    assert.equal(api.kind === "json" && api.body.code, "PASSWORD_CHANGE_REQUIRED");
  });

  it("/api/auth/me dan /api/auth/change-password tetap terbuka bagi akun wajib ganti sandi", () => {
    const t = tokenFor("ADMIN_SISTEM", { wajib_ganti_password: true });
    assert.deepEqual(decide("/api/auth/change-password", t), { kind: "next" });
    assert.deepEqual(decide("/api/auth/me", t), { kind: "next" });
  });
});

describe("sesi", () => {
  it("tanpa access token: halaman dialihkan ke pemulihan sesi dengan tujuan semula", () => {
    assert.deepEqual(decide("/kpi"), {
      kind: "redirect",
      path: "/api/auth/refresh",
      query: { lanjut: "/kpi" },
      clearAccessCookie: false,
    });
  });

  it("tanpa token: API menjawab 401 Unauthorized", () => {
    const d = decide("/api/pengguna");
    assert.equal(d.kind, "json");
    assert.equal(d.kind === "json" && d.status, 401);
    assert.equal(d.kind === "json" && d.body.message, "Unauthorized");
  });

  it("hanya refresh token: halaman ke pemulihan sesi, API 401 Token expired", () => {
    assert.equal(decide("/kpi", undefined, "r").kind, "redirect");
    const d = decide("/api/pengguna", undefined, "r");
    assert.equal(d.kind === "json" && d.body.message, "Token expired");
  });

  it("token kedaluwarsa diperlakukan seperti tidak ada: cookie dihapus lalu sesi dipulihkan", () => {
    const expired = tokenFor("MANAJER_PROGRAM", { exp: NOW - 1 });
    assert.deepEqual(decide("/kpi", expired, "r"), {
      kind: "redirect",
      path: "/api/auth/refresh",
      query: { lanjut: "/kpi" },
      clearAccessCookie: true,
    });
    const api = decide("/api/x", expired);
    assert.equal(api.kind === "json" && api.status, 401);
    assert.equal(api.kind === "json" && api.clearAccessCookie, true);
  });

  it("token rusak: cookie dihapus dan sesi dipulihkan; /masuk tetap publik (tanpa loop)", () => {
    assert.deepEqual(decide("/kpi", "sampah"), {
      kind: "redirect",
      path: "/api/auth/refresh",
      query: { lanjut: "/kpi" },
      clearAccessCookie: true,
    });
    assert.deepEqual(decide("/masuk", "sampah"), { kind: "next" });
  });

  it("pemulihan baru saja terjadi tetapi access token tetap tak terpakai: ke /masuk, penanda dihapus (pengaman loop)", () => {
    assert.deepEqual(
      decideEdge({ pathname: "/kpi", pulihBaru: true, nowSeconds: NOW }),
      {
        kind: "redirect",
        path: "/masuk",
        query: { lanjut: "/kpi" },
        clearAccessCookie: false,
        clearResumeCookie: true,
      },
    );
  });

  it("penanda pemulihan tidak mengganggu sesi yang sah", () => {
    assert.deepEqual(
      decideEdge({
        pathname: "/kpi",
        accessToken: tokenFor("MANAJER_PROGRAM"),
        pulihBaru: true,
        nowSeconds: NOW,
      }),
      { kind: "next" },
    );
  });

  it("query string ikut dibawa ke tujuan semula, tanpa parameter internal _rsc", () => {
    assert.deepEqual(
      decideEdge({
        pathname: "/ews",
        search: "?id=EWS-12&_rsc=abc",
        nowSeconds: NOW,
      }),
      {
        kind: "redirect",
        path: "/api/auth/refresh",
        query: { lanjut: "/ews?id=EWS-12" },
        clearAccessCookie: false,
      },
    );
  });

  it("API tidak dialihkan: 401 agar klien memulihkan sesi sendiri lalu mengulang", () => {
    const d = decideEdge({
      pathname: "/api/pengguna",
      search: "?page=2",
      pulihBaru: true,
      nowSeconds: NOW,
    });
    assert.equal(d.kind === "json" && d.status, 401);
  });

  it("/api/auth/logout publik (terjangkau saat access token habis); logout-all tetap butuh sesi", () => {
    assert.deepEqual(decide("/api/auth/logout"), { kind: "next" });
    assert.equal(isPublicRoute("/api/auth/logout-all"), false);
    assert.equal(decide("/api/auth/logout-all").kind, "json");
    assert.equal(isPublicRoute("/api/auth/sessions"), false);
  });

  it("/keamanan terbuka bagi semua peran yang sudah masuk (tanpa izin khusus)", () => {
    for (const role of ROLE_IDS) {
      assert.deepEqual(decide("/keamanan", tokenFor(role)), { kind: "next" });
    }
    assert.equal(canAccessRoute(undefined, "/keamanan"), true);
  });

  it("token tanpa exp tidak dianggap kedaluwarsa (API yang memutuskan)", () => {
    assert.deepEqual(
      decide(
        "/kpi",
        jwt({ role: "MANAJER_PROGRAM", permissions: ["kpi.lihat"] }),
      ),
      { kind: "next" },
    );
  });
});

describe("wajib ganti kata sandi", () => {
  const t = tokenFor("MANAJER_PROGRAM", { wajib_ganti_password: true });
  it("halaman dialihkan ke /ganti-password", () => {
    assert.deepEqual(decide("/kpi", t), {
      kind: "redirect",
      path: "/ganti-password",
      query: { lanjut: "/kpi" },
    });
  });
  it("API menjawab 403 PASSWORD_CHANGE_REQUIRED", () => {
    const d = decide("/api/pengguna", t);
    assert.equal(d.kind === "json" && d.status, 403);
    assert.equal(d.kind === "json" && d.body.code, "PASSWORD_CHANGE_REQUIRED");
  });
});

describe("wajib setup MFA", () => {
  const t = tokenFor("STRATEGIS_BI", { wajib_setup_mfa: true });
  it("halaman dialihkan ke /mfa membawa tujuan semula", () => {
    assert.deepEqual(decide("/eksekutif", t), {
      kind: "redirect",
      path: "/mfa",
      query: { lanjut: "/eksekutif" },
    });
  });
  it("API menjawab 403 MFA_SETUP_REQUIRED", () => {
    const d = decide("/api/pengguna", t);
    assert.equal(d.kind === "json" && d.status, 403);
    assert.equal(d.kind === "json" && d.body.code, "MFA_SETUP_REQUIRED");
  });
  it("halaman setup, ganti kata sandi, dan API auth tetap terbuka", () => {
    for (const path of ["/mfa", "/ganti-password", "/api/auth/mfa/setup", "/api/auth/me"]) {
      assert.deepEqual(decide(path, t), { kind: "next" }, path);
    }
  });
  it("awalan tanpa batas segmen tidak ikut terbuka bagi akun wajib setup MFA", () => {
    assert.deepEqual(decide("/mfaX", t), {
      kind: "redirect",
      path: "/mfa",
      query: { lanjut: "/mfaX" },
    });
    assert.deepEqual(decide("/ganti-passwordX", t), {
      kind: "redirect",
      path: "/mfa",
      query: { lanjut: "/ganti-passwordX" },
    });
    const api = decide("/api/auth-lain/x", t);
    assert.equal(api.kind === "json" && api.status, 403);
    assert.equal(api.kind === "json" && api.body.code, "MFA_SETUP_REQUIRED");
  });
  it("ganti kata sandi didahulukan bila keduanya diwajibkan", () => {
    const keduanya = tokenFor("STRATEGIS_BI", { wajib_setup_mfa: true, wajib_ganti_password: true });
    assert.deepEqual(decide("/eksekutif", keduanya), {
      kind: "redirect",
      path: "/ganti-password",
      query: { lanjut: "/eksekutif" },
    });
  });
});

describe("izin rute", () => {
  it("peran tanpa izin dialihkan ke /akses-ditolak membawa asal rute (setelah pemulihan izin dicoba)", () => {
    assert.deepEqual(decide("/pengguna", tokenFor("MANAJER_PROGRAM"), undefined, true), {
      kind: "redirect",
      path: "/akses-ditolak",
      query: { dari: "/pengguna" },
    });
  });

  it("penolakan pertama menyegarkan token dulu: izin langsung/matriks yang baru diubah admin ikut terbawa", () => {
    assert.deepEqual(
      decideEdge({
        pathname: "/kpi",
        search: "?periode=2026&_rsc=x",
        accessToken: tokenFor("OPS_MAHASISWA"),
        nowSeconds: NOW,
      }),
      {
        kind: "redirect",
        path: "/api/auth/refresh",
        query: { lanjut: "/kpi?periode=2026" },
      },
      "bukan clearAccessCookie: token lama tetap dipakai bila pemulihan gagal",
    );
  });

  it("setelah pemulihan, token baru yang kini berizin lolos; yang tetap tanpa izin ditolak tanpa loop", () => {
    const sesudahDiberi = jwt({ role: "OPS_MAHASISWA", permissions: ["kpi.lihat"], exp: NOW + 600 });
    assert.deepEqual(decide("/kpi", sesudahDiberi, undefined, true), { kind: "next" });
    assert.deepEqual(decide("/kpi", tokenFor("OPS_MAHASISWA"), undefined, true), {
      kind: "redirect",
      path: "/akses-ditolak",
      query: { dari: "/kpi" },
    });
  });

  it("penolakan untuk API tidak memicu pemulihan halaman (403 langsung)", () => {
    // /api/* tidak punya aturan izin halaman; rute yang butuh izin dijawab 403 oleh API Go.
    assert.deepEqual(decide("/api/pengguna", tokenFor("OPS_MAHASISWA")), { kind: "next" });
  });

  it("sub-rute mewarisi izin prefiks", () => {
    assert.equal(
      decide("/master/komoditas", tokenFor("OPS_MAHASISWA")).kind,
      "redirect",
    );
    assert.deepEqual(decide("/master/komoditas", tokenFor("ADMIN_SISTEM")), {
      kind: "next",
    });
  });

  it("OPS_MAHASISWA hanya membuka aplikasi lapangan", () => {
    assert.deepEqual(decide("/lapangan/input", tokenFor("OPS_MAHASISWA")), {
      kind: "next",
    });
    assert.equal(
      decide("/operasional", tokenFor("OPS_MAHASISWA")).kind,
      "redirect",
    );
  });

  it("izin diambil dari klaim token, bukan matriks statis", () => {
    // Token menyempit: MANAJER_PROGRAM tanpa kpi.lihat -> ditolak walau matriks statis mengizinkan.
    assert.equal(
      decide(
        "/kpi",
        jwt({ role: "MANAJER_PROGRAM", permissions: [], exp: NOW + 60 }),
      ).kind,
      "redirect",
    );
    assert.deepEqual(
      decide(
        "/kpi",
        jwt({
          role: "OPS_MAHASISWA",
          permissions: ["kpi.lihat"],
          exp: NOW + 60,
        }),
      ),
      { kind: "next" },
    );
  });

  it("tanpa klaim permissions, jatuh ke matriks peran", () => {
    assert.deepEqual(
      decide("/kpi", jwt({ role: "MANAJER_PROGRAM", exp: NOW + 60 })),
      { kind: "next" },
    );
    assert.equal(
      decide("/kpi", jwt({ role: "OPS_MAHASISWA", exp: NOW + 60 })).kind,
      "redirect",
    );
  });

  it("ADMIN_SISTEM membuka seluruh rute konsol dan lapangan, dari klaim maupun matriks", () => {
    for (const { prefix } of ROUTE_ACCESS) {
      assert.deepEqual(decide(prefix, tokenFor("ADMIN_SISTEM")), { kind: "next" }, prefix);
      assert.deepEqual(
        decide(prefix, jwt({ role: "ADMIN_SISTEM", exp: NOW + 60 })),
        { kind: "next" },
        `${prefix} tanpa klaim`,
      );
    }
  });

  it("rute tanpa izin terdaftar (/alur-sistem) terbuka bagi semua yang masuk", () => {
    for (const role of ROLE_IDS)
      assert.deepEqual(decide("/alur-sistem", tokenFor(role)), {
        kind: "next",
      });
  });

  it("endpoint BFF /api/* tidak terkena izin halaman", () => {
    assert.deepEqual(decide("/api/pengguna", tokenFor("OPS_MAHASISWA")), {
      kind: "next",
    });
  });

  it("/impersonasi hanya untuk pemegang impersonasi.kelola (ADMIN_SISTEM)", () => {
    assert.deepEqual(decide("/impersonasi", tokenFor("ADMIN_SISTEM")), {
      kind: "next",
    });
    assert.deepEqual(decide("/impersonasi/apa-saja", tokenFor("ADMIN_SISTEM")), {
      kind: "next",
    });
    for (const role of ROLE_IDS.filter((r) => r !== "ADMIN_SISTEM")) {
      // Tanpa penanda pemulihan: sekali coba menyegarkan izin (token bisa basi), lalu ditolak.
      assert.equal(decide("/impersonasi", tokenFor(role)).kind, "redirect", role);
      assert.deepEqual(decide("/impersonasi", tokenFor(role), undefined, true), {
        kind: "redirect",
        path: ACCESS_DENIED_PATH,
        query: { dari: "/impersonasi" },
      });
    }
  });

  it("sesi impersonasi memakai izin SASARAN: halaman sasaran terbuka, /impersonasi dan /pengguna tertutup", () => {
    // Token impersonasi: role dan permissions milik sasaran; klaim imp hanya tampilan dan tidak memberi izin.
    const token = tokenFor("OPS_KOORDINATOR", {
      imp: {
        id: "i-1",
        by: { user_id: "u-2", name: "A", email: "a@x.id", role: "ADMIN_SISTEM" },
        started_at: 1_763_370_000,
      },
    });
    assert.deepEqual(decide("/data/harga", token), { kind: "next" });
    assert.equal(decide("/impersonasi", token, undefined, true).kind, "redirect");
    assert.deepEqual(decide("/pengguna", token, undefined, true), {
      kind: "redirect",
      path: ACCESS_DENIED_PATH,
      query: { dari: "/pengguna" },
    });
    assert.equal(decide("/", token).kind, "redirect");
  });

  it("API BFF impersonasi tidak dijaga di edge (Go otoritatif; stop harus terjangkau dari peran sasaran)", () => {
    for (const path of [
      "/api/impersonation/stop",
      "/api/impersonation/start",
      "/api/impersonation/targets",
      "/api/impersonation/policy",
      "/api/impersonation/riwayat",
    ]) {
      assert.deepEqual(decide(path, tokenFor("OPS_MAHASISWA")), { kind: "next" }, path);
    }
    // Tetap butuh sesi.
    assert.equal(decide("/api/impersonation/stop").kind, "json");
  });

  it("keputusan edge sama dengan canAccessRoute untuk semua peran x rute", () => {
    for (const role of ROLE_IDS) {
      for (const { prefix } of ROUTE_ACCESS) {
        const path = `${prefix}/uji`;
        const allowed = decide(path, tokenFor(role)).kind === "next";
        assert.equal(allowed, canAccessRoute(role, path), `${role} ${path}`);
      }
    }
  });
});

describe("beranda peran", () => {
  it("/ mengalihkan ke beranda sesuai peran (bukan peran tetap)", () => {
    for (const role of ROLE_IDS) {
      assert.deepEqual(decide("/", tokenFor(role)), {
        kind: "redirect",
        path: ROLES[role].beranda,
      });
    }
  });

  it("beranda setiap peran dapat dibuka oleh perannya sendiri", () => {
    for (const role of ROLE_IDS) {
      assert.deepEqual(
        decide(ROLES[role].beranda, tokenFor(role)),
        { kind: "next" },
        `${role} -> ${ROLES[role].beranda}`,
      );
    }
  });
});

describe("tujuanSemula", () => {
  it("tanpa query mengembalikan path apa adanya", () => {
    assert.equal(tujuanSemula("/kpi"), "/kpi");
    assert.equal(tujuanSemula("/kpi", ""), "/kpi");
    assert.equal(tujuanSemula("/kpi", "?"), "/kpi");
  });

  it("mempertahankan query bermakna dan membuang _rsc", () => {
    assert.equal(tujuanSemula("/ews", "?id=1&status=BARU"), "/ews?id=1&status=BARU");
    assert.equal(tujuanSemula("/ews", "?_rsc=x"), "/ews");
    assert.equal(tujuanSemula("/ews", "?a=1&_rsc=x"), "/ews?a=1");
  });
});
