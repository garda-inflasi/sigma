"use client";

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { useHariIniWib } from "@/lib/hooks/use-waktu";

/**
 * Server menyusun teks seperti "besok" dan angka "hari ini" menurut tanggal WIB. Saat tanggal berganti, seluruh data
 * yang sedang tampil diambil ulang agar halaman yang dibiarkan terbuka tidak menampilkan hari kemarin.
 */
export function PenyegarHari() {
  const qc = useQueryClient();
  const hari = useHariIniWib();
  const terakhir = useRef(hari);
  useEffect(() => {
    if (terakhir.current === hari) return;
    terakhir.current = hari;
    void qc.invalidateQueries();
  }, [hari, qc]);
  return null;
}
