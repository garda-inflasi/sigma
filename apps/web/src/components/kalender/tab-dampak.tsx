"use client";

import { LineChart as IkonGrafik } from "lucide-react";
import { useState } from "react";
import {
  CartesianGrid,
  Line,
  LineChart,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { GlassTooltip } from "@/components/charts/glass-tooltip";
import { EmptyState } from "@/components/garda/empty-state";
import {
  IsiPas,
  KOLOM_PAS,
  PanelPas,
  RingkasanKeputusan,
} from "@/components/garda/halaman-pas";
import { MetaGrid, MetaItem } from "@/components/garda/inspector";
import { PanelGalat } from "@/components/garda/panel-galat";
import { ListSkeleton } from "@/components/garda/shimmer";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { AkurasiHari, Dampak, Pergerakan } from "@/lib/api/kalender";
import { formatAngka, formatPersen } from "@/lib/format";
import { hurufAwal } from "@/lib/kalender/tampilan";
import { waktuWib } from "@/lib/ml/label";
import { useDampak } from "@/lib/query/kalender-hooks";
import { garda } from "@/lib/design/tokens";
import { cn } from "@/lib/utils";

const teksH = (h: number) =>
  h === 0 ? "Hari H" : h < 0 ? `H−${-h}` : `H+${h}`;

const itemAkurasi = (label: string, a: AkurasiHari | null | undefined) => ({
  label,
  nilai: a ? formatPersen(a.mape) : "Belum ada",
  keterangan: a ? `${formatAngka(a.n)} ramalan diuji` : "Belum dihitung",
  arti: "Rata-rata meleset (MAPE); makin kecil makin baik.",
});

export function TabDampak() {
  const [seri, setSeri] = useState("");
  const [komoditas, setKomoditas] = useState("");
  const { data, error, isLoading, isPlaceholderData, refetch } =
    useDampak(seri);
  if (error && !data)
    return (
      <PanelGalat
        judul="Dampak ke model gagal dimuat"
        error={error}
        onCoba={() => void refetch()}
      />
    );
  if (isLoading || !data)
    return (
      <PanelPas>
        <ListSkeleton />
      </PanelPas>
    );
  const s = data.siklus_terakhir;
  const basi =
    s?.kalender_versi != null && s.kalender_versi !== data.versi;
  return (
    <>
      <RingkasanKeputusan
        label="Ringkasan dampak ke model"
        items={[
          {
            label: "Versi kalender sekarang",
            nilai: formatAngka(data.versi),
            keterangan: basi
              ? "Siklus terakhir memakai versi lain"
              : undefined,
            tone: "data",
          },
          {
            label: "Dipakai siklus terakhir",
            nilai: s?.kalender_versi != null ? s.kalender_versi : "Belum ada",
            keterangan: s ? s.cycle_id : "Belum ada siklus",
            tone: basi || s?.peringatan ? "waspada" : "netral",
          },
          itemAkurasi("Meleset di hari peristiwa", data.akurasi?.peristiwa),
          itemAkurasi("Meleset di hari biasa", data.akurasi?.biasa),
        ]}
      />
      <IsiPas kolom="lg:grid-cols-[minmax(0,1fr)_20rem]">
        <PanelPergerakan
          data={data}
          seri={seri}
          setSeri={setSeri}
          komoditas={komoditas}
          setKomoditas={setKomoditas}
          memuat={isPlaceholderData}
          error={error}
          onCoba={() => void refetch()}
        />
        <PanelSiklus s={s} />
      </IsiPas>
    </>
  );
}

function PanelSiklus({ s }: { s: Dampak["siklus_terakhir"] }) {
  const komponen = Object.entries(s?.komponen ?? {}).filter(([, v]) =>
    ["string", "number", "boolean"].includes(typeof v),
  );
  return (
    <PanelPas judul="Siklus model terakhir" className={KOLOM_PAS}>
      {!s ? (
        <EmptyState
          title="Belum ada siklus"
          description="Terisi setelah model dilatih dengan kalender ini."
          className="py-6"
        />
      ) : (
        <div className="flex flex-col gap-3">
          {s.peringatan && (
            <p
              role="note"
              className="rounded-lg bg-waspada-soft px-3 py-2 text-[13px] text-waspada-ink dark:bg-waspada/15 dark:text-amber-300"
            >
              {s.peringatan}
            </p>
          )}
          <MetaGrid>
            <MetaItem label="Siklus" wide>
              <span className="num">{s.cycle_id}</span>
            </MetaItem>
            <MetaItem label="Waktu" wide>
              {waktuWib(s.pada)}
            </MetaItem>
            <MetaItem label="Versi kalender">
              {s.kalender_versi ?? "Tidak dicatat"}
            </MetaItem>
            <MetaItem label="Sumber">
              {s.sumber ? hurufAwal(s.sumber) : "Tidak dicatat"}
            </MetaItem>
            <MetaItem label="Sidik isi (hash)" wide>
              <span className="font-mono text-xs break-all">
                {s.kalender_hash ?? "Tidak dicatat"}
              </span>
            </MetaItem>
            {komponen.map(([k, v]) => (
              <MetaItem key={k} label={hurufAwal(k)}>
                {typeof v === "boolean"
                  ? v
                    ? "Aktif"
                    : "Tidak aktif"
                  : String(v)}
              </MetaItem>
            ))}
          </MetaGrid>
        </div>
      )}
    </PanelPas>
  );
}

function PanelPergerakan({
  data,
  seri,
  setSeri,
  komoditas,
  setKomoditas,
  memuat,
  error,
  onCoba,
}: {
  data: Dampak;
  seri: string;
  setSeri: (v: string) => void;
  komoditas: string;
  setKomoditas: (v: string) => void;
  memuat: boolean;
  error: unknown;
  onCoba: () => void;
}) {
  // Tanpa pilihan, ikuti seri pertama yang benar-benar dikirim server.
  const seriAktif =
    seri || data.pergerakan[0]?.seri_kode || data.seri[0]?.seri_kode || "";
  const infoSeri = data.seri.find((x) => x.seri_kode === seriAktif);
  const milik = data.pergerakan.filter((p) => p.seri_kode === seriAktif);
  const aktif = milik.find((p) => p.komoditas_kode === komoditas) ?? milik[0];

  return (
    <PanelPas
      judul="Pergerakan harga di sekitar peristiwa"
      deskripsi="Perubahan harga rata-rata provinsi dari 14 hari sebelum sampai 14 hari sesudah"
    >
      {data.seri.length === 0 ? (
        <EmptyState
          icon={IkonGrafik}
          title="Belum ada kejadian dengan data harga"
          description="Grafik tersedia setelah ada peristiwa lampau yang punya catatan harga."
        />
      ) : (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap gap-2">
            <Pilih
              label="Peristiwa"
              value={seriAktif}
              onChange={setSeri}
              options={data.seri.map((x) => ({
                value: x.seri_kode,
                label: `${x.nama} (${x.jumlah_kejadian} kejadian)`,
              }))}
            />
            {aktif && (
              <Pilih
                label="Komoditas"
                value={aktif.komoditas_kode}
                onChange={setKomoditas}
                options={milik.map((p) => ({
                  value: p.komoditas_kode,
                  label: p.komoditas_nama,
                }))}
              />
            )}
          </div>
          {memuat && !!error ? (
            <PanelGalat
              judul="Pergerakan harga gagal dimuat"
              error={error}
              onCoba={onCoba}
            />
          ) : memuat ? (
            <p role="status" className="text-[13px] text-muted-foreground">
              Memuat pergerakan harga…
            </p>
          ) : !aktif || !aktif.cukup ? (
            <EmptyState
              icon={IkonGrafik}
              title="Data belum cukup"
              description={
                aktif
                  ? `Baru ${aktif.jumlah_kejadian} kejadian yang punya data harga. Perlu paling sedikit 3 supaya polanya bisa dibaca.`
                  : `Tercatat ${infoSeri?.jumlah_kejadian ?? 0} kejadian, tetapi tidak ada harga pembanding di sekitarnya.`
              }
            />
          ) : (
            <GrafikPergerakan p={aktif} />
          )}
        </div>
      )}
    </PanelPas>
  );
}

function Pilih({
  label,
  value,
  onChange,
  options,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  options: { value: string; label: string }[];
}) {
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger size="sm" aria-label={label} className="w-full sm:w-64">
        <SelectValue placeholder={label} />
      </SelectTrigger>
      <SelectContent>
        {options.map((o) => (
          <SelectItem key={o.value} value={o.value}>
            {o.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function GrafikPergerakan({ p }: { p: Pergerakan }) {
  const titik = [...p.titik].sort((a, b) => a.hari - b.hari);
  const persen = (v: number) => formatPersen(v, { signed: true });
  return (
    <figure className="min-w-0">
      <figcaption className="mb-2 text-[13px] text-muted-foreground">
        {p.komoditas_nama}: rata-rata dari{" "}
        <span className="num font-medium text-foreground">
          {p.jumlah_kejadian} kejadian
        </span>
        , dibanding harga 14 hari sebelumnya. Pola masa lalu, bukan ramalan.
      </figcaption>
      <div className="h-64 min-w-0" aria-hidden>
        <ResponsiveContainer width="100%" height="100%">
          <LineChart
            data={titik}
            margin={{ top: 16, right: 8, bottom: 0, left: 0 }}
          >
            <CartesianGrid vertical={false} stroke="var(--border)" />
            <XAxis
              dataKey="hari"
              type="number"
              domain={[-14, 14]}
              ticks={[-14, -7, 0, 7, 14]}
              tickFormatter={teksH}
              tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
              axisLine={false}
              tickLine={false}
            />
            <YAxis
              tickFormatter={persen}
              tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
              axisLine={false}
              tickLine={false}
              width={52}
            />
            <Tooltip
              content={
                <GlassTooltip
                  valueFormat={persen}
                  labelFormat={(l) => teksH(Number(l))}
                />
              }
            />
            <ReferenceLine y={0} stroke="var(--muted-foreground)" />
            <ReferenceLine
              x={0}
              stroke="var(--muted-foreground)"
              strokeDasharray="3 3"
              label={{
                value: "Hari H",
                position: "top",
                fontSize: 10,
                fill: "var(--muted-foreground)",
              }}
            />
            <Line
              dataKey="perubahan_pct"
              name="Perubahan harga"
              stroke={garda.data[600]}
              strokeWidth={2}
              dot={false}
              isAnimationActive={false}
            />
          </LineChart>
        </ResponsiveContainer>
      </div>
      <details className="mt-2 text-[13px]">
        <summary className="cursor-pointer rounded text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring">
          Lihat sebagai tabel
        </summary>
        <div className="scrollbar-thin mt-2 max-h-56 overflow-auto">
          <table
            aria-label="Pergerakan harga per hari"
            className="w-full max-w-xs"
          >
            <thead className="text-left text-xs text-muted-foreground">
              <tr>
                <th scope="col">Hari</th>
                <th scope="col">Perubahan</th>
              </tr>
            </thead>
            <tbody>
              {titik.map((t) => (
                <tr
                  key={t.hari}
                  className={cn(t.hari === 0 && "font-semibold")}
                >
                  <th scope="row" className="num text-left font-normal">
                    {teksH(t.hari)}
                  </th>
                  <td className="num">{persen(t.perubahan_pct)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </figure>
  );
}
