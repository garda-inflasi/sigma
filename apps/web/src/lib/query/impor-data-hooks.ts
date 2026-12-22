"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import {
  SPESIFIKASI_IMPOR,
  imporData,
  ringkasanImpor,
  validasiImpor,
  type JenisImpor,
  type PermintaanImpor,
} from "@/lib/api/impor-data";
import { useUi } from "@/lib/stores/ui-store";
import { qk } from "./keys";

const n = (v: number) => v.toLocaleString("id-ID");

/** Status impor per jenis (`GET /v1/impor-data/ringkasan`); `enabled` = pemegang izin `sumber.kelola`. */
export function useRingkasanImpor(enabled = true) {
  useUi((s) => s.lingkunganData);
  return useQuery({
    queryKey: qk.imporData.ringkasan(),
    queryFn: ringkasanImpor,
    enabled,
    staleTime: 30_000,
  });
}

/** Memeriksa baris berkas tanpa menulis. Galat ditampilkan halaman, bukan toast. */
export function useValidasiImpor() {
  return useMutation({
    mutationFn: ({ jenis, permintaan }: { jenis: JenisImpor; permintaan: PermintaanImpor }) =>
      validasiImpor(jenis, permintaan),
  });
}

/**
 * Menulis baris yang sudah valid. Sukses menyegarkan status impor dan seluruh dashboard yang membaca tabel resmi
 * (eksekutif dan operasional, juga spasial untuk neraca kab/kota) di semua lingkungan data.
 */
export function useImporData() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      jenis,
      permintaan,
      idempotencyKey,
    }: {
      jenis: JenisImpor;
      permintaan: PermintaanImpor;
      idempotencyKey: string;
    }) => imporData(jenis, permintaan, idempotencyKey),
    onSuccess: (hasil, { jenis }) => {
      void qc.invalidateQueries({ queryKey: qk.imporData.all() });
      void qc.invalidateQueries({ queryKey: qk.eksekutif.all() });
      void qc.invalidateQueries({ queryKey: qk.operasional.all });
      if (jenis === "neraca-wilayah") void qc.invalidateQueries({ queryKey: ["spasial"] });
      toast.success(`${n(hasil.jumlah_baris)} baris ${SPESIFIKASI_IMPOR[jenis].label.toLowerCase()} diimpor`, {
        description: `${n(hasil.ditambah)} ditambah, ${n(hasil.diperbarui)} diperbarui. Tercatat di audit trail.`,
      });
    },
  });
}
