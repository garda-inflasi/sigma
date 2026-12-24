"use client";

import { useMemo, useState } from "react";
import {
  CartesianGrid,
  Line,
  LineChart,
  ReferenceArea,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { GlassTooltip } from "@/components/charts/glass-tooltip";
import { EmptyState } from "@/components/garda/empty-state";
import { PanelTitle } from "@/components/garda/page-header";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Segmented } from "@/components/garda/segmented";
import { Shimmer } from "@/components/garda/shimmer";
import { StatusBadge } from "@/components/garda/status-badge";
import { labelPeriode, labelTanggal } from "@/lib/api/indikator";
import {
  LABEL_METODE,
  barisTahun,
  daftarTahun,
  type DataInflasi,
  type PrediksiInflasi,
  type SelInflasi,
  type UkuranInflasi,
  type WilayahInflasi,
} from "@/lib/api/inflasi";
import { garda } from "@/lib/design/tokens";
import { formatAngka, formatPersen } from "@/lib/format";
import { waktuWib } from "@/lib/ml/label";
import { useInflasi } from "@/lib/query/indikator-hooks";
import { cn } from "@/lib/utils";

const BULAN = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "Mei",
  "Jun",
  "Jul",
  "Agu",
  "Sep",
  "Okt",
  "Nov",
  "Des",
];
const NASIONAL = "0000";

const OPSI_UKURAN: { value: UkuranInflasi; label: string }[] = [
  { value: "mtm", label: "Bulanan (m-to-m)" },
  { value: "yoy", label: "Tahunan (y-on-y)" },
  { value: "ytd", label: "Tahun kalender (y-to-d)" },
  { value: "ihk", label: "IHK" },
];

const persen = (n: number) => formatPersen(n, { digits: 2, signed: true });
const bulanTahun = (p: string | null | undefined) => labelPeriode(p, "BULANAN");

/** Tab "Inflasi": angka BPS per kota inflasi sejak 2019, prediksi bulan yang belum dirilis, dan ketepatannya. */
export function TabInflasi() {
  const { data, isLoading, error, refetch } = useInflasi();
  const [wilayah, setWilayah] = useState("11");

  if (!data && isLoading) {
    return (
      <div
        role="status"
        aria-label="Memuat data inflasi"
        className="space-y-2.5"
      >
        <div className="grid gap-2.5 sm:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 6 }, (_, i) => (
            <Shimmer key={i} className="h-32 w-full rounded-lg" />
          ))}
        </div>
        <Shimmer className="h-80 w-full rounded-lg" />
      </div>
    );
  }
  if (!data) {
    return (
      <PanelGalat
        judul="Data inflasi gagal dimuat"
        error={error}
        onCoba={() => void refetch()}
      />
    );
  }
  if (data.wilayah.length === 0) {
    return (
      <EmptyState
        className="glass rounded-lg"
        title="Belum ada data inflasi BPS"
        description="Angka muncul setelah crawler BPS menyimpan dataset inflasi kota."
      />
    );
  }

  const terpilih =
    data.wilayah.find((w) => w.kode === wilayah) ?? data.wilayah[0];
  return (
    <div className="space-y-2.5">
      <BarisRilis d={data} />
      <ul
        aria-label="Inflasi terbaru per wilayah"
        className="grid gap-2.5 sm:grid-cols-2 xl:grid-cols-3"
      >
        {data.wilayah
          .filter((w) => w.kode !== NASIONAL)
          .map((w) => (
            <li key={w.kode} className="min-w-0">
              <KartuWilayah
                w={w}
                d={data}
                aktif={w.kode === terpilih.kode}
                onPilih={() => setWilayah(w.kode)}
              />
            </li>
          ))}
      </ul>
      <div className="grid gap-2.5 xl:grid-cols-12">
        <GrafikTahunan w={terpilih} d={data} className="xl:col-span-7" />
        <PanelPrediksi w={terpilih} d={data} className="xl:col-span-5" />
      </div>
      <TabelInflasi d={data} />
    </div>
  );
}

function BarisRilis({ d }: { d: DataInflasi }) {
  const { rilis } = d;
  return (
    <p className="text-xs text-muted-foreground">
      Rilis BPS terakhir:{" "}
      <span className="font-medium text-foreground">
        {bulanTahun(rilis.periode_terakhir)}
      </span>
      {rilis.periode_berikutnya && (
        <>
          {" · "}
          {bulanTahun(rilis.periode_berikutnya)} diperkirakan terbit paling
          lambat {labelTanggal(rilis.perkiraan_rilis)}, dicek otomatis tanggal
          1–5
        </>
      )}
      {rilis.ditarik_pada &&
        ` · terakhir ditarik ${waktuWib(rilis.ditarik_pada)}`}
    </p>
  );
}

const prediksiWilayah = (d: DataInflasi, kode: string) =>
  d.prediksi.filter((p) => p.wilayah_kode === kode);

const sasaranTahun = (d: DataInflasi, tahun: number) =>
  d.sasaran.filter((s) => s.tahun <= tahun).at(-1);

function KartuWilayah({
  w,
  d,
  aktif,
  onPilih,
}: {
  w: WilayahInflasi;
  d: DataInflasi;
  aktif: boolean;
  onPilih: () => void;
}) {
  const t = w.bulanan.at(-1)!;
  const s = sasaranTahun(d, Number(t.periode.slice(0, 4)));
  const yoy = t.yoy?.nilai;
  const p = prediksiWilayah(d, w.kode)[0];
  return (
    <button
      type="button"
      aria-pressed={aktif}
      onClick={onPilih}
      className={cn(
        "glass flex h-full w-full flex-col gap-2 rounded-lg p-3.5 text-left transition-shadow focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none",
        aktif && "ring-2 ring-data-600/60",
      )}
    >
      <span className="flex w-full items-start justify-between gap-2">
        <span className="text-[13px] font-semibold text-foreground">
          {w.nama}
        </span>
        {s && yoy !== undefined && (
          <StatusBadge
            tone={yoy >= s.bawah && yoy <= s.atas ? "normal" : "defisit"}
          >
            {yoy > s.atas
              ? "Di atas sasaran"
              : yoy < s.bawah
                ? "Di bawah sasaran"
                : "Dalam sasaran"}
          </StatusBadge>
        )}
      </span>
      <span className="flex items-end gap-2">
        <span className="num text-display-md leading-tight font-semibold text-foreground">
          {yoy === undefined ? "–" : formatPersen(yoy, { digits: 2 })}
        </span>
        <span className="pb-0.5 text-xs text-muted-foreground">
          setahun terakhir, {bulanTahun(t.periode)}
        </span>
      </span>
      <span className="text-xs text-muted-foreground">
        Bulanan{" "}
        <b className="num font-medium text-foreground">{persen(t.mtm)}</b>
        {t.ytd && (
          <>
            {" · "}sejak Januari{" "}
            <b className="num font-medium text-foreground">
              {persen(t.ytd.nilai)}
            </b>
          </>
        )}
      </span>
      {p && (
        <span className="text-xs text-muted-foreground">
          Prediksi {bulanTahun(p.periode)}:{" "}
          <b className="num font-medium text-foreground">{persen(p.mtm)}</b>{" "}
          bulanan
        </span>
      )}
    </button>
  );
}

function GrafikTahunan({
  w,
  d,
  className,
}: {
  w: WilayahInflasi;
  d: DataInflasi;
  className?: string;
}) {
  const nasional = d.wilayah.find((x) => x.kode === NASIONAL);
  const seri = useMemo(() => {
    const titik = w.bulanan
      .filter((t) => t.yoy)
      .map((t) => ({
        periode: t.periode,
        yoy: t.yoy?.nilai as number | undefined,
        prediksi: undefined as number | undefined,
        nasional: nasional?.bulanan.find((n) => n.periode === t.periode)?.yoy
          ?.nilai,
      }));
    const p = d.prediksi.filter(
      (x) => x.wilayah_kode === w.kode && x.yoy !== null,
    );
    const akhir = titik.at(-1);
    // Garis prediksi berangkat dari angka resmi terakhir.
    if (akhir && p.length > 0) akhir.prediksi = akhir.yoy;
    return [
      ...titik,
      ...p.map((x) => ({
        periode: x.periode,
        yoy: undefined,
        prediksi: x.yoy ?? undefined,
        nasional: undefined,
      })),
    ];
  }, [w, d.prediksi, nasional]);
  const s = sasaranTahun(d, Number(seri.at(-1)?.periode.slice(0, 4) ?? 0));
  const adaPrediksi = seri.some((x) => x.prediksi !== undefined);
  return (
    <section className={cn("glass min-w-0 rounded-lg p-3.5", className)}>
      <PanelTitle
        title={`Inflasi tahunan ${w.nama}`}
        description="Perubahan harga dibanding bulan yang sama tahun sebelumnya (y-on-y), persen."
      />
      <ul className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
        <Legenda warna={garda.data[600]}>{w.nama}</Legenda>
        {adaPrediksi && (
          <Legenda warna={garda.data[600]} putus>
            Prediksi
          </Legenda>
        )}
        {nasional && <Legenda warna={garda.navy[400]}>Indonesia</Legenda>}
        {s && (
          <li className="inline-flex items-center gap-1.5">
            <span className="h-2.5 w-4 rounded-xs bg-normal/20" aria-hidden />
            Sasaran {s.tahun}: {formatAngka(s.bawah, 1)}–
            {formatAngka(s.atas, 1)}%
          </li>
        )}
      </ul>
      {seri.length < 2 ? (
        <p className="py-10 text-center text-xs text-muted-foreground">
          Belum cukup bulan untuk menghitung inflasi tahunan.
        </p>
      ) : (
        <div
          role="img"
          aria-label={`Grafik inflasi tahunan ${w.nama}; angkanya ada di tabel di bawah`}
          className="mt-2 h-72"
        >
          <ResponsiveContainer width="100%" height="100%">
            <LineChart
              data={seri}
              margin={{ top: 8, right: 12, bottom: 0, left: -16 }}
            >
              <CartesianGrid vertical={false} stroke="var(--border)" />
              {s && (
                <ReferenceArea
                  y1={s.bawah}
                  y2={s.atas}
                  fill={garda.status.normal.base}
                  fillOpacity={0.12}
                  stroke="none"
                />
              )}
              <XAxis
                dataKey="periode"
                tickFormatter={bulanTahun}
                tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
                axisLine={false}
                tickLine={false}
                minTickGap={36}
              />
              <YAxis
                tickFormatter={(v: number) => formatAngka(v, 0)}
                tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
                axisLine={false}
                tickLine={false}
                width={44}
              />
              <Tooltip
                content={
                  <GlassTooltip
                    labelFormat={(l) => bulanTahun(String(l))}
                    valueFormat={(v) => formatPersen(v, { digits: 2 })}
                  />
                }
                cursor={{ stroke: "var(--border)" }}
              />
              <Line
                dataKey="nasional"
                name="Indonesia"
                stroke={garda.navy[400]}
                strokeWidth={2}
                dot={false}
                isAnimationActive={false}
              />
              <Line
                dataKey="yoy"
                name={w.nama}
                stroke={garda.data[600]}
                strokeWidth={2}
                dot={false}
                isAnimationActive={false}
              />
              <Line
                dataKey="prediksi"
                name="Prediksi"
                stroke={garda.data[600]}
                strokeWidth={2}
                strokeDasharray="4 4"
                dot={{ r: 4, fill: "var(--card)", strokeDasharray: "0" }}
                isAnimationActive={false}
              />
            </LineChart>
          </ResponsiveContainer>
        </div>
      )}
    </section>
  );
}

function Legenda({
  warna,
  putus = false,
  children,
}: {
  warna: string;
  putus?: boolean;
  children: React.ReactNode;
}) {
  return (
    <li className="inline-flex items-center gap-1.5">
      <span
        aria-hidden
        className={cn("w-4 border-t-2", putus && "border-dashed")}
        style={{ borderColor: warna }}
      />
      {children}
    </li>
  );
}

function PanelPrediksi({
  w,
  d,
  className,
}: {
  w: WilayahInflasi;
  d: DataInflasi;
  className?: string;
}) {
  const prediksi = prediksiWilayah(d, w.kode);
  const riwayat = d.riwayat_prediksi.filter((r) => r.wilayah_kode === w.kode);
  return (
    <section
      className={cn("glass min-w-0 space-y-3 rounded-lg p-3.5", className)}
    >
      <PanelTitle
        title={`Prediksi ${w.nama}`}
        description="Dihitung ulang tiap jam dari harga pangan harian dan proyeksi harga siklus ML terbaru."
      />
      {prediksi.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          Belum ada prediksi: semua bulan yang sudah berjalan telah dirilis BPS,
          atau harga bulan ini belum cukup.
        </p>
      ) : (
        prediksi.map((p) => (
          <KartuPrediksi
            key={p.periode}
            p={p}
            tahunLalu={
              w.bulanan.find((t) => t.periode === setahunSebelum(p.periode))
                ?.mtm
            }
          />
        ))
      )}
      {riwayat.length > 0 && (
        <div>
          <h3 className="text-xs font-semibold text-foreground">
            Prediksi dibanding angka BPS
          </h3>
          <ul className="mt-1 space-y-1 text-xs text-muted-foreground">
            {riwayat.slice(0, 6).map((r) => (
              <li key={r.periode} className="flex justify-between gap-3">
                <span>{bulanTahun(r.periode)}</span>
                <span className="num">
                  prediksi {persen(r.mtm)}, BPS {persen(r.aktual)}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}

const setahunSebelum = (periode: string) =>
  `${Number(periode.slice(0, 4)) - 1}${periode.slice(4)}`;

function KartuPrediksi({
  p,
  tahunLalu,
}: {
  p: PrediksiInflasi;
  /** Inflasi bulanan pada bulan yang sama tahun lalu, yang keluar dari hitungan setahun. */
  tahunLalu?: number;
}) {
  const a = p.akurasi;
  return (
    <div className="space-y-2 rounded-md border border-dashed border-data-600/40 p-3">
      <p className="text-xs text-muted-foreground">
        Inflasi bulanan {bulanTahun(p.periode)}, belum dirilis BPS
      </p>
      <p className="flex flex-wrap items-baseline gap-x-2">
        <span className="num text-display-md font-semibold text-foreground">
          {persen(p.mtm)}
        </span>
        <span className="text-xs text-muted-foreground">
          kemungkinan antara{" "}
          <span className="num">
            {persen(p.mtm_bawah)} dan {persen(p.mtm_atas)}
          </span>
        </span>
      </p>
      {p.yoy !== null && p.ytd !== null && (
        <p className="text-xs text-muted-foreground">
          Bila terjadi, inflasi setahun menjadi{" "}
          <b className="num font-medium text-foreground">{persen(p.yoy)}</b> dan
          sejak Januari{" "}
          <b className="num font-medium text-foreground">{persen(p.ytd)}</b>.
          {tahunLalu !== undefined &&
            ` Inflasi bulanan ${bulanTahun(setahunSebelum(p.periode))} sebesar ${persen(tahunLalu)} keluar dari hitungan setahun.`}
        </p>
      )}
      {p.faktor.length > 0 && (
        <p className="text-xs text-muted-foreground">
          Harga yang paling bergerak dari bulan sebelumnya:{" "}
          {p.faktor
            .map(
              (f) =>
                `${f.nama} ${formatPersen(f.perubahan_pct, { signed: true })}`,
            )
            .join(", ")}
          .
        </p>
      )}
      <p className="text-xs text-muted-foreground">
        Ketepatan pada {formatAngka(a.jumlah_uji)} uji bulan lalu: rata-rata
        meleset {formatAngka(a.galat, 2)} poin (menebak rata-rata historis
        meleset {formatAngka(a.galat_dasar, 2)}), arah naik/turun benar{" "}
        {formatAngka(a.arah_benar_pct)}%. Harga sampai{" "}
        {labelTanggal(p.harga_sampai)}.
      </p>
    </div>
  );
}

function TabelInflasi({ d }: { d: DataInflasi }) {
  const daftar = daftarTahun(d);
  const [ukuran, setUkuran] = useState<UkuranInflasi>("mtm");
  const [pilihan, setPilihan] = useState<number | null>(null);
  const tahun =
    pilihan !== null && daftar.includes(pilihan) ? pilihan : daftar[0];
  const baris = d.wilayah.map((w) => ({
    w,
    ...barisTahun(w, tahun, ukuran, d.prediksi),
  }));
  const semua = baris.flatMap((b) => [...b.bulan, b.tahunan]);
  const adaHitung = semua.some((x) => x?.jenis === "HITUNG");
  const adaPrediksi = semua.some((x) => x?.jenis === "PREDIKSI");
  const berjalan = baris.some((b) => b.tahunan && !b.tahunan.selesai);
  // Kolom Tahunan hanya bermakna untuk laju; indeks tidak dijumlahkan setahun.
  const pakaiTahunan = ukuran !== "ihk";
  return (
    <section className="glass min-w-0 rounded-lg p-3.5">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <PanelTitle
          title={`Tabel inflasi ${tahun}`}
          description="Sumber BPS. Aceh Tengah dan Aceh Tamiang baru menjadi kota inflasi pada 2024."
        />
        <Segmented
          layoutId="inflasi-ukuran"
          size="sm"
          value={ukuran}
          onChange={setUkuran}
          options={OPSI_UKURAN}
        />
      </div>
      <Segmented
        layoutId="inflasi-tahun"
        size="sm"
        className="mt-2"
        value={String(tahun)}
        onChange={(v) => setPilihan(Number(v))}
        options={daftar.map((t) => ({ value: String(t), label: String(t) }))}
      />
      <div className="scrollbar-thin mt-2.5 overflow-x-auto">
        <table className="w-full min-w-[860px] text-[13px]">
          <caption className="sr-only">
            {OPSI_UKURAN.find((o) => o.value === ukuran)?.label} per bulan,{" "}
            {tahun}
          </caption>
          <thead>
            <tr className="border-b border-border text-xs text-muted-foreground">
              <th
                scope="col"
                className="sticky left-0 bg-card py-2 pr-3 text-left font-medium"
              >
                Wilayah
              </th>
              {BULAN.map((b) => (
                <th
                  key={b}
                  scope="col"
                  className="px-2 py-2 text-right font-medium"
                >
                  {b}
                </th>
              ))}
              {pakaiTahunan && (
                <th scope="col" className="py-2 pl-3 text-right font-medium">
                  {berjalan ? "Jan–kini" : "Tahunan"}
                </th>
              )}
            </tr>
          </thead>
          <tbody>
            {baris.map(({ w, bulan, tahunan }) => (
              <tr
                key={w.kode}
                className="border-b border-border/60 last:border-0"
              >
                <th
                  scope="row"
                  className="sticky left-0 bg-card py-2 pr-3 text-left font-medium whitespace-nowrap"
                >
                  {w.nama}
                </th>
                {bulan.map((s, i) => (
                  <Sel key={BULAN[i]} s={s} />
                ))}
                {pakaiTahunan && <Sel s={tahunan} tebal />}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <ul className="mt-2 space-y-0.5 text-xs text-muted-foreground">
        {adaHitung && (
          <li>
            * Dihitung dari angka BPS karena BPS belum atau tidak mengisi
            tabelnya; arahkan kursor untuk melihat caranya.
          </li>
        )}
        {adaPrediksi && (
          <li>Kotak bergaris putus = prediksi, belum dirilis BPS.</li>
        )}
        <li>– berarti BPS belum atau tidak menerbitkan angkanya.</li>
      </ul>
    </section>
  );
}

function Sel({ s, tebal = false }: { s: SelInflasi | null; tebal?: boolean }) {
  if (!s || s.nilai === null) {
    return <td className="px-2 py-2 text-right text-muted-foreground">–</td>;
  }
  const judul =
    s.jenis === "PREDIKSI"
      ? s.rentang
        ? `Prediksi, kemungkinan antara ${persen(s.rentang[0])} dan ${persen(s.rentang[1])}`
        : "Prediksi, belum dirilis BPS"
      : s.metode && LABEL_METODE[s.metode];
  return (
    <td
      title={judul}
      className={cn("num px-2 py-2 text-right", tebal && "font-semibold")}
    >
      {s.jenis === "PREDIKSI" ? (
        <span className="rounded-sm border border-dashed border-data-600/60 px-1 py-0.5">
          {formatAngka(s.nilai, 2)}
          <span className="sr-only"> (prediksi)</span>
        </span>
      ) : (
        <>
          {formatAngka(s.nilai, 2)}
          {s.jenis === "HITUNG" && "*"}
        </>
      )}
    </td>
  );
}
