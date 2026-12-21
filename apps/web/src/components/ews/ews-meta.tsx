import { CloudRain, GitCompareArrows, PackageX, ShieldAlert, TrendingDown, TrendingUp, Truck, type LucideIcon } from "lucide-react";
import type { EwsAlert, JenisEws } from "@/lib/data/types";
import { formatAngka, formatPersen } from "@/lib/format";

export const JENIS_EWS: Record<JenisEws, { label: string; icon: LucideIcon }> = {
  LONJAKAN_HARGA: { label: "Lonjakan harga", icon: TrendingUp },
  KELANGKAAN_STOK: { label: "Kelangkaan stok", icon: PackageX },
  ANOMALI_CUACA: { label: "Anomali cuaca", icon: CloudRain },
  OVER_SUPPLY: { label: "Over-supply", icon: TrendingDown },
  ANOMALI_DATA: { label: "Anomali data", icon: ShieldAlert },
  DEVIASI_PREDIKSI: { label: "Meleset dari proyeksi", icon: GitCompareArrows },
  GANGGUAN_LOGISTIK: { label: "Gangguan jalan", icon: Truck },
};

/** Data yang diukur aturan, menurut `sumber_data` server. */
export const SUMBER_DATA_EWS: Record<string, string> = {
  HARGA: "Harga lapangan atau resmi",
  STOK: "Stok gudang dingin",
  PREDIKSI: "Proyeksi harga",
  BMKG: "BMKG",
  OPEN_METEO: "Open-Meteo",
  GANGGUAN_JALAN: "Laporan gangguan jalan",
  ENTRI: "Entri petugas",
};

export function JenisIcon({ jenis, className }: { jenis: JenisEws; className?: string }) {
  const Icon = JENIS_EWS[jenis].icon;
  return <Icon className={className} aria-hidden />;
}

/** Baris kedua sebuah alert: wilayah, komoditas (satu wilayah bisa memicu beberapa alert), lalu pesannya. */
export const keteranganAlert = (a: Pick<EwsAlert, "wilayah" | "komoditasNama" | "pesan">) =>
  [a.wilayah, a.komoditasNama, a.pesan].filter(Boolean).join(" · ");

export function formatNilaiEws(a: Pick<EwsAlert, "nilai" | "satuanNilai">) {
  if (a.satuanNilai === "%") return formatPersen(a.nilai, { signed: true });
  return `${formatAngka(a.nilai, a.satuanNilai === "mm" ? 1 : 0)} ${a.satuanNilai}`;
}
