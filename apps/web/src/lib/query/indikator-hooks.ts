"use client";

import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useEffect, useMemo, useRef } from "react";
import { toast } from "sonner";
import {
  daftarIndikator,
  detailIndikator,
  jadwalData,
  labelSumber,
  makroEksekutif,
  type FilterIndikator,
} from "@/lib/api/indikator";
import { dataInflasi } from "@/lib/api/inflasi";
import { triggerCrawlerJob } from "@/lib/api/pipeline-jobs";
import { useCan } from "@/lib/auth/session-context";
import { useUi } from "@/lib/stores/ui-store";
import { usePipelineJobs } from "./hooks";
import { qk } from "./keys";

const useDataEnv = () => useUi((s) => s.lingkunganData);

/** Katalog indikator (`GET /v1/indikator`); filter kosong = semua indikator. */
export function useDaftarIndikator(
  filter: FilterIndikator = {},
  enabled = true,
) {
  useDataEnv();
  return useQuery({
    queryKey: qk.indikator.daftar(filter),
    queryFn: () => daftarIndikator(filter),
    enabled,
    staleTime: 60_000,
    placeholderData: keepPreviousData,
  });
}

/** Detail satu indikator; `id` null = sheet tertutup, tidak ada permintaan. */
export function useDetailIndikator(id: string | null) {
  useDataEnv();
  return useQuery({
    queryKey: qk.indikator.detail(id ?? ""),
    queryFn: () => detailIndikator(id!),
    enabled: !!id,
    staleTime: 60_000,
  });
}

/** Jadwal & validitas per (sumber, dataset) (`GET /v1/jadwal-data`). */
export function useJadwalData(enabled = true) {
  useDataEnv();
  return useQuery({
    queryKey: qk.indikator.jadwal(),
    queryFn: jadwalData,
    enabled,
    staleTime: 60_000,
    refetchInterval: 5 * 60_000,
  });
}

/** Tab Makro Ringkasan Dewan (`GET /v1/dashboard/eksekutif/makro`, izin `dashboard.eksekutif`). */
export function useMakroEksekutif(enabled = true) {
  useDataEnv();
  return useQuery({
    queryKey: qk.eksekutif.makro(),
    queryFn: makroEksekutif,
    enabled,
    staleTime: 5 * 60_000,
    placeholderData: keepPreviousData,
  });
}

/** Inflasi per kota dan prediksinya (`GET /v1/inflasi`, izin `dashboard.eksekutif`). */
export function useInflasi(enabled = true) {
  useDataEnv();
  return useQuery({
    queryKey: qk.eksekutif.inflasi(),
    queryFn: dataInflasi,
    enabled,
    staleTime: 5 * 60_000,
    refetchInterval: 5 * 60_000,
    placeholderData: keepPreviousData,
  });
}

/** Pemegang `sumber.kelola` atau `model.kelola` boleh memicu crawler (izin `POST /v1/ml/crawler/run`). */
export function useBolehTarikUlang(): boolean {
  const kelolaSumber = useCan("sumber.kelola");
  const kelolaModel = useCan("model.kelola");
  return kelolaSumber || kelolaModel;
}

/**
 * Status crawler dari snapshot job (`GET /v1/ml/jobs`, sama dengan halaman Pipeline & Crawler). Saat crawler selesai
 * (berjalan → berhenti), katalog, jadwal, dan makro eksekutif dimuat ulang karena isinya baru saja berubah.
 */
export function useCrawlerBerjalan(enabled = true): {
  berjalan: boolean;
  sumber: string[];
} {
  const qc = useQueryClient();
  const jobs = usePipelineJobs(enabled);
  const crawler = jobs.data?.crawler;
  const berjalan = Boolean(crawler?.berjalan || jobs.data?.chain.aktif);
  const tadi = useRef(berjalan);
  useEffect(() => {
    if (tadi.current && !berjalan) {
      void qc.invalidateQueries({ queryKey: qk.indikator.all() });
      void qc.invalidateQueries({ queryKey: qk.eksekutif.makroAll() });
    }
    tadi.current = berjalan;
  }, [berjalan, qc]);
  const kunciSumber = crawler?.berjalan ? (crawler.sumber ?? []).join(",") : "";
  // Objek stabil selama status sama, supaya kolom tabel yang bergantung padanya tidak dibuat ulang tiap render.
  return useMemo(
    () => ({ berjalan, sumber: kunciSumber ? kunciSumber.split(",") : [] }),
    [berjalan, kunciSumber],
  );
}

/**
 * Tarik ulang satu sumber lewat crawler (`POST /v1/ml/crawler/run` `{sumber: [..], force: false}`). Snapshot job
 * langsung dipasang agar tombol lain ikut nonaktif; katalog dan jadwal dimuat ulang (dan sekali lagi saat crawler
 * selesai, lihat `useCrawlerBerjalan`).
 */
export function useTarikUlang() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (sumber: string) =>
      triggerCrawlerJob({ sumber: [sumber], force: false }),
    onSuccess: (snap, sumber) => {
      qc.setQueryData(qk.crawler.jobs(), snap);
      void qc.invalidateQueries({ queryKey: qk.indikator.all() });
      void qc.invalidateQueries({ queryKey: qk.eksekutif.makroAll() });
      void qc.invalidateQueries({ queryKey: qk.crawler.freshness() });
      toast.success(`Tarik ulang ${labelSumber(sumber)} dimulai`, {
        description:
          "Status jadwal diperbarui otomatis setelah crawler selesai.",
      });
    },
    onError: (err) => {
      toast.error("Tarik ulang gagal dimulai", {
        description:
          err instanceof Error ? err.message : "Coba lagi beberapa saat.",
      });
    },
  });
}
