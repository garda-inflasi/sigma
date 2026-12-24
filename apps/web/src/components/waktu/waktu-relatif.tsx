"use client";

import { formatRelatif } from "@/lib/format";
import { useMenitIni } from "@/lib/hooks/use-waktu";

/** "5 menit lalu" yang ikut berjalan selama halaman terbuka. */
export function WaktuRelatif({ waktu }: { waktu: Date | string }) {
  useMenitIni();
  return <>{formatRelatif(waktu)}</>;
}
