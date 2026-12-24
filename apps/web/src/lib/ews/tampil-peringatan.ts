"use client";

import { useSyncExternalStore } from "react";

/** Cookie pilihan "tampilkan peringatan" milik browser ini. Tidak ada = tampil. */
export const COOKIE_PERINGATAN = "garda_peringatan";
const SETAHUN_DETIK = 31_536_000;

const pendengar = new Set<() => void>();

/** Peringatan tampil kecuali cookie browser ini mematikannya. */
export function peringatanTampil(): boolean {
  return !document.cookie
    .split("; ")
    .includes(`${COOKIE_PERINGATAN}=mati`);
}

export function aturPeringatanTampil(tampil: boolean) {
  document.cookie = `${COOKIE_PERINGATAN}=${tampil ? "nyala" : "mati"}; path=/; max-age=${SETAHUN_DETIK}; samesite=lax`;
  for (const f of pendengar) f();
}

function langganan(f: () => void) {
  pendengar.add(f);
  // Tab lain dapat mengubah cookie yang sama; baca ulang saat tab ini aktif kembali.
  window.addEventListener("focus", f);
  return () => {
    pendengar.delete(f);
    window.removeEventListener("focus", f);
  };
}

/** Pilihan browser ini; di server selalu tampil. */
export function usePeringatanTampil(): boolean {
  return useSyncExternalStore(langganan, peringatanTampil, () => true);
}
