import { labelPeriode, labelTanggal } from "@/lib/api/indikator";
import type { LampiranMl } from "@/lib/api/ml";
import { waktuWib } from "@/lib/ml/label";

/** Harga harian yang dipakai model; statistik lain bisa lebih baru tetapi tidak dilatih. */
const DATASET_HARGA = ["sp2kp_kemendag_harian", "pihps_harga_pangan_harian"];

/** Satu baris: sampai kapan data yang tampil dan kapan model terakhir dilatih dengannya. */
export function DataTerkini({
  lampiran,
  inflasi,
}: {
  lampiran: LampiranMl | undefined;
  /** Bulan inflasi yang tampil. */
  inflasi: string | undefined;
}) {
  const harga = lampiran?.kesegaran?.sumber
    .filter((s) => DATASET_HARGA.includes(s.dataset) && s.lastAvailableDate)
    .map((s) => s.lastAvailableDate!.slice(0, 10))
    .sort()
    .at(-1);
  const dilatih = lampiran?.siklus?.cycleTimestamp;
  const isi = [
    harga && `Harga pangan sampai ${labelTanggal(harga)}`,
    inflasi && `Inflasi BPS sampai ${labelPeriode(inflasi, "BULANAN")}`,
    dilatih && `Model dilatih ${waktuWib(dilatih)}`,
  ].filter(Boolean);
  if (isi.length === 0) return null;
  return (
    <p className="shrink-0 text-xs text-muted-foreground">{isi.join(" · ")}</p>
  );
}
