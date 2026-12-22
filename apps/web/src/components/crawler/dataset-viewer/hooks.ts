"use client";

import { keepPreviousData, useQuery } from "@tanstack/react-query";
import {
  getPratinjauDataset,
  listDatasetCrawler,
  type ParamDaftarDataset,
  type SaringPratinjau,
} from "@/lib/api/crawler-dataset";
import { qk } from "@/lib/query/keys";
import { useUi } from "@/lib/stores/ui-store";

/** Daftar run berarsip Parquet dan grup per (sumber, dataset). */
export function useDaftarDataset(params: ParamDaftarDataset, enabled = true) {
  useUi((s) => s.lingkunganData);
  return useQuery({
    queryKey: qk.crawler.datasets(params),
    queryFn: () => listDatasetCrawler(params),
    enabled,
    staleTime: 30_000,
  });
}

/**
 * Satu halaman isi Parquet run. Berkas Zone 1 tidak pernah berubah setelah ditulis, jadi halaman yang sudah dimuat
 * tetap dipakai; halaman sebelumnya tampil selama halaman baru dimuat.
 */
export function usePratinjauDataset(
  runId: string | null,
  saring: SaringPratinjau,
  page: number,
  limit: number,
) {
  useUi((s) => s.lingkunganData);
  return useQuery({
    queryKey: qk.crawler.pratinjau(runId ?? "", saring, page, limit),
    queryFn: () => getPratinjauDataset(runId ?? "", saring, page, limit),
    enabled: !!runId,
    staleTime: 5 * 60_000,
    placeholderData: keepPreviousData,
  });
}
