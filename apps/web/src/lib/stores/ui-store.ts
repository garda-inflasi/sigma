"use client";

import { create } from "zustand";
import { persist } from "zustand/middleware";

export type LingkunganData = "staging" | "prod";

/**
 * Sumber data bawaan: Prod (Real) = data resmi dan hasil ML. Staging (PostgreSQL berisi baris DEMO, tanpa ML) hanya
 * bila build memasang `NEXT_PUBLIC_DEFAULT_DATA_ENV=staging` (mis. stack demo). Pilihan pengguna di pemilih ruang
 * kerja tetap disimpan dan menimpa bawaan ini.
 */
export function defaultLingkunganData(): LingkunganData {
  return process.env.NEXT_PUBLIC_DEFAULT_DATA_ENV === "staging"
    ? "staging"
    : "prod";
}

export interface InfoSiklusMl {
  tersedia: boolean;
  cycleId?: string;
  cycleTimestamp?: string;
  dataUtama?: string;
  alasan?: string;
}

interface UiState {
  sidebarCollapsed: boolean;
  toggleSidebar: () => void;
  lingkunganData: LingkunganData;
  setLingkunganData: (env: LingkunganData) => void;
  mlInfo: InfoSiklusMl | null;
  setMlInfo: (info: InfoSiklusMl | null) => void;
  commandOpen: boolean;
  setCommandOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  mobileNavOpen: boolean;
  setMobileNavOpen: (open: boolean) => void;
}

/** Bagian state yang disimpan di localStorage (`garda-ui`). */
export interface UiTersimpan {
  sidebarCollapsed: boolean;
  lingkunganData: LingkunganData;
}

/**
 * Versi simpanan `garda-ui`. Versi 0 (tanpa nomor) menyimpan `lingkunganData` sejak bawaannya masih `staging`, jadi
 * hampir semua browser menyimpan `staging` walau tidak pernah memilihnya. Versi 1 mengatur ulang pilihan itu sekali.
 */
export const VERSI_UI_TERSIMPAN = 1;

/**
 * Migrasi simpanan lama ke versi terkini. Dari versi 0: `lingkunganData` diatur ulang ke bawaan build (Prod kecuali
 * build Staging), `sidebarCollapsed` dipertahankan. Pilihan yang dibuat sesudahnya tersimpan sebagai versi 1 dan tidak
 * disentuh lagi.
 */
export function migrasiUiTersimpan(tersimpan: unknown, versi: number): UiTersimpan {
  const lama = (tersimpan && typeof tersimpan === "object" ? tersimpan : {}) as Partial<
    Record<keyof UiTersimpan, unknown>
  >;
  const sidebarCollapsed = lama.sidebarCollapsed === true;
  const lingkunganSah =
    lama.lingkunganData === "staging" || lama.lingkunganData === "prod"
      ? lama.lingkunganData
      : null;
  return {
    sidebarCollapsed,
    lingkunganData:
      versi < 1 || !lingkunganSah ? defaultLingkunganData() : lingkunganSah,
  };
}

let lingkunganAktifCache: LingkunganData = defaultLingkunganData();

/** Membaca sumber data aktif (`staging` | `prod`) di luar komponen React (klien HTTP & query key). */
export function getLingkunganData(): LingkunganData {
  return lingkunganAktifCache;
}

export const useUi = create<UiState>()(
  persist(
    (set) => ({
      sidebarCollapsed: false,
      toggleSidebar: () => set((s) => ({ sidebarCollapsed: !s.sidebarCollapsed })),
      lingkunganData: defaultLingkunganData(),
      setLingkunganData: (lingkunganData) => {
        lingkunganAktifCache = lingkunganData;
        set({ lingkunganData });
      },
      mlInfo: null,
      setMlInfo: (mlInfo) => set({ mlInfo }),
      commandOpen: false,
      setCommandOpen: (open) => set((s) => ({ commandOpen: typeof open === "function" ? open(s.commandOpen) : open })),
      mobileNavOpen: false,
      setMobileNavOpen: (mobileNavOpen) => set({ mobileNavOpen }),
    }),
    {
      name: "garda-ui",
      version: VERSI_UI_TERSIMPAN,
      migrate: migrasiUiTersimpan,
      partialize: (s): UiTersimpan => ({
        sidebarCollapsed: s.sidebarCollapsed,
        lingkunganData: s.lingkunganData,
      }),
      onRehydrateStorage: () => (state) => {
        if (state?.lingkunganData) {
          lingkunganAktifCache = state.lingkunganData;
        }
      },
      skipHydration: true,
    },
  ),
);

useUi.subscribe((state) => {
  lingkunganAktifCache = state.lingkunganData;
});
