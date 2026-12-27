"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import * as api from "@/lib/api/tugas-kelola";
import { qk } from "./keys";

export const useTugasKelola = () =>
  useQuery({ queryKey: qk.tugas.kelola(), queryFn: api.daftarTugas });

export const usePenerimaTugas = () =>
  useQuery({ queryKey: qk.tugas.penerima(), queryFn: api.daftarPenerima });

type Simpan =
  | { asal: string; ubahan: api.UbahTugas }
  | {
      asal: null;
      rencana: Parameters<typeof api.buatTugas>[0];
    };

function kabar(h: api.HasilBuatTugas | null): string {
  if (!h) return "Tugas disimpan";
  const lama = h.sudah_ada.length;
  if (!h.dibuat.length) return "Semua petugas itu sudah punya tugas ini";
  const baru = `Tugas dikirim ke ${h.dibuat.length} petugas`;
  return lama ? `${baru}; ${lama} sudah punya tugas ini` : baru;
}

export function useSimpanTugas() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (v: Simpan) => {
      if (v.asal === null) return api.buatTugas(v.rencana);
      if (Object.keys(v.ubahan).length) await api.ubahTugas(v.asal, v.ubahan);
      return null;
    },
    onSuccess: async (h) => {
      toast.success(kabar(h));
      await qc.invalidateQueries({ queryKey: ["tugas"] });
    },
  });
}
