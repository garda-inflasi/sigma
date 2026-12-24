import { Shimmer } from "@/components/garda/shimmer";
import { labelPeriode, labelTanggal } from "@/lib/api/indikator";
import type { LampiranMl } from "@/lib/api/ml";
import { waktuWib } from "@/lib/ml/label";

/** Harga harian yang dipakai model; statistik lain bisa lebih baru tetapi tidak dilatih. */
const DATASET_HARGA = ["sp2kp_kemendag_harian", "pihps_harga_pangan_harian"];

/** Ponsel: satu keterangan per baris. Layar lebih lebar: berjajar, dan turun baris utuh bila tidak muat. */
const TATA_LETAK =
  "flex shrink-0 flex-col gap-x-4 gap-y-0.5 text-xs leading-4 text-muted-foreground sm:flex-row sm:flex-wrap";

/** Sampai kapan data yang tampil, dan kapan model terakhir dilatih dengannya. */
export function DataTerkini({
  lampiran,
  inflasi,
  memuat = false,
}: {
  lampiran: LampiranMl | undefined;
  /** Bulan inflasi yang tampil. */
  inflasi: string | undefined;
  /** Muatan pertama: tempatnya dipesan agar kartu di bawahnya tidak bergeser. */
  memuat?: boolean;
}) {
  if (memuat)
    return (
      <div aria-hidden className={TATA_LETAK}>
        {["w-44", "w-40", "w-52"].map((lebar) => (
          <Shimmer key={lebar} className={`h-4 ${lebar}`} />
        ))}
      </div>
    );
  const harga = lampiran?.kesegaran?.sumber
    .filter((s) => DATASET_HARGA.includes(s.dataset) && s.lastAvailableDate)
    .map((s) => s.lastAvailableDate!.slice(0, 10))
    .sort()
    .at(-1);
  const dilatih = lampiran?.siklus?.cycleTimestamp;
  const isi = [
    { label: "Harga pangan sampai", nilai: harga && labelTanggal(harga) },
    {
      label: "Inflasi BPS sampai",
      nilai: inflasi
        ? labelPeriode(inflasi, "BULANAN")
        : (harga || dilatih) && "belum ada",
    },
    { label: "Model dilatih", nilai: dilatih && waktuWib(dilatih) },
  ].filter((b) => b.nilai);
  if (isi.length === 0) return null;
  return (
    <dl aria-label="Data terkini" className={TATA_LETAK}>
      {isi.map((b) => (
        <div key={b.label} className="flex gap-1 whitespace-nowrap">
          <dt>{b.label}</dt>
          <dd className="num font-medium text-foreground">{b.nilai}</dd>
        </div>
      ))}
    </dl>
  );
}
