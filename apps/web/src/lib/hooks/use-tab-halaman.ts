"use client";

import { usePathname } from "next/navigation";
import { useCallback, useMemo } from "react";
import { bacaPath, ubahPath, type NilaiSegmen } from "@/lib/rute/halaman";

/**
 * Mengganti URL lewat History API: Next menyelaraskan `usePathname`/`useSearchParams`, sedangkan pohon halaman tetap,
 * jadi isian, saringan, dan posisi gulir tidak hilang seperti pada navigasi router ke segmen lain.
 */
export function gantiUrl(url: string, mode: "push" | "replace" = "replace") {
  window.history[mode === "push" ? "pushState" : "replaceState"](null, "", url);
}

/** Mengubah query URL sekarang tanpa menyentuh path-nya. */
export function ubahQuery(ubah: (q: URLSearchParams) => void) {
  const q = new URLSearchParams(window.location.search);
  ubah(q);
  const s = q.toString();
  gantiUrl(s ? `${window.location.pathname}?${s}` : window.location.pathname);
}

/** Segmen path halaman (lihat lib/rute/halaman.ts) dan pengubahnya; query yang ada dipertahankan. */
export function useSegmenHalaman(): readonly [
  NilaiSegmen,
  (ubahan: NilaiSegmen) => void,
] {
  const pathname = usePathname();
  const nilai = useMemo(() => bacaPath(pathname ?? "") ?? {}, [pathname]);
  // Path dibaca dari window saat dipanggil, jadi dua perubahan beruntun tidak saling menimpa.
  const ubah = useCallback(
    (ubahan: NilaiSegmen) =>
      gantiUrl(
        ubahPath(window.location.pathname, ubahan) + window.location.search,
      ),
    [],
  );
  return [nilai, ubah] as const;
}

/**
 * Tab tampilan yang tersimpan di path (`/crawler/siklus`): bisa dibagikan, dan muat ulang tetap di tab yang sama.
 * Tab bawaan memakai path dasar. `daftar` boleh lebih sempit dari yang dikenal path (mis. menurut izin): tab di luar
 * daftar jatuh ke bawaan.
 */
export function useTabHalaman<T extends string>(
  daftar: readonly T[],
  bawaan: T,
  segmen = "tab",
): readonly [T, (nilai: T) => void] {
  const [nilai, ubahSegmen] = useSegmenHalaman();
  const mentah = nilai[segmen];
  const aktif = daftar.includes(mentah as T) ? (mentah as T) : bawaan;
  const ubah = useCallback(
    (baru: T) => ubahSegmen({ [segmen]: baru }),
    [ubahSegmen, segmen],
  );
  return [aktif, ubah] as const;
}
