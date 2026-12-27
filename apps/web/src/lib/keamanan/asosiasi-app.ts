/**
 * Berkas yang mengaitkan domain ini dengan aplikasi Garda Lapangan, supaya tautan di email reset dan undangan membuka
 * aplikasi bila terpasang dan halaman web bila tidak. Isinya bukan rahasia.
 */

/** Hanya halaman tujuan email; tautan web lain tetap dibuka di peramban. */
const HALAMAN = ["/reset-password", "/aktivasi"];

const SIDIK_SHA256 = /^([0-9A-F]{2}:){31}[0-9A-F]{2}$/;

type Env = Record<string, string | undefined>;

const daftar = (nilai: string | undefined) =>
  (nilai ?? "")
    .split(",")
    .map((v) => v.trim())
    .filter(Boolean);

/** Isi `assetlinks.json`; `null` bila aplikasi Android belum dikonfigurasi atau sidik jarinya salah tulis. */
export function assetLinks(env: Env) {
  const paket = env.MOBILE_ANDROID_APP_ID?.trim();
  const sidik = daftar(env.MOBILE_ANDROID_CERT_SHA256).map((v) => v.toUpperCase());
  if (!paket || !sidik.length || !sidik.every((v) => SIDIK_SHA256.test(v)))
    return null;
  return [
    {
      relation: ["delegate_permission/common.handle_all_urls"],
      target: {
        namespace: "android_app",
        package_name: paket,
        sha256_cert_fingerprints: sidik,
      },
    },
  ];
}

/** Isi `apple-app-site-association`; `MOBILE_IOS_APP_ID` berbentuk `<Team ID>.<bundle id>`. */
export function appleAppSiteAssociation(env: Env) {
  const appIDs = daftar(env.MOBILE_IOS_APP_ID);
  if (!appIDs.length) return null;
  return {
    applinks: {
      details: [{ appIDs, components: HALAMAN.map((p) => ({ "/": p })) }],
    },
  };
}

export function jawabAsosiasi(isi: object | null): Response {
  return isi ? Response.json(isi) : new Response(null, { status: 404 });
}
