import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { NextRequest } from "next/server";
import { middleware } from "@/middleware";
import {
  appleAppSiteAssociation,
  assetLinks,
  jawabAsosiasi,
} from "./asosiasi-app";

const SIDIK = Array.from({ length: 32 }, () => "AB").join(":");

describe("asosiasi aplikasi", () => {
  it("memuat aplikasi yang dikonfigurasi dan hanya halaman tujuan email", () => {
    const android = assetLinks({
      MOBILE_ANDROID_APP_ID: "id.contoh.lapangan",
      MOBILE_ANDROID_CERT_SHA256: `${SIDIK.toLowerCase()}, ${SIDIK}`,
    });
    assert.deepEqual(android?.[0].target, {
      namespace: "android_app",
      package_name: "id.contoh.lapangan",
      sha256_cert_fingerprints: [SIDIK, SIDIK],
    });
    const ios = appleAppSiteAssociation({
      MOBILE_IOS_APP_ID: "TEAM.id.contoh",
    });
    assert.deepEqual(ios?.applinks.details[0], {
      appIDs: ["TEAM.id.contoh"],
      components: [{ "/": "/reset-password" }, { "/": "/aktivasi" }],
    });
  });

  it("tidak menerbitkan apa pun tanpa konfigurasi yang benar", () => {
    assert.equal(assetLinks({}), null);
    assert.equal(appleAppSiteAssociation({ MOBILE_IOS_APP_ID: " " }), null);
    const salah = {
      MOBILE_ANDROID_APP_ID: "id.contoh",
      MOBILE_ANDROID_CERT_SHA256: "AB:CD",
    };
    assert.equal(assetLinks(salah), null);
    assert.equal(jawabAsosiasi(null).status, 404);
  });

  it("terbuka tanpa sesi, karena dibaca Android dan iOS", () => {
    for (const berkas of ["assetlinks.json", "apple-app-site-association"]) {
      const url = `https://contoh.id/.well-known/${berkas}`;
      const jawab = middleware(new NextRequest(url));
      assert.equal(jawab.headers.get("location"), null);
      assert.equal(jawab.headers.get("x-middleware-next"), "1");
    }
  });
});
