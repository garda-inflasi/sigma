"use client";

import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { toast } from "sonner";
import * as api from "@/lib/api/kalender";
import { useCan, useOptionalSession } from "@/lib/auth/session-context";
import type { HakKalender } from "@/lib/kalender/aksi";
import { useUi } from "@/lib/stores/ui-store";
import { qk } from "./keys";

const useDataEnv = () => useUi((s) => s.lingkunganData);

export function useHakKalender(): HakKalender {
  const kelola = useCan("kalender.kelola");
  const setujui = useCan("kalender.setujui");
  return { kelola, setujui, penggunaId: useOptionalSession()?.id };
}

export function useDaftarKalender(
  filter: api.FilterKalender,
  { enabled = true, tahan = false }: { enabled?: boolean; tahan?: boolean } = {},
) {
  useDataEnv();
  return useQuery({
    queryKey: qk.kalender.daftar(filter),
    queryFn: () => api.daftarKalender(filter),
    enabled,
    staleTime: 60_000,
    // Tabel berhalaman menahan halaman lama; kisi kalender tidak, supaya tahun lain tidak tampak kosong.
    placeholderData: tahan ? keepPreviousData : undefined,
  });
}

export function useDetailKalender(id: string | null) {
  useDataEnv();
  return useQuery({
    queryKey: qk.kalender.detail(id ?? ""),
    queryFn: () => api.detailKalender(id!),
    enabled: !!id,
  });
}

export function useRiwayatKalender(id: string) {
  useDataEnv();
  return useQuery({
    queryKey: qk.kalender.riwayat(id),
    queryFn: () => api.riwayatKalender(id),
  });
}

export function useRegulasi(enabled = true) {
  useDataEnv();
  return useQuery({
    queryKey: qk.kalender.regulasi(),
    queryFn: api.daftarRegulasi,
    enabled,
    staleTime: 60_000,
  });
}

export function useBencana(enabled = true) {
  useDataEnv();
  return useQuery({
    queryKey: qk.kalender.bencana(),
    queryFn: api.daftarBencana,
    enabled,
    staleTime: 60_000,
  });
}

export function useKelengkapan(tahun: number, enabled = true) {
  useDataEnv();
  return useQuery({
    queryKey: qk.kalender.kelengkapan(tahun),
    queryFn: () => api.kelengkapanKalender(tahun),
    enabled,
    staleTime: 5 * 60_000,
  });
}

export function useDampak(seri: string, enabled = true) {
  useDataEnv();
  return useQuery({
    queryKey: qk.kalender.dampak(seri),
    queryFn: () => api.dampakKalender(seri || undefined),
    enabled,
    staleTime: 5 * 60_000,
    placeholderData: keepPreviousData,
  });
}

/**
 * Mutasi kalender: sukses yang berpesan menyegarkan seluruh query kalender dan menampilkan toast. Galat 409 juga menyegarkan,
 * karena berarti isi di layar sudah tertinggal. `toastGalat` untuk tombol tanpa formulir.
 */
function useMutasi<V, H>(
  kirim: (v: V) => Promise<H>,
  sukses: (hasil: H, v: V) => string | null,
  toastGalat?: string,
) {
  const qc = useQueryClient();
  const segarkan = () =>
    void qc.invalidateQueries({ queryKey: qk.kalender.all() });
  return useMutation({
    mutationFn: kirim,
    onSuccess: (hasil, v) => {
      // null = tidak ada yang berubah di server (pratinjau, ekspor).
      const pesan = sukses(hasil, v);
      if (!pesan) return;
      segarkan();
      toast.success(pesan);
    },
    onError: (err) => {
      if ((err as { status?: number }).status === 409) segarkan();
      if (toastGalat)
        toast.error(toastGalat, { description: api.pesanGalatKalender(err) });
    },
  });
}

type Sasaran = { id: string; versi: number };

export const useSimpanPeristiwa = () =>
  useMutasi(
    (
      v:
        | { asal: null; badan: api.BadanPeristiwa }
        | { asal: api.Peristiwa; badan: Partial<api.BadanPeristiwa> },
    ) =>
      v.asal
        ? api.ubahPeristiwa(v.asal.id, v.asal.versi, v.badan)
        : api.buatPeristiwa(v.badan as api.BadanPeristiwa),
    (h, v) =>
      !v.asal
        ? "Draf peristiwa dibuat"
        : h.id !== v.asal.id
          ? "Revisi dibuat sebagai draf"
          : "Perubahan disimpan",
  );

export const useAjukan = () =>
  useMutasi(
    (v: Sasaran) => api.ajukanPeristiwa(v.id, v.versi),
    () => "Peristiwa diajukan untuk disetujui",
    "Pengajuan gagal",
  );
export const useSetujui = () =>
  useMutasi(
    (v: Sasaran) => api.setujuiPeristiwa(v.id, v.versi),
    () => "Peristiwa disetujui",
    "Persetujuan gagal",
  );
export const useTolak = () =>
  useMutasi(
    (v: Sasaran & { alasan: string }) =>
      api.tolakPeristiwa(v.id, v.versi, v.alasan),
    () => "Usulan ditolak",
  );
export const useHapusPeristiwa = () =>
  useMutasi(
    (v: Sasaran & { alasan?: string }) =>
      api.hapusPeristiwa(v.id, v.versi, v.alasan),
    (h) =>
      h.hasil === "DIARSIPKAN" ? "Peristiwa diarsipkan" : "Peristiwa dihapus",
  );

export const useSimpanRegulasi = () =>
  useMutasi(
    (v: { asal: api.Regulasi | null; badan: api.BadanRegulasi }) =>
      v.asal
        ? api.ubahRegulasi(v.asal.id, v.asal.versi, v.badan)
        : api.buatRegulasi(v.badan),
    () => "Dasar hukum disimpan",
  );
export const useHapusRegulasi = () =>
  useMutasi(
    (id: string) => api.hapusRegulasi(id),
    () => "Dasar hukum dihapus",
    "Dasar hukum gagal dihapus",
  );

export const useTambahFase = () =>
  useMutasi(
    (v: { bencanaId: string; badan: api.BadanFase }) =>
      api.tambahFase(v.bencanaId, v.badan),
    (h) => `Fase ditambahkan untuk ${h.length} kabupaten/kota`,
  );
export const useUbahFase = () =>
  useMutasi(
    (v: { id: string; badan: Parameters<typeof api.ubahFase>[1] }) =>
      api.ubahFase(v.id, v.badan),
    () => "Fase diperbarui",
  );
export const usePerpanjangFase = () =>
  useMutasi(
    (v: { id: string; badan: Parameters<typeof api.perpanjangFase>[1] }) =>
      api.perpanjangFase(v.id, v.badan),
    () => "Fase diperpanjang",
  );
export const useHapusFase = () =>
  useMutasi(
    (v: Sasaran) => api.hapusFase(v.id, v.versi),
    () => "Fase dihapus",
    "Fase gagal dihapus",
  );

export const useSalinTahun = () =>
  useMutasi(
    (v: { dari: number; pratinjau: boolean }) =>
      api.salinTahun(v.dari, v.pratinjau),
    (h) =>
      h.pratinjau ? null : `${h.dibuat.length} draf ${h.tahun} dibuat`,
  );
export const useImporKalender = () =>
  useMutasi(
    (v: { permintaan: api.PermintaanImporKalender; kunci?: string }) =>
      api.imporKalender(v.permintaan, v.kunci),
    (h, v) => (v.kunci && h.valid ? `${h.ditambah} peristiwa ditambahkan` : null),
  );
export const useEksporKalender = () =>
  useMutasi(
    (f: api.FilterKalender) => api.eksporKalender(f),
    () => null,
    "Ekspor gagal",
  );
