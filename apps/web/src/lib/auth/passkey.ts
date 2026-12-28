/**
 * Passkey di sisi peramban: masuk dengan sidik jari, wajah, atau PIN perangkat. Peramban hanya menyerahkan tanda tangan;
 * sidik jari tidak pernah keluar dari perangkat. Perangkat harus didaftarkan lebih dulu di /profil/passkey.
 */

/** Cookie httpOnly berumur pendek yang mengikat upacara passkey ke peramban yang memulainya. */
export const PASSKEY_COOKIE = "garda_passkey";
export const PASSKEY_COOKIE_MAX_AGE = 5 * 60;

/** Penanda di peramban ini bahwa passkey pernah didaftarkan atau dipakai di sini. Hanya untuk petunjuk di layar. */
const KUNCI_PENANDA = "garda.passkey.aktif";

type Deskriptor = Omit<PublicKeyCredentialDescriptor, "id"> & { id: string };

/** Opsi dari server: sama dengan WebAuthn, dengan nilai biner sebagai base64url. */
export type OpsiDaftar = Omit<
  PublicKeyCredentialCreationOptions,
  "challenge" | "user" | "excludeCredentials"
> & {
  challenge: string;
  user: Omit<PublicKeyCredentialUserEntity, "id"> & { id: string };
  excludeCredentials?: Deskriptor[];
};
export type OpsiMasuk = Omit<
  PublicKeyCredentialRequestOptions,
  "challenge" | "allowCredentials"
> & { challenge: string; allowCredentials?: Deskriptor[] };

export function dariBase64Url(teks: string): Uint8Array<ArrayBuffer> {
  const biner = atob(teks.replace(/-/g, "+").replace(/_/g, "/"));
  return Uint8Array.from(biner, (c) => c.charCodeAt(0));
}

export function keBase64Url(data: ArrayBuffer): string {
  let biner = "";
  for (const b of new Uint8Array(data)) biner += String.fromCharCode(b);
  return btoa(biner).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

const deskriptor = (d: Deskriptor): PublicKeyCredentialDescriptor => ({
  ...d,
  id: dariBase64Url(d.id),
});

/** Apakah perangkat ini punya sensor atau kunci layar yang bisa dipakai peramban. */
export async function passkeyDidukung(): Promise<boolean> {
  try {
    return (
      typeof window !== "undefined" &&
      !!window.PublicKeyCredential &&
      (await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable())
    );
  } catch {
    return false;
  }
}

export function passkeyPernahDipakai(): boolean {
  try {
    return localStorage.getItem(KUNCI_PENANDA) === "1";
  } catch {
    return false;
  }
}

export function tandaiPasskey(aktif: boolean): void {
  try {
    if (aktif) localStorage.setItem(KUNCI_PENANDA, "1");
    else localStorage.removeItem(KUNCI_PENANDA);
  } catch {
    // Penyimpanan diblokir: petunjuknya saja yang kurang tepat.
  }
}

/** Galat dengan kalimat yang boleh tampil. */
export class GalatPasskey extends Error {}

function terjemahkan(err: unknown, untuk: "daftar" | "masuk"): GalatPasskey {
  const nama = err instanceof Error ? err.name : "";
  if (nama === "InvalidStateError")
    return new GalatPasskey("Perangkat ini sudah terdaftar.");
  if (nama === "SecurityError")
    return new GalatPasskey("Passkey hanya bisa dipakai di alamat resmi aplikasi.");
  if (nama === "NotAllowedError" || nama === "AbortError") {
    return new GalatPasskey(
      untuk === "masuk" && !passkeyPernahDipakai()
        ? "Belum ada passkey yang dipakai. Masuk dengan kata sandi, lalu aktifkan di Profil, tab Passkey."
        : "Dibatalkan atau waktunya habis. Coba lagi.",
    );
  }
  return new GalatPasskey("Perangkat ini tidak dapat memproses passkey.");
}

/** Minta sidik jari dan buat kunci baru di perangkat ini; hasilnya dikirim ke server. */
export async function buatPasskey(opsi: OpsiDaftar): Promise<unknown> {
  let k: PublicKeyCredential | null;
  try {
    k = (await navigator.credentials.create({
      publicKey: {
        ...opsi,
        challenge: dariBase64Url(opsi.challenge),
        user: { ...opsi.user, id: dariBase64Url(opsi.user.id) },
        excludeCredentials: opsi.excludeCredentials?.map(deskriptor),
      },
    })) as PublicKeyCredential | null;
  } catch (err) {
    throw terjemahkan(err, "daftar");
  }
  if (!k) throw terjemahkan(null, "daftar");
  const r = k.response as AuthenticatorAttestationResponse;
  return {
    id: k.id,
    rawId: keBase64Url(k.rawId),
    type: k.type,
    response: {
      attestationObject: keBase64Url(r.attestationObject),
      clientDataJSON: keBase64Url(r.clientDataJSON),
      transports: r.getTransports?.() ?? [],
    },
  };
}

/** Minta sidik jari dan tanda tangani tantangan server dengan kunci yang sudah terdaftar. */
export async function pakaiPasskey(opsi: OpsiMasuk): Promise<unknown> {
  let k: PublicKeyCredential | null;
  try {
    k = (await navigator.credentials.get({
      publicKey: {
        ...opsi,
        challenge: dariBase64Url(opsi.challenge),
        allowCredentials: opsi.allowCredentials?.map(deskriptor),
      },
    })) as PublicKeyCredential | null;
  } catch (err) {
    throw terjemahkan(err, "masuk");
  }
  if (!k) throw terjemahkan(null, "masuk");
  const r = k.response as AuthenticatorAssertionResponse;
  return {
    id: k.id,
    rawId: keBase64Url(k.rawId),
    type: k.type,
    response: {
      authenticatorData: keBase64Url(r.authenticatorData),
      clientDataJSON: keBase64Url(r.clientDataJSON),
      signature: keBase64Url(r.signature),
      userHandle: r.userHandle ? keBase64Url(r.userHandle) : null,
    },
  };
}

/** "Chrome di macOS": nama bawaan yang bisa dikenali pemiliknya di daftar passkey. */
export function namaPerangkat(ua: string): string {
  const peramban = /Edg\//.test(ua)
    ? "Edge"
    : /OPR\//.test(ua)
      ? "Opera"
      : /Firefox\//.test(ua)
        ? "Firefox"
        : /Chrome\//.test(ua)
          ? "Chrome"
          : /Safari\//.test(ua)
            ? "Safari"
            : "Peramban";
  const sistem = /Windows/.test(ua)
    ? "Windows"
    : /iPhone|iPad/.test(ua)
      ? "iOS"
      : /Android/.test(ua)
        ? "Android"
        : /Mac OS X/.test(ua)
          ? "macOS"
          : /CrOS/.test(ua)
            ? "ChromeOS"
            : /Linux/.test(ua)
              ? "Linux"
              : null;
  return sistem ? `${peramban} di ${sistem}` : peramban;
}
