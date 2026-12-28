/**
 * Tab halaman /profil dan tautan ke tiap tab (`/profil/<tab>`). Dipakai halaman profil dan menu akun di topbar,
 * sehingga nama tab dan URL-nya hanya didefinisikan di satu tempat.
 */

import { TAB_HALAMAN, hrefHalaman } from "@/lib/rute/halaman";

export const PROFIL_PATH = "/profil";

export const TAB_PROFIL = TAB_HALAMAN["/profil"];
export type TabProfil = (typeof TAB_PROFIL)[number];

/** Tab yang dibuka bila path tidak menyebut tab. */
export const TAB_BAWAAN: TabProfil = "profil";

export const LABEL_TAB_PROFIL: Record<TabProfil, string> = {
  profil: "Edit Profil",
  "ganti-password": "Ganti Kata Sandi",
  mfa: "Verifikasi 2 Langkah",
  passkey: "Sidik Jari",
  keamanan: "Perangkat & Sesi Aktif",
  aktivitas: "Aktivitas Akun",
};

export function adalahTabProfil(nilai: unknown): nilai is TabProfil {
  return (
    typeof nilai === "string" &&
    (TAB_PROFIL as readonly string[]).includes(nilai)
  );
}

/** Segmen path menjadi tab yang sah; kosong atau tidak dikenal jatuh ke tab bawaan. */
export function bacaTabProfil(nilai: string | null | undefined): TabProfil {
  return adalahTabProfil(nilai) ? nilai : TAB_BAWAAN;
}

/** URL tab: tab bawaan `/profil`, tab lain `/profil/<id>`. */
export function hrefTabProfil(tab: TabProfil): string {
  return hrefHalaman(PROFIL_PATH, { tab });
}
