"use client";

import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient, type QueryKey } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { toast } from "sonner";
import { api, bulk } from "@/lib/api/endpoints";
import { penggunaApi, type BulkAksi, type CreatePenggunaInput, type UpdatePenggunaInput } from "@/lib/api/pengguna";
import { teksPersen, type AksiModel, type SimulasiInput } from "@/lib/api/prediksi";
import type { UbahAturanInput } from "@/lib/api/ews";
import { bersihkanFilter, type FilterOperasional, type SaringanOperasional } from "@/lib/api/dashboard";
import { labelKode } from "@/lib/kode";
import { ringkasHasilKartu, type AksiKartu, type BuatIntervensiInput, type KeputusanPersetujuan } from "@/lib/api/intervensi";
import type { SumberBulkAksi } from "@/lib/api/sumber";
import type { AuditFilter } from "@/lib/api/audit";
import { ringkasSebab, type HargaParams, type UkuranFoto } from "@/lib/api/harga";
import { MASTER_BULK_LABEL, ringkasDitolak, type KecamatanParams, type MasterBulkAksi, type PedagangParams } from "@/lib/api/master";
import { ENTITAS_LABEL, pesanGalatMaster, type EntitasPerubahan, type PerubahanParams, type UsulanBody } from "@/lib/api/master-perubahan";
import { useOptionalSession } from "@/lib/auth/session-context";
import { ApiError, MODE_MOCK, mockDelay } from "@/lib/api/client";
import type { ColdStorageBulkAction, ColdStorageParams } from "@/lib/api/cold-storage-query";
import type { PembacaanManualPayload, TransaksiPayload, UbahFasilitasPayload } from "@/lib/api/cold-storage";
import type { OptimasiParams } from "@/lib/api/spasial";
import {
  getCrawlerFreshness,
  getPipelineJobs,
  listMlCycles,
  triggerCrawlerJob,
  triggerPipelineJob,
} from "@/lib/api/pipeline-jobs";
import {
  hapusMasterLangsung,
  listLokasiSpasial,
  simpanMasterLangsung,
  type EntitasLangsung,
  type LokasiSpasialParams,
} from "@/lib/api/master-langsung";
import {
  createGangguanJalan,
  deleteGangguanJalan,
  hitungJarakSpasial,
  listGangguanJalan,
  listTitikDesa,
  updateGangguanJalan,
  type CreateGangguanInput,
  type JenisTitikDesa,
  type UpdateGangguanInput,
} from "@/lib/api/spasial-jarak";
import { getPemerataanInflasi, simulasiPemerataanInflasi } from "@/lib/api/pemerataan";
import { unduhLaporanKpi } from "@/lib/api/kpi-laporan";
import { unduhProyeksiCsv } from "@/lib/api/prediksi-ekspor";
import type { EwsAlert, SkenarioPemerataan, StokColdStorage } from "@/lib/data/types";
import { adaSinyalBelumDijembatani } from "@/lib/ews/kritis";
import { formatAngka } from "@/lib/format";
import { ROLES, type Role } from "@/lib/rbac/roles";
import { kunciCachePengguna, type StateTabelPengguna } from "@/lib/pengguna/tabel";
import { useUi } from "@/lib/stores/ui-store";
import { qk } from "./keys";

const LIVE = 30_000;
const useDataEnv = () => useUi((s) => s.lingkunganData);

export interface LiveQueryOptions {
  enabled?: boolean;
  refetchInterval?: number | false;
  refetchIntervalInBackground?: boolean;
}

/**
 * Siklus aktif menggerakkan tema ambient. Hanya boleh dipanggil bila peran
 * memiliki `dashboard.operasional`; shell meneruskan hasil `can()` sebagai
 * `enabled` supaya peran tanpa izin tidak memicu 403 di setiap halaman.
 */
export const useSiklusAktif = (enabled = true, opsi?: LiveQueryOptions) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.siklus(),
    queryFn: api.siklus.aktif,
    staleTime: LIVE,
    enabled: opsi?.enabled ?? enabled,
    // Mesin menilai ulang tiap 5 menit dan saat alert baru datang; tajuk mengikuti tanpa muat ulang halaman.
    refetchInterval: opsi?.refetchInterval ?? 60_000,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
/** Kartu KPI; filter opsional (kabupaten, komoditas, periode), tanpa filter seluruh Aceh 14 hari terakhir. */
export const useKpiOperasional = (filter?: FilterOperasional, opsi?: LiveQueryOptions) => {
  useDataEnv();
  const f = bersihkanFilter(filter);
  return useQuery({
    queryKey: qk.operasional.kpi(f),
    queryFn: () => api.operasional.kpi(f),
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval ?? LIVE,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
/** Peta panas harga; filter opsional seperti KPI. */
export const useHeatmap = (filter?: FilterOperasional, opsi?: LiveQueryOptions) => {
  useDataEnv();
  const f = bersihkanFilter(filter);
  return useQuery({
    queryKey: qk.operasional.heatmap(f),
    queryFn: () => api.operasional.heatmap(f),
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval ?? LIVE * 2,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
export const useAktivitasLapangan = (opsi?: LiveQueryOptions) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.operasional.aktivitas(),
    queryFn: api.operasional.aktivitas,
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval ?? LIVE,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
/**
 * Aktivitas per petugas. `enabled` menunda permintaan sampai rinciannya diminta (daftar bisa ratusan petugas).
 * 403 (peran kustom tanpa `harga.lihat`) bersifat tetap: tidak diulang dan tidak dimuat ulang berkala.
 */
export const useAktivitasPetugas = (opsi: { kabupatenKode?: string; enabled?: boolean } = {}) => {
  useDataEnv();
  const { kabupatenKode, enabled = true } = opsi;
  return useQuery({
    queryKey: qk.operasional.petugas(kabupatenKode),
    queryFn: () => api.operasional.aktivitasPetugas(kabupatenKode),
    enabled,
    retry: false,
    refetchInterval: (q) => (q.state.error instanceof ApiError && q.state.error.status === 403 ? false : LIVE),
  });
};
/** Stok cold storage real-time per komoditas. Belum dipakai kartu UI. */
export const useStokOperasional = (saringan?: SaringanOperasional, opsi?: LiveQueryOptions) => {
  useDataEnv();
  const f = bersihkanFilter(saringan);
  return useQuery({
    queryKey: qk.operasional.stok(f),
    queryFn: () => api.operasional.stok(f),
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval ?? LIVE,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
/** Harga dan produksi di tingkat produsen. Belum dipakai kartu UI. */
export const useProdusenOperasional = (saringan?: SaringanOperasional) => {
  useDataEnv();
  const f = bersihkanFilter(saringan);
  return useQuery({ queryKey: qk.operasional.produsen(f), queryFn: () => api.operasional.produsen(f), refetchInterval: LIVE * 2 });
};
/** Pergerakan logistik dan rute aktif sepekan terakhir. Belum dipakai kartu UI. */
export const useLogistikOperasional = (saringan?: SaringanOperasional, opsi?: LiveQueryOptions) => {
  useDataEnv();
  const f = bersihkanFilter(saringan);
  return useQuery({
    queryKey: qk.operasional.logistik(f),
    queryFn: () => api.operasional.logistik(f),
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval ?? LIVE,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
export const usePembandingHarga = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.operasional.pembanding(), queryFn: api.operasional.pembandingHarga, refetchInterval: LIVE * 2 });
};
export const useCuacaTerbaru = (opsi?: LiveQueryOptions) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.operasional.cuaca(),
    queryFn: api.operasional.cuaca,
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval ?? LIVE * 10,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
export const useMarkerWilayah = (opsi?: LiveQueryOptions) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.operasional.marker(),
    queryFn: api.operasional.marker,
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
export const useRuteDistribusi = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.spasial.rute(), queryFn: api.spasial.rute });
};
/** Menghitung rencana distribusi; bila disimpan, daftar rute disegarkan. */
export function useOptimasiRute() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (p: OptimasiParams) => api.spasial.optimasi(p),
    onSuccess: (res) => {
      if (res.optimasiId) {
        qc.invalidateQueries({ queryKey: qk.spasial.rute() });
        qc.invalidateQueries({ queryKey: qk.spasial.riwayat() });
        toast.success("Rencana disimpan sebagai usulan rute", { description: "Tercatat di audit trail." });
      }
    },
    onError: (err) => {
      toast.error("Optimasi gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
export const useGeometriWilayah = (zoom: number) => {
  useDataEnv();
  return useQuery({ queryKey: qk.spasial.geometri(zoom), queryFn: () => api.spasial.geometri(zoom), staleTime: 60 * 60_000 });
};
export const useKandidatColdStorage = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.spasial.kandidat(), queryFn: api.spasial.kandidatColdStorage });
};
/** Neraca per wilayah untuk satu komoditas ("" = semua komoditas), periode terbaru. */
export const useNeracaWilayah = (komoditas: string, opsi?: { enabled?: boolean }) => {
  useDataEnv();
  return useQuery({ queryKey: qk.spasial.neraca(komoditas), queryFn: () => api.spasial.neraca(komoditas || undefined), enabled: opsi?.enabled ?? true, placeholderData: keepPreviousData });
};
/** Mencari kabupaten/kota untuk satu koordinat; galat (mis. 404 tanpa data wilayah) ditampilkan oleh pemanggil. */
export const useCariLokasi = () => useMutation({ mutationFn: (t: { lat: number; lng: number }) => api.spasial.lokasi(t.lat, t.lng) });
export const useRiwayatOptimasi = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.spasial.riwayat(), queryFn: api.spasial.riwayatOptimasi });
};
export const useTrenHarga = (kode: string, kab: string, opsi?: LiveQueryOptions) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.operasional.tren(kode, kab),
    queryFn: () => api.operasional.tren(kode, kab),
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
export const useRingkasanEksekutif = (opsi?: LiveQueryOptions) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.eksekutif.ringkasan(),
    queryFn: api.eksekutif.ringkasan,
    enabled: opsi?.enabled ?? true,
    refetchInterval: opsi?.refetchInterval,
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
/** Analisis tetangga & pemerataan inflasi; `komoditas` "" = semua komoditas. Izin `spasial.lihat`. */
export const usePemerataanInflasi = (komoditas = "", opsi?: { enabled?: boolean; periode?: string }) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.spasial.pemerataan(komoditas, opsi?.periode ?? ""),
    queryFn: () => getPemerataanInflasi(komoditas || undefined, opsi?.periode),
    enabled: opsi?.enabled ?? true,
    staleTime: 5 * 60_000,
    placeholderData: keepPreviousData,
  });
};
/** Simulasi what-if pemerataan; tidak menulis apa pun di server, jadi tidak ada invalidasi. */
export const useSimulasiPemerataan = () =>
  useMutation({
    mutationFn: (s: SkenarioPemerataan) => simulasiPemerataanInflasi(s),
    onError: (err) => {
      toast.error("Simulasi pemerataan gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
/** Proyeksi + XAI; `kabupaten` (opsional) memilih kab/kota, tanpa itu server memakai Kota Banda Aceh. */
export const useXai = (kode: string, enabled = true, kabupaten?: string) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.eksekutif.xai(kode, kabupaten),
    queryFn: () => api.eksekutif.xai(kode, kabupaten),
    placeholderData: (prev) => prev,
    enabled,
  });
};
export const useProyeksiRingkasan = (kabupaten?: string) => {
  useDataEnv();
  return useQuery({ queryKey: qk.prediksi.ringkasan(kabupaten), queryFn: () => api.prediksi.ringkasan(kabupaten) });
};
export const useModelPrediksi = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.prediksi.model(), queryFn: api.prediksi.model });
};
/** Akurasi prediksi yang terbit; `komoditas` null berarti semua komoditas. */
export const useEvaluasiModel = (komoditas: string | null) => {
  useDataEnv();
  return useQuery({ queryKey: qk.prediksi.evaluasi(komoditas), queryFn: () => api.prediksi.evaluasiModel(komoditas), staleTime: 300_000 });
};
/** Keadaan perhitungan evaluasi; begitu perhitungan selesai, hasil di halaman dimuat ulang. */
export const useStatusEvaluasi = () => {
  useDataEnv();
  const qc = useQueryClient();
  const status = useQuery({
    queryKey: qk.prediksi.statusEvaluasi(),
    queryFn: api.prediksi.statusEvaluasi,
    refetchInterval: (q) => (q.state.data?.berjalan ? 10_000 : 60_000),
  });
  const selesai = status.data?.selesai;
  const terlihat = useRef<string | null | undefined>(undefined);
  useEffect(() => {
    if (selesai === undefined) return;
    if (terlihat.current !== undefined && selesai && selesai !== terlihat.current)
      void qc.invalidateQueries({ queryKey: qk.prediksi.evaluasiAll() });
    terlihat.current = selesai;
  }, [selesai, qc]);
  return status;
};
/** Memulai perhitungan ulang evaluasi (izin `model.kelola` atau `sumber.kelola`). */
export function useHitungUlangEvaluasi() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => api.prediksi.hitungUlangEvaluasi(),
    onSuccess: (status) => {
      qc.setQueryData(qk.prediksi.statusEvaluasi(), status);
      toast.success("Evaluasi mulai dihitung", { description: "Hasil lama tetap tampil sampai selesai." });
    },
    onError: (err) => {
      void qc.invalidateQueries({ queryKey: qk.prediksi.statusEvaluasi() });
      toast.error("Evaluasi tidak bisa dimulai", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
/** Status layanan ML; `enabled` mencegah 403 bagi peran tanpa `prediksi.lihat`. */
export const useStatusMl = (enabled = true) => {
  useDataEnv();
  return useQuery({ queryKey: qk.prediksi.ml(), queryFn: api.prediksi.statusMl, enabled, staleTime: 30_000 });
};
/** Melatih model kandidat lalu menyegarkan registri; galat (mis. 503 layanan ML mati) ditampilkan sebagai toast. */
export function useLatihModel() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (komoditasKode: string) => api.prediksi.latih(komoditasKode),
    onSuccess: (m) => {
      qc.invalidateQueries({ queryKey: qk.prediksi.all() });
      toast.success(`Model kandidat ${m.versi} dilatih`, { description: `MAPE backtest ${teksPersen(m.mape)}. Promosikan setelah ditelaah.` });
    },
    onError: (err) => {
      toast.error("Pelatihan model gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
/**
 * Meramal ulang proyeksi satu komoditas dengan parameter model produksi. Galat (503 layanan ML mati,
 * 409 model produksi masih demo, 422 data kurang) ditampilkan dengan pesan server; hasilnya dibaca dari `data`.
 */
export function useSegarkanProyeksi() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (komoditasKode: string) => api.prediksi.segarkan(komoditasKode),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.prediksi.all() });
      qc.invalidateQueries({ queryKey: qk.eksekutif.xaiAll() });
    },
    onError: (err) => {
      toast.error("Proyeksi gagal disegarkan", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
/** Mengevaluasi proyeksi jatuh tempo; registri (MAPE realisasi) dimuat ulang. Hasilnya dibaca dari `data`. */
export function useEvaluasiPrediksi() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => api.prediksi.evaluasi(),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.prediksi.model() });
    },
    onError: (err) => {
      toast.error("Evaluasi akurasi gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
/** Mengunduh proyeksi satu komoditas (CSV). */
export function useUnduhProyeksi() {
  return useMutation({
    // Satu kode = kab/kota bawaan server; objek membawa kab/kota terpilih.
    mutationFn: (arg: string | { kode: string; kabupaten?: string }) =>
      typeof arg === "string" ? unduhProyeksiCsv(arg) : unduhProyeksiCsv(arg.kode, arg.kabupaten),
    onSuccess: () => toast.success("Proyeksi diunduh"),
    onError: (err) => {
      toast.error("Unduhan proyeksi gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
/** Daftar entri harga yang disaring server; `enabled` mencegah 403 bagi peran tanpa `harga.lihat`. */
export const useEntriHarga = (params: HargaParams = {}, enabled = true) =>
  useQuery({ queryKey: qk.harga.list(params), queryFn: () => api.harga.list(params), enabled, placeholderData: keepPreviousData });
/** Jumlah entri per status pada `hari` terakhir. */
export const useRingkasanHarga = (hari = 7, enabled = true) =>
  useQuery({ queryKey: qk.harga.ringkasan(hari), queryFn: () => api.harga.ringkasan(hari), enabled, refetchInterval: LIVE });
/** Riwayat entri milik pengguna yang masuk. */
export const useRiwayatHargaSaya = () => useQuery({ queryKey: qk.harga.saya(), queryFn: api.harga.saya });
/** Bukti dan bendera validasi otomatis satu entri. */
export const useDetailHarga = (id: string | undefined) =>
  useQuery({ queryKey: qk.harga.detail(id ?? ""), queryFn: () => api.harga.detail(id!), enabled: !!id });
/** Foto bukti satu entri. Foto asli cepat dilepas dari memori karena bisa 5 MB per berkas. */
export const useFotoHarga = (id: string, ukuran: UkuranFoto) =>
  useQuery({
    queryKey: qk.harga.foto(id, ukuran),
    queryFn: () => api.harga.foto(id, ukuran),
    staleTime: 5 * 60_000,
    // Berkas yang memang tidak ada (entri lama) atau di luar izin tidak akan muncul bila diminta lagi.
    retry: (gagal, e) => gagal < 1 && !(e instanceof ApiError && e.status < 500),
    ...(ukuran === "asli" ? { gcTime: 30_000 } : {}),
  });
/** Perpindahan status satu entri (timeline detail). */
export const useRiwayatStatus = (id: string | undefined) =>
  useQuery({ queryKey: qk.harga.riwayat(id ?? ""), queryFn: () => api.harga.riwayat(id!), enabled: !!id });
/** Jejak asal satu entri (pencatat, cek otomatis, validasi, publikasi, versi, rujukan audit). */
export const useLineageHarga = (id: string | undefined) =>
  useQuery({ queryKey: qk.harga.lineage(id ?? ""), queryFn: () => api.harga.lineage(id!), enabled: !!id });
export const useEwsList = (opsi?: LiveQueryOptions) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.ews.list(),
    queryFn: api.ews.list,
    enabled: opsi?.enabled ?? true,
    refetchInterval:
      opsi?.refetchInterval ??
      (MODE_MOCK ? false : (q) => (adaSinyalBelumDijembatani(q.state.data, false) ? 5_000 : false)),
    refetchIntervalInBackground: opsi?.refetchIntervalInBackground,
    placeholderData: keepPreviousData,
  });
};
/**
 * KRITIS berstatus BARU menurut server, terpisah dari daftar utama supaya pembaruan optimistis tidak pernah
 * menghilangkan toast atau banner. Polling dan fokus jendela adalah jaring pengaman bila aliran SSE terputus.
 */
export const useKritisBaru = (enabled: boolean) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.ews.kritisBaru(),
    queryFn: api.ews.kritisBaru,
    enabled,
    staleTime: 5_000,
    refetchInterval: MODE_MOCK ? false : (q) => (adaSinyalBelumDijembatani(q.state.data, false) ? 5_000 : LIVE),
    refetchOnWindowFocus: !MODE_MOCK,
  });
};
/** Alert lengkap dari server; mati bila `id` kosong. */
export const useEwsDetail = (id: string | null) =>
  useQuery({ queryKey: qk.ews.detail(id ?? ""), queryFn: () => api.ews.detail(id!), enabled: !!id, retry: false });
/** Riwayat perubahan status alert (timeline detail). */
export const useEwsRiwayat = (id: string | null) =>
  useQuery({ queryKey: qk.ews.riwayat(id ?? ""), queryFn: () => api.ews.riwayat(id!), enabled: !!id, retry: false });
export const useEwsAturan = () => useQuery({ queryKey: qk.ews.aturan(), queryFn: api.ews.aturan, staleTime: 5 * 60_000 });

/** Preferensi notifikasi pengguna; `enabled` mencegah 403 bagi peran tanpa `ews.akui`. */
export const usePreferensiNotifikasi = (enabled = true) =>
  useQuery({ queryKey: qk.ews.preferensi(), queryFn: api.ews.preferensi, enabled });

/** Menyimpan preferensi notifikasi; cache diganti dengan jawaban server. */
export function useSimpanPreferensi() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.ews.simpanPreferensi,
    onSuccess: (view) => {
      qc.setQueryData(qk.ews.preferensi(), view);
      toast.success("Preferensi notifikasi disimpan");
    },
    onError: (err) => toast.error("Preferensi gagal disimpan", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." }),
  });
}

/** Menyimpan ambang aturan. Galat (termasuk 409 versi usang) ditampilkan oleh pemanggil; aturan dimuat ulang dari server. */
export function useUbahAturanEws() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string; input: UbahAturanInput }) => api.ews.ubahAturan(id, input),
    onSuccess: () => toast.success("Ambang disimpan", { description: "Berlaku pada evaluasi berikutnya. Tercatat di audit trail." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.ews.aturan() }),
  });
}

/** Menjalankan rule engine sekarang lalu menyegarkan daftar alert. */
export function useEvaluasiEws() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.ews.evaluasi,
    onSuccess: (r) => {
      qc.invalidateQueries({ queryKey: qk.ews.list() });
      toast.success(`Evaluasi selesai: ${r.dibuat} alert baru, ${r.dinaikkan} naik tingkat`, {
        description: `${r.aturan} aturan aktif, ${r.diukur} kondisi diukur${r.galat ? `, ${r.galat} galat (lihat log server)` : ""}.`,
      });
    },
    onError: (err) => toast.error("Evaluasi gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." }),
  });
}
/** Kartu kanban. Dengan backend aktif disegarkan berkala agar perpindahan oleh pengguna lain muncul. */
export const useIntervensi = () =>
  useQuery({ queryKey: qk.intervensi.list(), queryFn: api.intervensi.list, staleTime: Infinity, refetchInterval: MODE_MOCK ? false : LIVE });
/** Permintaan persetujuan yang menunggu; disegarkan berkala agar keputusan pengguna lain muncul. */
export const usePersetujuan = (enabled = true) =>
  useQuery({ queryKey: qk.intervensi.persetujuan(), queryFn: () => api.intervensi.persetujuan("MENUNGGU"), enabled, refetchInterval: MODE_MOCK ? false : LIVE });

/** Definisi tahap dari server (kolom papan); jarang berubah. */
export const useTahapIntervensi = () =>
  useQuery({ queryKey: qk.intervensi.tahap(), queryFn: api.intervensi.tahap, staleTime: 5 * 60_000 });
/** Alur persetujuan berjenjang: rantai langkah dan izin tiap tahap persetujuan. */
export const useAlurPersetujuan = (enabled = true) =>
  useQuery({ queryKey: qk.intervensi.alur(), queryFn: api.intervensi.alur, enabled, staleTime: 5 * 60_000 });
/** Riwayat satu kartu; selalu dimuat ulang saat lembar detail dibuka agar pemindahan terbaru tampil. */
export const useRiwayatKartu = (id: string | undefined) =>
  useQuery({ queryKey: qk.intervensi.riwayat(id ?? ""), queryFn: () => api.intervensi.riwayat(id!), enabled: !!id, staleTime: 0, refetchOnMount: "always" });

/** Membuat kartu intervensi; papan dimuat ulang agar kartu baru muncul di tahap pertama siklusnya. */
export function useBuatIntervensi() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: BuatIntervensiInput) => api.intervensi.buat(input),
    onSuccess: (kartu) => toast.success("Intervensi ditambahkan", { description: `${labelKode(kartu)} masuk ke tahap pertama siklusnya. Tercatat di riwayat dan audit trail.` }),
    onError: (err) => toast.error("Intervensi gagal ditambahkan", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.intervensi.list() }),
  });
}

/** Mengajukan persetujuan pemindahan kartu; papan dan antrean dimuat ulang. */
export function useAjukanPersetujuan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, tahap, catatan }: { id: string; tahap: string; catatan?: string }) => api.intervensi.ajukan(id, tahap, catatan),
    onSuccess: (p) => toast.success("Persetujuan diajukan", { description: `${p.kartuJudul}: ${p.langkah.length} langkah persetujuan.` }),
    onError: (err) => toast.error("Pengajuan gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.intervensi.persetujuan() }),
  });
}

/** Memutuskan langkah persetujuan; kartu dapat berpindah tahap, jadi papan ikut dimuat ulang. */
export function usePutusPersetujuan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, keputusan, catatan }: { id: string; keputusan: KeputusanPersetujuan; catatan?: string }) => api.intervensi.putus(id, keputusan, catatan),
    onSuccess: (p, { keputusan }) => {
      const selesai = p.status !== "MENUNGGU";
      toast.success(keputusan === "SETUJU" ? (selesai ? "Persetujuan selesai" : "Langkah disetujui") : "Permintaan ditolak", {
        description: selesai && keputusan === "SETUJU" && p.tahapTujuan ? "Kartu dipindahkan ke tahap tujuan." : `${p.kartuJudul}. Tercatat di audit trail.`,
      });
    },
    onError: (err) => toast.error("Keputusan gagal disimpan", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." }),
    onSettled: () => {
      qc.invalidateQueries({ queryKey: qk.intervensi.persetujuan() });
      qc.invalidateQueries({ queryKey: qk.intervensi.list() });
    },
  });
}

/**
 * Menugaskan kartu ke diri sendiri atau mengeskalasinya (aksi massal); toast merangkum hasil per kartu
 * dan papan dimuat ulang karena versi kartu berubah.
 */
export function useAksiKartu() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ aksi, ids }: { aksi: AksiKartu; ids: string[]; label: string }) => api.intervensi.aksi(aksi, ids),
    onSuccess: (res, { label }) => {
      const { judul, deskripsi } = ringkasHasilKartu(label, res);
      (res.berhasil ? toast.success : toast.warning)(judul, { description: deskripsi });
    },
    onError: (err) => toast.error("Aksi gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.intervensi.list() }),
  });
}

/**
 * Satu layar cold storage. `keepPreviousData` menahan tampilan lama saat
 * pindah halaman/urutan/filter agar tabel tidak berkedip; kartu fasilitas
 * ikut disegarkan tiap menit untuk telemetri suhu.
 */
export const useColdStorage = (params: ColdStorageParams, enabled = true) =>
  useQuery({
    queryKey: qk.coldStorage.list(params),
    queryFn: () => api.coldStorage.list(params),
    enabled,
    placeholderData: keepPreviousData,
    // Berhenti memuat ulang otomatis setelah galat (mis. sesi berakhir) agar tidak
    // menembak BFF tiap menit; dilanjutkan begitu "Coba lagi" atau perubahan kriteria berhasil.
    refetchInterval: (query) => (query.state.status === "error" ? false : 60_000),
  });
export const useSumberData = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.sumber.list(), queryFn: api.sumber.list });
};
/** Sumber lengkap dari server (dimuat ulang bersama katalog lewat prefix key). */
export const useSumberDetail = (id: string | null) =>
  useQuery({ queryKey: qk.sumber.detail(id ?? ""), queryFn: () => api.sumber.detail(id!), enabled: !!id, retry: false });
export const useSumberPipeline = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.sumber.pipeline(), queryFn: api.sumber.pipeline, refetchInterval: LIVE * 2 });
};
/** Riwayat eksekusi; dimuat ulang tiap 2 detik selama masih ada run BERJALAN. */
export const useSumberEksekusi = (id: string | null) =>
  useQuery({
    queryKey: qk.sumber.eksekusi(id ?? ""),
    queryFn: () => api.sumber.eksekusi(id!),
    enabled: !!id,
    refetchInterval: (query) => (query.state.data?.some((e) => e.status === "BERJALAN") ? 2_000 : false),
  });
export const useSumberSampel = (id: string | null) =>
  useQuery({ queryKey: qk.sumber.sampel(id ?? ""), queryFn: () => api.sumber.sampel(id!), enabled: !!id });

/** Jalankan ingestion sebuah sumber sekarang, lalu segarkan riwayat dan katalog. */
export function useSumberJalankan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.sumber.jalankan(id),
    onSuccess: (_, id) => {
      qc.invalidateQueries({ queryKey: qk.sumber.eksekusi(id) });
      qc.invalidateQueries({ queryKey: qk.sumber.sampel(id) });
      qc.invalidateQueries({ queryKey: qk.sumber.list() });
      toast.success("Ingestion dimulai", { description: "Hasilnya muncul di riwayat eksekusi. Tercatat di audit trail." });
    },
    onError: (err) => {
      toast.error("Tidak bisa menjalankan sumber", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}

/** Jeda atau lanjutkan sumber lalu segarkan katalog dari server. */
export function useSumberBulk() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ aksi, ids }: { aksi: SumberBulkAksi; ids: string[]; label: string }) => api.sumber.bulk(aksi, ids),
    onSuccess: (res, { label }) => {
      qc.invalidateQueries({ queryKey: qk.sumber.list() });
      toast.success(`${label}: ${res.berhasil.toLocaleString("id-ID")} sumber`, {
        description: res.gagal ? `${res.gagal} sumber tidak berubah (tidak ada, atau sudah dalam status itu).` : "Tercatat di audit trail.",
      });
    },
    onError: (err) => {
      toast.error("Aksi massal gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}

/** Mengunduh laporan KPI (CSV) bulan berjalan. */
export function useEksporKpi() {
  return useMutation({
    mutationFn: unduhLaporanKpi,
    onSuccess: () => toast.success("Laporan KPI diunduh", { description: "Ekspor tercatat di audit trail." }),
    onError: (err) => {
      toast.error("Ekspor laporan gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
export const useKpi = () => {
  useDataEnv();
  return useQuery({ queryKey: qk.kpi.list(), queryFn: api.kpi.list, staleTime: 60_000 });
};
/** Riwayat satu indikator; baru diminta saat `kode` terisi (lembar detail terbuka). */
export const useKpiRiwayat = (kode: string | undefined) => {
  useDataEnv();
  return useQuery({ queryKey: qk.kpi.riwayat(kode ?? ""), queryFn: () => api.kpi.riwayat(kode as string), enabled: !!kode, staleTime: 60_000 });
};
export const usePengguna = (search?: string) =>
  useQuery({
    queryKey: qk.pengguna.list(search),
    queryFn: () => (MODE_MOCK ? api.pengguna.list() : penggunaApi.list({ search })),
  });
/**
 * Satu halaman daftar pengguna yang dicari, disaring, diurutkan, dan dipaginasi server. Halaman sebelumnya tetap
 * tampil selama halaman baru dimuat (tabel tidak berkedip), dan `isPlaceholderData` menandainya.
 */
export const usePenggunaHalaman = (state: StateTabelPengguna) =>
  useQuery({
    queryKey: qk.pengguna.halaman(kunciCachePengguna(state)),
    queryFn: () => (MODE_MOCK ? api.pengguna.halaman(state) : penggunaApi.daftar(state)),
    placeholderData: keepPreviousData,
  });
/** Riwayat perubahan peran satu pengguna dari audit trail; mati bila `id` kosong. Tanpa cache agar selalu segar. */
export const useRiwayatPeran = (id: string | null) =>
  useQuery({ queryKey: qk.pengguna.riwayatPeran(id ?? ""), queryFn: () => api.pengguna.riwayatPeran(id!), enabled: !!id, retry: false, gcTime: 0 });
/** Pengguna lengkap dari server untuk dialog ubah; mati bila `id` kosong. Tanpa cache (gcTime 0): formulir selalu memakai data terbaru. */
export const usePenggunaDetail = (id: string | null) =>
  useQuery({ queryKey: qk.pengguna.detail(id ?? ""), queryFn: () => api.pengguna.detail(id!), enabled: !!id, retry: false, gcTime: 0 });
export const useKatalogAkses = () => useQuery({ queryKey: qk.rbac.katalog(), queryFn: api.rbac.katalog, staleTime: 5 * 60_000 });
/** Audit trail dengan filter dan paginasi cursor di server; `fetchNextPage` memuat halaman berikutnya. */
export const useAudit = (filter: AuditFilter) =>
  useInfiniteQuery({
    queryKey: qk.audit.list(filter),
    queryFn: ({ pageParam }) => api.audit.page(filter, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.nextCursor,
    placeholderData: keepPreviousData,
  });
/** Detail satu entri audit (dengan diff); kosong sampai `id` dipilih. */
export const useAuditDetail = (id: string | undefined) =>
  useQuery({
    queryKey: qk.audit.detail(id ?? ""),
    queryFn: () => api.audit.detail(id as string),
    enabled: !!id,
    staleTime: Infinity, // baris audit tidak pernah berubah
  });
/** Status integritas rantai hash audit (verifikasi terakhir, partisi, arsip); berubah sekali per putaran verifikasi. */
export const useIntegritasAudit = () =>
  useQuery({ queryKey: qk.audit.integritas(), queryFn: api.audit.integritas, staleTime: 60_000 });
/** Ekspor CSV sesuai filter yang sedang aktif. */
export function useEksporAudit() {
  return useMutation({
    mutationFn: (filter: AuditFilter) => api.audit.ekspor(filter),
    onSuccess: (res) =>
      res.terpotong
        ? toast.warning(`Ekspor dipotong pada ${res.baris.toLocaleString("id-ID")} baris`, { description: "Persempit filter (rentang tanggal, aksi) untuk mendapat sisanya." })
        : toast.success(`${res.baris.toLocaleString("id-ID")} baris diekspor`, { description: "Ekspor tercatat di audit trail." }),
    onError: (err) => {
      toast.error("Ekspor gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}
/** Daftar brief; dimuat ulang berkala selama ada brief yang masih disusun server (DIPROSES). */
export const useBriefs = () =>
  useQuery({
    queryKey: qk.brief.list(),
    queryFn: api.brief.list,
    refetchInterval: (query) => (query.state.status !== "error" && query.state.data?.some((b) => b.status === "DIPROSES") ? 3000 : false),
  });
/** Brief lengkap; dipantau tiap 2 detik selama server masih menyusun drafnya (status DIPROSES). */
export const useBriefDetail = (id: string | undefined) =>
  useQuery({
    queryKey: qk.brief.detail(id ?? ""),
    queryFn: () => api.brief.detail(id!),
    enabled: !!id,
    refetchInterval: (query) => (query.state.status !== "error" && query.state.data?.status === "DIPROSES" ? 2000 : false),
  });
/** Memulai penyusunan draf brief (juga untuk mengulang brief GAGAL); galat ditampilkan oleh pemanggil (dialog generator). */
export function useSusunBrief() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (periode: string) => api.brief.susun(periode),
    onSuccess: () => qc.invalidateQueries({ queryKey: qk.brief.list() }),
  });
}
export const useTugasSaya = () => useQuery({ queryKey: qk.tugas.saya(), queryFn: api.tugas.saya });
/** Detail tugas dengan status terisi tiap komoditas; gagal (mis. offline) tidak diulang agar sheet cepat jatuh ke data daftar. */
export const useTugasDetail = (id: string | null) =>
  useQuery({ queryKey: qk.tugas.detail(id ?? ""), queryFn: () => api.tugas.detail(id!), enabled: !!id, retry: false });
/** Master data; `enabled` memuat hanya entitas yang sedang dibuka. */
export const useMasterKomoditas = (enabled = true) => useQuery({ queryKey: qk.master.komoditas(), queryFn: api.master.komoditas, enabled });
export const useMasterWilayah = (enabled = true) => useQuery({ queryKey: qk.master.wilayah(), queryFn: api.master.wilayah, enabled });
export const useMasterPasar = (enabled = true) => useQuery({ queryKey: qk.master.pasar(), queryFn: api.master.pasar, enabled });
/** Pelaku aksi untuk mode mock (server membaca pelaku dari token). */
function useAktorMaster() {
  const sesi = useOptionalSession();
  return sesi ? { id: sesi.id, nama: sesi.nama } : null;
}
/** Ajukan/setujui/arsipkan komoditas; daftar dimuat ulang dari server, kode yang ditolak dilaporkan satu per satu. */
export function useBulkMasterKomoditas() {
  const qc = useQueryClient();
  const aktor = useAktorMaster();
  return useMutation({
    mutationFn: ({ aksi, kode }: { aksi: MasterBulkAksi; kode: string[] }) => api.master.bulkKomoditas(aksi, kode, aktor),
    onSuccess: (hasil, { aksi }) => {
      const kata = MASTER_BULK_LABEL[aksi];
      if (hasil.berhasil > 0) toast.success(`${hasil.berhasil.toLocaleString("id-ID")} komoditas ${kata}`, { description: hasil.gagal ? undefined : "Tercatat di audit trail." });
      if (hasil.gagal > 0) toast.error(`${hasil.gagal.toLocaleString("id-ID")} komoditas ditolak`, { description: ringkasDitolak(hasil.ditolak) });
    },
    onError: (err) => toast.error("Aksi master data gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.master.all() }),
  });
}

/* Detail, referensi, dan usulan perubahan master (04-B/04-C). Detail yang gagal tidak diulang agar sheet cepat menampilkan galat. */
export const useKomoditasDetail = (kode: string | null) =>
  useQuery({ queryKey: qk.master.komoditasDetail(kode ?? ""), queryFn: () => api.master.komoditasDetail(kode!), enabled: !!kode, retry: false });
export const usePasarDetail = (kode: string | null) =>
  useQuery({ queryKey: qk.master.pasarDetail(kode ?? ""), queryFn: () => api.master.pasarDetail(kode!), enabled: !!kode, retry: false });
export const useWilayahDetail = (kode: string | null) =>
  useQuery({ queryKey: qk.master.wilayahDetail(kode ?? ""), queryFn: () => api.master.wilayahDetail(kode!), enabled: !!kode, retry: false });
/** Satu halaman kecamatan dari server; halaman lama tetap tampil selagi halaman baru dimuat. */
export const useKecamatanHalaman = (params: KecamatanParams) =>
  useQuery({ queryKey: qk.master.kecamatan(params), queryFn: () => api.master.kecamatan(params), placeholderData: keepPreviousData });
/** Seluruh kecamatan satu kabupaten/kota (pilihan di form pasar). */
export const useKecamatanKabupaten = (kabupatenKode: string | null) =>
  useQuery({ queryKey: qk.master.kecamatanKabupaten(kabupatenKode ?? ""), queryFn: () => api.master.kecamatanKabupaten(kabupatenKode!), enabled: !!kabupatenKode, staleTime: 5 * 60_000 });
/** Satu kecamatan menurut kode (nama untuk kode di tabel diff); kode kosong tidak memuat apa pun. */
export const useKecamatanByKode = (kode: string | null | undefined) =>
  useQuery({ queryKey: qk.master.kecamatanDetail(kode ?? ""), queryFn: () => api.master.kecamatanDetail(kode!), enabled: !!kode, staleTime: Infinity, retry: false });
export const useSatuan = (enabled = true) => useQuery({ queryKey: qk.master.satuan(), queryFn: api.master.satuan, enabled, staleTime: 5 * 60_000 });
export const usePedagangHalaman = (params: PedagangParams) =>
  useQuery({ queryKey: qk.master.pedagang(params), queryFn: () => api.master.pedagang(params), placeholderData: keepPreviousData });
export const usePerubahanHalaman = (params: PerubahanParams) =>
  useQuery({ queryKey: qk.master.perubahan(params), queryFn: () => api.master.perubahan(params), placeholderData: keepPreviousData });
export const usePerubahanDetail = (id: string | null) =>
  useQuery({ queryKey: qk.master.perubahanDetail(id ?? ""), queryFn: () => api.master.perubahanDetail(id!), enabled: !!id, retry: false });
/** Jumlah usulan yang menunggu keputusan (lencana navigasi); hanya untuk pemegang izin persetujuan. */
export const useJumlahUsulanMenunggu = (enabled: boolean) =>
  useQuery({ queryKey: qk.master.perubahanMenunggu(), queryFn: api.master.jumlahMenunggu, enabled, refetchInterval: 60_000 });

/**
 * Mengajukan usulan ubah/tambah. Toast hanya untuk berhasil; galat tampil di dialog (400 per field, 409
 * USULAN_MENUNGGU/KODE_SUDAH_ADA/STATUS_TIDAK_SESUAI). Semua query master disegarkan sesudahnya.
 */
export function useAjukanPerubahanMaster() {
  const qc = useQueryClient();
  const aktor = useAktorMaster();
  return useMutation({
    mutationFn: (body: UsulanBody) => api.master.ajukan(body, aktor),
    onSuccess: (p) =>
      toast.success(p.jenis === "TAMBAH" ? "Usulan data baru diajukan" : "Usulan perubahan diajukan", { description: "Menunggu keputusan pemegang izin persetujuan." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.master.all() }),
  });
}
export function useSetujuiPerubahanMaster() {
  const qc = useQueryClient();
  const aktor = useAktorMaster();
  return useMutation({
    mutationFn: (id: string) => api.master.setujui(id, aktor),
    onSuccess: (p) => toast.success("Usulan disetujui", { description: `${ENTITAS_LABEL[p.entitas]} ${p.entitasNama ?? p.entitasId} kini versi ${p.versi}. Tercatat di audit trail.` }),
    onError: (err) => toast.error("Usulan tidak dapat disetujui", { description: pesanGalatMaster(err) }),
    // Juga saat gagal (mis. USULAN_KEDALUWARSA, BUKAN_MENUNGGU): daftar dimuat ulang agar keadaan terbaru tampil.
    onSettled: () => qc.invalidateQueries({ queryKey: qk.master.all() }),
  });
}
/** Menolak usulan dengan alasan; galat tampil di dialog penolakan, bukan toast. */
export function useTolakPerubahanMaster() {
  const qc = useQueryClient();
  const aktor = useAktorMaster();
  return useMutation({
    mutationFn: ({ id, alasan }: { id: string; alasan: string }) => api.master.tolak(id, alasan, aktor),
    onSuccess: () => toast.success("Usulan ditolak", { description: "Alasan penolakan tersimpan dan tampil bagi pengaju." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.master.all() }),
  });
}
export function useBatalkanPerubahanMaster() {
  const qc = useQueryClient();
  const aktor = useAktorMaster();
  return useMutation({
    mutationFn: ({ id, alasan }: { id: string; alasan?: string }) => api.master.batalkan(id, alasan, aktor),
    onSuccess: () => toast.success("Usulan dibatalkan"),
    onError: (err) => toast.error("Usulan tidak dapat dibatalkan", { description: pesanGalatMaster(err) }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.master.all() }),
  });
}
/** Menghapus komoditas/pasar; galat 409 tampil di dialog konfirmasi. */
export function useHapusMaster() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ entitas, kode }: { entitas: EntitasPerubahan; kode: string }) => api.master.hapus(entitas, kode),
    onSuccess: (_, { entitas, kode }) => toast.success(`${ENTITAS_LABEL[entitas]} ${kode} dihapus`, { description: "Tercatat di audit trail." }),
    onSettled: () => qc.invalidateQueries({ queryKey: qk.master.all() }),
  });
}

/**
 * Mutasi aksi massal dengan pembaruan optimistis.
 * `patch` mengubah baris terpilih di cache; rollback otomatis bila gagal.
 */
export function useBulkAction<T extends { id: string }>(opts: {
  sumber: string;
  queryKey: QueryKey;
  patch?: (row: T, aksi: string) => T | null; // null = hapus dari daftar
  /** Segarkan query berawalan key ini dari server setelah selesai (tidak di mode mock). */
  invalidate?: QueryKey;
  /** Dipanggil setelah server menerima aksi. */
  saatBerhasil?: (ids: string[]) => void;
}) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ aksi, ids, alasan }: { aksi: string; ids: string[]; label: string; alasan?: string }) => bulk(opts.sumber, aksi, ids, alasan),
    onMutate: async ({ aksi, ids }) => {
      await qc.cancelQueries({ queryKey: opts.queryKey });
      const prev = qc.getQueryData<T[]>(opts.queryKey);
      if (prev && opts.patch) {
        const set = new Set(ids);
        qc.setQueryData<T[]>(opts.queryKey, prev.flatMap((r) => (set.has(r.id) ? (opts.patch!(r, aksi) ?? []) : [r])));
      }
      return { prev };
    },
    onError: (err, _v, ctx) => {
      if (ctx?.prev) qc.setQueryData(opts.queryKey, ctx.prev);
      toast.error("Aksi massal gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
    onSuccess: (res, { label, ids }) => {
      opts.saatBerhasil?.(ids);
      toast.success(`${label}: ${res.berhasil.toLocaleString("id-ID")} data`, {
        description: res.gagal ? `${res.gagal} data dilewati: ${ringkasSebab(res.rincian) || "status atau pemisahan tugas"}.` : "Tercatat di audit trail.",
      });
    },
    onSettled: () => {
      if (opts.invalidate && !MODE_MOCK) qc.invalidateQueries({ queryKey: opts.invalidate });
    },
  });
}

/**
 * Aksi massal alert EWS. Tanpa `patch` tidak ada pembaruan optimistis. Daftar KRITIS (toast dan banner) hanya berubah
 * dari jawaban server lewat invalidasi; mode mock tidak punya server, jadi ia dikurangi setelah aksi berhasil.
 */
export function useAksiEws(patch?: (row: EwsAlert, aksi: string) => EwsAlert | null) {
  const qc = useQueryClient();
  return useBulkAction<EwsAlert>({
    sumber: "ews",
    queryKey: qk.ews.list(),
    invalidate: qk.ews.all(),
    patch,
    saatBerhasil: (ids) => {
      if (MODE_MOCK) qc.setQueryData<EwsAlert[]>(qk.ews.kritisBaru(), (lama) => lama?.filter((a) => !ids.includes(a.id)));
    },
  });
}

// ── Mutasi prediksi ───────────────────────────────────────────────────

/** Promosi/arsip model; menyegarkan registri dan proyeksi (model produksi menentukan proyeksi yang tampil). */
export function useAksiModel() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ aksi, ids }: { aksi: AksiModel; ids: string[]; label: string }) => api.prediksi.aksiModel(aksi, ids),
    onSuccess: (res, { label }) => {
      qc.invalidateQueries({ queryKey: qk.prediksi.all() });
      qc.invalidateQueries({ queryKey: qk.eksekutif.xaiAll() });
      toast.success(`${label}: ${res.berhasil.toLocaleString("id-ID")} model`, { description: res.berhasil ? "Tercatat di audit trail." : undefined });
      if (res.gagal) toast.warning(`${res.gagal} model dilewati`, { description: res.detail.map((d) => d.alasan).join("; ") });
    },
    onError: (err) => {
      toast.error("Aksi model gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}

/** Menghitung simulasi skenario di server; hasilnya dibaca dari `data` mutasi. */
export function useSimulasi() {
  return useMutation({
    mutationFn: (input: SimulasiInput) => api.prediksi.simulasi(input),
    onError: (err) => {
      toast.error("Simulasi gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}

// ── Mutasi pengguna ───────────────────────────────────────────────────

/** Aksi massal pengguna — memanggil BFF lalu menyegarkan daftar. */
export function usePenggunaBulk() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ aksi, ids }: { aksi: BulkAksi; ids: string[]; label: string }) =>
      MODE_MOCK
        ? mockDelay({ berhasil: ids.length, gagal: 0 }, 500, 1100)
        : penggunaApi.bulk(aksi, ids),
    onSuccess: (res, { label }) => {
      qc.invalidateQueries({ queryKey: qk.pengguna.all() });
      toast.success(`${label}: ${res.berhasil.toLocaleString("id-ID")} pengguna`, {
        description: res.gagal
          ? `${res.gagal} pengguna gagal diproses.`
          : "Tercatat di audit trail.",
      });
    },
    onError: (err) => {
      toast.error("Aksi massal gagal", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

export function useCreatePengguna() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: CreatePenggunaInput) => penggunaApi.create(input),
    onSuccess: (_res, input) => {
      qc.invalidateQueries({ queryKey: qk.pengguna.all() });
      toast.success("Pengguna dibuat", { description: `${input.nama} (${input.email})` });
    },
    onError: (err) => {
      toast.error("Gagal membuat pengguna", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

export function useUpdatePengguna() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string; input: UpdatePenggunaInput }) =>
      penggunaApi.update(id, input),
    onSuccess: (row) => {
      qc.invalidateQueries({ queryKey: qk.pengguna.all() });
      toast.success("Perubahan disimpan", { description: row.nama });
    },
    onError: (err) => {
      toast.error("Gagal menyimpan perubahan", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

export function useDeletePengguna() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => penggunaApi.remove(id),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.pengguna.all() });
      toast.success("Pengguna dihapus", { description: "Tercatat di audit trail." });
    },
    onError: (err) => {
      toast.error("Gagal menghapus pengguna", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

export function useResetPasswordPengguna() {
  return useMutation({
    mutationFn: ({ id, password }: { id: string; password: string }) =>
      penggunaApi.resetPassword(id, password),
    onSuccess: () => {
      toast.success("Kata sandi direset", {
        description: "Sesi pengguna diakhiri — mereka harus masuk ulang.",
      });
    },
    onError: (err) => {
      toast.error("Gagal mereset kata sandi", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

/** Membuka kunci login pengguna (lockout) lalu menyegarkan daftar agar lencana "Terkunci" hilang. */
export function useBukaKunciPengguna() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id }: { id: string; nama: string }) =>
      MODE_MOCK
        ? mockDelay({ id, terkunci_sebelumnya: true }, 300, 700)
        : penggunaApi.bukaKunci(id),
    onSuccess: (_res, { nama }) => {
      qc.invalidateQueries({ queryKey: qk.pengguna.all() });
      toast.success("Kunci dibuka", {
        description: `${nama} dapat masuk lagi. Tercatat di audit trail.`,
      });
    },
    onError: (err) => {
      toast.error("Gagal membuka kunci", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

/** Reset MFA oleh admin lalu menyegarkan daftar (kolom MFA) dan riwayat; toast gagal datang dari sini. */
export function useResetMfaPengguna() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id }: { id: string; nama: string }) => (MODE_MOCK ? mockDelay({ id, mfa_aktif_sebelumnya: true, sesi_dicabut: 1 }, 300, 700) : penggunaApi.resetMfa(id)),
    onSuccess: (res, { nama }) => {
      qc.invalidateQueries({ queryKey: qk.pengguna.all() });
      toast.success("MFA direset", {
        description: res.mfa_aktif_sebelumnya
          ? `${nama} masuk dengan kata sandi dan mendaftarkan autentikator baru. ${res.sesi_dicabut.toLocaleString("id-ID")} sesi diakhiri. Tercatat di audit trail.`
          : `${nama} memang belum memakai MFA, tidak ada yang berubah. Tercatat di audit trail.`,
      });
    },
    onError: (err) => {
      toast.error("Gagal mereset MFA", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

export function useAssignRolePengguna() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, peran }: { id: string; peran: Role }) =>
      penggunaApi.assignRole(id, peran),
    onSuccess: (row) => {
      qc.invalidateQueries({ queryKey: qk.pengguna.all() });
      toast.success("Peran diperbarui", { description: `${row.nama} → ${ROLES[row.role].label}` });
    },
    onError: (err) => {
      toast.error("Gagal memperbarui peran", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

// ── Mutasi cold storage ───────────────────────────────────────────────

/** Detail satu fasilitas (riwayat suhu, lot, transaksi); kosong sampai `id` dipilih. */
export const useFasilitasDetail = (id: string | undefined) =>
  useQuery({
    queryKey: qk.coldStorage.detail(id ?? ""),
    queryFn: () => api.coldStorage.detail(id as string),
    enabled: !!id,
    refetchInterval: LIVE,
  });

/** Mencatat transaksi stok lalu menyegarkan kartu, tabel, dan detail. */
export function useCatatTransaksi() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (p: TransaksiPayload) => api.coldStorage.transaksi(p),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.coldStorage.all() });
      toast.success("Transaksi stok tercatat", { description: "Tercatat di audit trail." });
    },
    onError: (err) => {
      toast.error("Transaksi gagal", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}

/** Mengubah kapasitas/batas alarm/status fasilitas lalu menyegarkan kartu dan detail. */
export function useUbahFasilitas(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (p: UbahFasilitasPayload) => api.coldStorage.ubahFasilitas(id, p),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.coldStorage.all() });
      toast.success("Fasilitas diperbarui", { description: "Tercatat di audit trail." });
    },
    onError: (err) => {
      toast.error("Fasilitas tidak dapat diubah", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}

/** Mencatat pembacaan suhu manual lalu menyegarkan detail dan kartu fasilitas. */
export function useCatatTelemetri() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (p: PembacaanManualPayload) => api.coldStorage.catatTelemetri(p),
    onSuccess: () => qc.invalidateQueries({ queryKey: qk.coldStorage.all() }),
    onError: (err) => {
      toast.error("Suhu tidak dapat dicatat", { description: err instanceof Error ? err.message : "Coba lagi beberapa saat." });
    },
  });
}

/** Aksi massal pada lot stok — memanggil BFF lalu menyegarkan data layar. */
export function useColdStorageBulk() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ action, rows }: { action: ColdStorageBulkAction; rows: StokColdStorage[]; label: string }) =>
      api.coldStorage.bulk(action, rows),
    onSuccess: (res, { label }) => {
      qc.invalidateQueries({ queryKey: qk.coldStorage.all() });
      toast.success(`${label}: ${res.berhasil.toLocaleString("id-ID")} lot (${formatAngka(res.volumeTon, 1)} ton)`, {
        description: res.gagal ? `${res.gagal} lot tidak ditemukan — muat ulang halaman untuk melihat data terbaru.` : "Tercatat di audit trail.",
      });
    },
    onError: (err) => {
      toast.error("Aksi massal gagal", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

// ── Pipeline & Crawler (Medallion Bronze / ml_predictions & trigger realtime) ─

export const useCrawlerFreshness = () => {
  useDataEnv();
  return useQuery({
    queryKey: qk.crawler.freshness(),
    queryFn: getCrawlerFreshness,
    refetchInterval: LIVE,
  });
};

export const useMlCycles = (limit = 24) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.crawler.cycles(limit),
    queryFn: () => listMlCycles(limit),
    refetchInterval: LIVE,
  });
};

export const usePipelineJobs = (enabled = true) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.crawler.jobs(),
    queryFn: getPipelineJobs,
    enabled,
    refetchInterval: (q) => {
      const d = q.state.data;
      return d && (d.crawler.berjalan || d.pipeline.berjalan || d.chain.aktif) ? 2_500 : 15_000;
    },
  });
};

export function useTriggerCrawler() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: {
      sumber?: string[];
      gagal_saja?: boolean;
      lanjut_ml?: boolean;
      force?: boolean;
      mode?: "harian" | "full_backfill";
      from?: string;
      to?: string;
    }) => triggerCrawlerJob(input),
    onSuccess: (snap, vars) => {
      qc.setQueryData(qk.crawler.jobs(), snap);
      qc.invalidateQueries({ queryKey: qk.crawler.freshness() });
      qc.invalidateQueries({ queryKey: qk.sumber.list() });
      toast.success(
        vars.mode === "full_backfill"
          ? "Backfill riwayat dimulai"
          : vars.lanjut_ml
            ? "Crawler -> ML Pipeline dimulai"
            : "Crawler manual dimulai",
        { description: "Pantau progres dan log eksekusi secara langsung di panel status." },
      );
    },
    onError: (err) => {
      toast.error("Gagal menjalankan crawler", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

export function useTriggerPipeline() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => triggerPipelineJob(),
    onSuccess: (snap) => {
      qc.setQueryData(qk.crawler.jobs(), snap);
      qc.invalidateQueries({ queryKey: qk.crawler.cycles(24) });
      toast.success("Training ulang ML ml_predictions dimulai", {
        description: "Hasil model & proyeksi akan otomatis diperbarui begitu siklus selesai.",
      });
    },
    onError: (err) => {
      toast.error("Gagal memicu ML pipeline", {
        description: err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}

// ── Titik spasial desa & input langsung Superadmin ───────────────────────────

export const useTitikDesa = (jenis?: JenisTitikDesa, enabled = true) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.spasial.titikDesa(jenis),
    queryFn: () => listTitikDesa(jenis),
    enabled,
  });
};

export interface JarakSpasialQueryParams {
  asalKode?: string;
  tujuanKode?: string;
  asalLat: number;
  asalLng: number;
  tujuanLat?: number;
  tujuanLng?: number;
  faktorJalan?: number;
  profil?: "truck" | "auto";
}

export const useJarakSpasial = (
  params: JarakSpasialQueryParams | null,
  enabled = true,
) => {
  useDataEnv();
  const keyParams = params
    ? {
        asal_kode: params.asalKode ?? "",
        tujuan_kode: params.tujuanKode ?? "",
        asal_lat: Number(params.asalLat.toFixed(4)),
        asal_lng: Number(params.asalLng.toFixed(4)),
        tujuan_lat:
          params.tujuanLat !== undefined
            ? Number(params.tujuanLat.toFixed(4))
            : null,
        tujuan_lng:
          params.tujuanLng !== undefined
            ? Number(params.tujuanLng.toFixed(4))
            : null,
        faktor_jalan: params.faktorJalan ?? 1.3,
        profil: params.profil ?? "truck",
      }
    : { empty: true };
  return useQuery({
    queryKey: qk.spasial.jarak(keyParams),
    queryFn: () => hitungJarakSpasial(params!),
    placeholderData: keepPreviousData,
    enabled: Boolean(params) && enabled,
    staleTime: 60_000,
  });
};

export const useGangguanJalan = (aktif?: boolean, enabled = true) => {
  useDataEnv();
  return useQuery({
    queryKey: qk.spasial.gangguanJalan(aktif),
    queryFn: () => listGangguanJalan(aktif),
    enabled,
  });
};

export function useCreateGangguanJalan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (payload: CreateGangguanInput) => createGangguanJalan(payload),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["spasial", "gangguan-jalan"] });
      qc.invalidateQueries({ queryKey: ["spasial", "jarak"] });
      toast.success("Titik gangguan jalan dicatat", {
        description: "Kalkulasi rute otomatis menyesuaikan pengalihan jalan.",
      });
    },
    onError: (err) => {
      toast.error("Gagal mencatat gangguan jalan", {
        description: err instanceof Error ? err.message : "Periksa kembali isian.",
      });
    },
  });
}

export function useUpdateGangguanJalan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, payload }: { id: string; payload: UpdateGangguanInput }) =>
      updateGangguanJalan(id, payload),
    onSuccess: (_res, vars) => {
      qc.invalidateQueries({ queryKey: ["spasial", "gangguan-jalan"] });
      qc.invalidateQueries({ queryKey: ["spasial", "jarak"] });
      toast.success(
        vars.payload.aktif === false
          ? "Gangguan jalan ditandai selesai"
          : "Status gangguan jalan diperbarui",
      );
    },
    onError: (err) => {
      toast.error("Gagal memperbarui gangguan jalan", {
        description: err instanceof Error ? err.message : "Coba lagi.",
      });
    },
  });
}

export function useDeleteGangguanJalan() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => deleteGangguanJalan(id),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["spasial", "gangguan-jalan"] });
      qc.invalidateQueries({ queryKey: ["spasial", "jarak"] });
      toast.success("Data gangguan jalan dihapus");
    },
  });
}

export const useLokasiSpasial = (params: LokasiSpasialParams = {}, enabled = true) =>
  useQuery({
    queryKey: qk.master.lokasiSpasial(params),
    queryFn: () => listLokasiSpasial(params),
    placeholderData: keepPreviousData,
    enabled,
  });

export function useSimpanMasterLangsung() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      entitas,
      payload,
      kodeEdit,
    }: {
      entitas: EntitasLangsung;
      payload: Record<string, unknown>;
      kodeEdit?: string;
    }) => simpanMasterLangsung(entitas, payload, kodeEdit),
    onSuccess: (_res, vars) => {
      qc.invalidateQueries({ queryKey: qk.master.all() });
      qc.invalidateQueries({ queryKey: qk.spasial.titikDesa() });
      toast.success(
        vars.kodeEdit ? "Data master diperbarui langsung" : "Data master ditambahkan",
        { description: "Perubahan langsung aktif & tercatat di audit trail." },
      );
    },
    onError: (err) => {
      toast.error("Gagal menyimpan data master", {
        description: err instanceof Error ? err.message : "Periksa kembali isian formulir.",
      });
    },
  });
}

export function useHapusMasterLangsung() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ entitas, kode }: { entitas: EntitasLangsung; kode: string }) =>
      hapusMasterLangsung(entitas, kode),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.master.all() });
      qc.invalidateQueries({ queryKey: qk.spasial.titikDesa() });
      toast.success("Data master dihapus");
    },
    onError: (err) => {
      toast.error("Gagal menghapus data master", {
        description: err instanceof Error ? err.message : "Data masih dirujuk oleh transaksi lain.",
      });
    },
  });
}
