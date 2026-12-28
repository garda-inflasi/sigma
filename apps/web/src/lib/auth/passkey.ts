/**
 * Passkey di sisi peramban: masuk dengan sidik jari, wajah, atau PIN perangkat. Peramban hanya menyerahkan tanda tangan;
 * sidik jari tidak pernah keluar dari perangkat. Perangkat harus didaftarkan lebih dulu di /profil/passkey.
 * Di layar fitur ini selalu disebut "sidik jari"; "passkey" hanya nama teknisnya.
 */

/** Cookie httpOnly berumur pendek yang mengikat upacara passkey ke peramban yang memulainya. */
export const PASSKEY_COOKIE = "garda_passkey";
export const PASSKEY_COOKIE_MAX_AGE = 5 * 60;

/**
 * Kunci yang didaftarkan di peramban ini (bukan rahasia). Dengan menyebut kuncinya, peramban langsung meminta sidik
 * jari; tanpa itu ia menawarkan HP, kode QR, atau kunci keamanan, yang membingungkan di laptop yang belum didaftarkan.
 */
const KUNCI_SIMPAN = "garda.sidik-jari";

export interface KunciPerangkat {
  /** Id passkey di server. */
  passkey: string;
  /** Id kunci di perangkat, base64url. */
  kredensial: string;
  /** Pemilik kunci (`user.id` WebAuthn), base64url. */
  pemilik: string;
}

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

export function kunciPerangkat(): KunciPerangkat[] {
  try {
    const isi: unknown = JSON.parse(localStorage.getItem(KUNCI_SIMPAN) ?? "[]");
    return Array.isArray(isi)
      ? isi.filter((k) => k?.passkey && k.kredensial && k.pemilik)
      : [];
  } catch {
    return [];
  }
}

function simpanKunci(kunci: KunciPerangkat[]): void {
  try {
    localStorage.setItem(KUNCI_SIMPAN, JSON.stringify(kunci));
  } catch {
    // Penyimpanan diblokir: halaman masuk akan meminta perangkat didaftarkan lagi.
  }
}

/** Satu akun punya satu kunci per perangkat: pendaftaran ulang menggantikan yang lama. */
export const ingatKunci = (baru: KunciPerangkat) =>
  simpanKunci([
    ...kunciPerangkat().filter((k) => k.pemilik !== baru.pemilik),
    baru,
  ]);
export const lupakanKunci = (passkey: string) =>
  simpanKunci(kunciPerangkat().filter((k) => k.passkey !== passkey));

/** Galat dengan kalimat yang boleh tampil. */
export class GalatPasskey extends Error {}

function terjemahkan(err: unknown): GalatPasskey {
  const nama = err instanceof Error ? err.name : "";
  if (nama === "InvalidStateError")
    return new GalatPasskey("Perangkat ini sudah terdaftar. Hapus dulu dari daftar, lalu daftarkan lagi.");
  if (nama === "SecurityError")
    return new GalatPasskey("Sidik jari hanya bisa dipakai di alamat resmi aplikasi.");
  if (nama === "NotAllowedError" || nama === "AbortError")
    return new GalatPasskey("Dibatalkan atau waktunya habis. Coba lagi.");
  return new GalatPasskey("Perangkat ini tidak dapat membaca sidik jari.");
}

/** Minta sidik jari dan buat kunci baru di perangkat ini; hasilnya dikirim ke server. */
export async function buatPasskey(
  opsi: OpsiDaftar,
): Promise<{ id: string; [bagian: string]: unknown }> {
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
    throw terjemahkan(err);
  }
  if (!k) throw terjemahkan(null);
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

export const BELUM_TERDAFTAR =
  "Laptop ini belum didaftarkan. Masuk dengan kata sandi, lalu daftarkan di Profil, tab Sidik Jari.";

/** Minta sidik jari dan tanda tangani tantangan server dengan kunci yang terdaftar di perangkat ini. */
export async function pakaiPasskey(opsi: OpsiMasuk): Promise<unknown> {
  const kunci = kunciPerangkat();
  let k: PublicKeyCredential | null;
  try {
    k = (await navigator.credentials.get({
      publicKey: {
        ...opsi,
        challenge: dariBase64Url(opsi.challenge),
        allowCredentials: kunci.map((x) =>
          deskriptor({
            type: "public-key",
            id: x.kredensial,
            transports: ["internal"],
          }),
        ),
      },
    })) as PublicKeyCredential | null;
  } catch (err) {
    throw terjemahkan(err);
  }
  if (!k) throw terjemahkan(null);
  const r = k.response as AuthenticatorAssertionResponse;
  return {
    id: k.id,
    rawId: keBase64Url(k.rawId),
    type: k.type,
    response: {
      authenticatorData: keBase64Url(r.authenticatorData),
      clientDataJSON: keBase64Url(r.clientDataJSON),
      signature: keBase64Url(r.signature),
      // Boleh kosong bila kuncinya disebut lebih dulu; server mencari akun dengannya, lalu memeriksa tanda tangannya.
      userHandle: r.userHandle
        ? keBase64Url(r.userHandle)
        : (kunci.find((x) => x.kredensial === k.id)?.pemilik ?? null),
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
