"use client";

import { useSyncExternalStore } from "react";
import { hariIniWib } from "@/lib/ml/forecast";

const MENIT_MS = 60_000;
const pendengar = new Set<() => void>();
let jam: ReturnType<typeof setTimeout> | undefined;

function kabari() {
  for (const p of [...pendengar]) p();
}

/** Satu jam untuk seluruh aplikasi, berdetak tepat di pergantian menit (jadi juga tepat tengah malam WIB). */
function jadwalkan() {
  jam = setTimeout(
    () => {
      jadwalkan();
      kabari();
    },
    MENIT_MS - (Date.now() % MENIT_MS),
  );
}

/** Tab yang lama tersembunyi atau laptop yang tidur menahan timer; saat kembali, waktu langsung disesuaikan. */
function saatTampil() {
  if (document.visibilityState !== "visible") return;
  clearTimeout(jam);
  jadwalkan();
  kabari();
}

function langganan(p: () => void) {
  if (pendengar.size === 0) {
    jadwalkan();
    document.addEventListener("visibilitychange", saatTampil);
    window.addEventListener("focus", saatTampil);
  }
  pendengar.add(p);
  return () => {
    pendengar.delete(p);
    if (pendengar.size > 0) return;
    clearTimeout(jam);
    document.removeEventListener("visibilitychange", saatTampil);
    window.removeEventListener("focus", saatTampil);
  };
}

const menitIni = () => Math.floor(Date.now() / MENIT_MS);
const hariIni = () => hariIniWib();

/** Merender ulang komponen setiap menit, untuk teks seperti "5 menit lalu". */
export const useMenitIni = () => useSyncExternalStore(langganan, menitIni, menitIni);

/** Tanggal hari ini di WIB (YYYY-MM-DD); komponen dirender ulang saat harinya berganti. */
export const useHariIniWib = () => useSyncExternalStore(langganan, hariIni, hariIni);
