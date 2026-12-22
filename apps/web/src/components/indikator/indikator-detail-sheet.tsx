"use client";

import { ExternalLink } from "lucide-react";
import { useMemo, useState } from "react";
import {
  CartesianGrid,
  Line,
  LineChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { GlassTooltip } from "@/components/charts/glass-tooltip";
import { EmptyState } from "@/components/garda/empty-state";
import {
  InspectorRingkasan,
  MetaGrid,
  MetaItem,
} from "@/components/garda/inspector";
import { pesanGalatMuat } from "@/components/garda/panel-galat";
import { StatusBadge } from "@/components/garda/status-badge";
import {
  CatatanSheet,
  MemuatSheet,
  SeksiBernama,
} from "@/components/master/detail-baris";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { ApiError } from "@/lib/api/client";
import {
  formatNilaiIndikator,
  labelFrekuensi,
  labelKategori,
  labelPeriode,
  labelSumber,
  ringkasCakupan,
  teksNilaiIndikator,
  type IndikatorDetail,
  type SeriWilayah,
} from "@/lib/api/indikator";
import { garda, toneClass } from "@/lib/design/tokens";
import { formatAngka } from "@/lib/format";
import { waktuWib } from "@/lib/ml/label";
import { useDetailIndikator } from "@/lib/query/indikator-hooks";
import { cn } from "@/lib/utils";
import {
  KotakJadwal,
  PerubahanChip,
  StatusJadwalBadge,
  type StatusCrawler,
} from "./jadwal-ui";
import { metaStatusTarik } from "./status";

const PERIODE_RINGKAS = 12;

function pesanGalatDetail(error: unknown): string {
  if (error instanceof ApiError && error.status === 404)
    return "Indikator ini tidak ada di katalog.";
  return pesanGalatMuat(error);
}

/**
 * Detail satu indikator (`?id=`): nilai terakhir, jadwal & validitas (dengan tarik ulang), metadata dan tabel sumber
 * BPS, grafik seri per wilayah, tabel observasi wilayah × periode, dan riwayat tarik dataset.
 */
export function IndikatorDetailSheet({
  id,
  onClose,
  crawler,
}: {
  id: string | null;
  onClose: () => void;
  crawler: StatusCrawler;
}) {
  const { data, isLoading, error } = useDetailIndikator(id);
  // Query per id tanpa placeholder: `data` selalu milik id yang sedang dibuka.
  const detail = id ? data : undefined;
  return (
    <Sheet open={!!id} onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="sm:max-w-2xl">
        <SheetHeader>
          <SheetTitle>{detail?.nama ?? "Detail indikator"}</SheetTitle>
          <SheetDescription className="font-mono">{id}</SheetDescription>
        </SheetHeader>
        {detail ? (
          <Isi d={detail} crawler={crawler} />
        ) : (
          <SheetBody>
            {isLoading && <MemuatSheet />}
            {error && !isLoading && (
              <div className="px-5 py-4">
                <CatatanSheet galat>{pesanGalatDetail(error)}</CatatanSheet>
              </div>
            )}
          </SheetBody>
        )}
      </SheetContent>
    </Sheet>
  );
}

function Isi({ d, crawler }: { d: IndikatorDetail; crawler: StatusCrawler }) {
  const v = d.nilai_terakhir;
  const f = v ? formatNilaiIndikator(v.nilai, d.satuan) : null;
  return (
    <SheetBody>
      <InspectorRingkasan
        className="border-b-0"
        status={
          <>
            <StatusJadwalBadge status={d.jadwal.status} />
            <StatusBadge tone="netral" dot={false}>
              {labelKategori(d.kategori)}
            </StatusBadge>
          </>
        }
        nilai={
          f ? (
            <>
              {f.angka}
              {f.satuan === "%" ? (
                "%"
              ) : (
                <span className="ml-1 text-sm font-normal text-muted-foreground">
                  {f.satuan}
                </span>
              )}
            </>
          ) : (
            <span className="text-base font-medium text-muted-foreground">
              Belum ada nilai
            </span>
          )
        }
        keterangan={
          v ? (
            <span className="inline-flex flex-wrap items-center gap-1.5">
              {v.wilayah_nama} · {labelPeriode(v.periode, d.frekuensi)}
              <PerubahanChip
                perubahan={v.perubahan}
                jenis={v.jenis_perubahan}
              />
              {v.nilai_sebelumnya !== null && (
                <span className="text-xs">
                  sebelumnya {teksNilaiIndikator(v.nilai_sebelumnya, d.satuan)}
                </span>
              )}
            </span>
          ) : (
            "Crawler belum menyimpan observasi untuk indikator ini."
          )
        }
      />

      <SeksiBernama label="Jadwal & validitas" title="Jadwal & validitas">
        <KotakJadwal
          jadwal={d.jadwal}
          frekuensi={d.frekuensi}
          sumber={d.sumber}
          crawler={crawler}
        />
      </SeksiBernama>

      <SeksiBernama label="Rincian indikator" title="Rincian">
        <MetaGrid>
          <MetaItem label="Kunci">
            <span className="font-mono text-xs">{d.kunci}</span>
          </MetaItem>
          <MetaItem label="Nama indikator">
            <span className="font-mono text-xs">{d.indikator || "–"}</span>
          </MetaItem>
          <MetaItem label="Sumber">
            {labelSumber(d.sumber)}{" "}
            <span className="font-mono text-xs text-muted-foreground">
              ({d.sumber})
            </span>
          </MetaItem>
          <MetaItem label="Dataset">
            <span className="font-mono text-xs">{d.dataset || "–"}</span>
          </MetaItem>
          <MetaItem label="Kategori">{labelKategori(d.kategori)}</MetaItem>
          <MetaItem label="Satuan">{d.satuan || "–"}</MetaItem>
          <MetaItem label="Frekuensi">{labelFrekuensi(d.frekuensi)}</MetaItem>
          <MetaItem label="Observasi">
            <span className="num">{formatAngka(d.jumlah_observasi)}</span>
          </MetaItem>
          <MetaItem label="Cakupan wilayah" wide>
            {ringkasCakupan(d.cakupan_wilayah)}
            <span className="text-muted-foreground">
              {" "}
              ({formatAngka(d.jumlah_wilayah)} wilayah)
            </span>
          </MetaItem>
          <MetaItem label="Rentang data" wide>
            {d.periode_awal || d.periode_terakhir
              ? `${labelPeriode(d.periode_awal, d.frekuensi)} – ${labelPeriode(d.periode_terakhir, d.frekuensi)}`
              : "–"}
          </MetaItem>
          {d.deskripsi && (
            <MetaItem label="Deskripsi" wide>
              <span className="font-normal">{d.deskripsi}</span>
            </MetaItem>
          )}
        </MetaGrid>
      </SeksiBernama>

      <SeksiBernama label="Tabel sumber" title="Tabel sumber">
        {d.tabel_sumber ? (
          <div className="space-y-2 text-[13px]">
            <p className="font-medium text-foreground">
              {d.tabel_sumber.judul ?? "Tabel tanpa judul"}
            </p>
            {(d.tabel_sumber.domain ||
              d.tabel_sumber.var_id ||
              d.tabel_sumber.turvar) && (
              <p className="font-mono text-xs text-muted-foreground">
                {[
                  d.tabel_sumber.domain && `domain ${d.tabel_sumber.domain}`,
                  d.tabel_sumber.var_id && `var ${d.tabel_sumber.var_id}`,
                  d.tabel_sumber.turvar && `turvar ${d.tabel_sumber.turvar}`,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
            )}
            {d.tabel_sumber.url && (
              <a
                href={d.tabel_sumber.url}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-1 text-xs font-medium text-data-700 underline-offset-4 hover:underline dark:text-data-300"
              >
                Buka tabel di situs BPS
                <ExternalLink className="size-3" aria-hidden />
                <span className="sr-only">(tab baru)</span>
              </a>
            )}
          </div>
        ) : (
          <CatatanSheet>
            Tabel sumber belum tercatat untuk indikator ini.
          </CatatanSheet>
        )}
      </SeksiBernama>

      <SeksiBernama label="Grafik seri" title="Grafik seri">
        <GrafikSeri seri={d.seri} satuan={d.satuan} frekuensi={d.frekuensi} />
      </SeksiBernama>

      <SeksiBernama
        label="Observasi per wilayah"
        title="Observasi wilayah × periode"
      >
        <TabelObservasi
          seri={d.seri}
          satuan={d.satuan}
          frekuensi={d.frekuensi}
        />
      </SeksiBernama>

      <SeksiBernama label="Riwayat tarik" title="Riwayat tarik dataset">
        {d.riwayat_tarik.length === 0 ? (
          <CatatanSheet>Belum ada run crawler untuk dataset ini.</CatatanSheet>
        ) : (
          <ul aria-label="Riwayat tarik" className="divide-y divide-border">
            {d.riwayat_tarik.map((r) => {
              const m = metaStatusTarik(r.status);
              return (
                <li
                  key={r.run_id}
                  className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1 py-2 text-xs"
                >
                  <div className="min-w-0 flex-1">
                    <p className="text-[13px] text-foreground">
                      {r.mulai ? waktuWib(r.mulai) : "Waktu tidak tercatat"}
                    </p>
                    <p
                      className="truncate font-mono text-[11px] text-muted-foreground"
                      title={r.run_id}
                    >
                      {r.run_id}
                    </p>
                    {r.pesan && (
                      <p className="mt-0.5 text-muted-foreground">{r.pesan}</p>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    <span className="num text-muted-foreground">
                      {formatAngka(r.jumlah_baru)} baru
                    </span>
                    <StatusBadge tone={m.tone}>{m.label}</StatusBadge>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </SeksiBernama>
    </SheetBody>
  );
}

/** Wilayah utama lebih dulu: Aceh, Indonesia, lalu sisanya menurut nama. */
function urutWilayah(seri: SeriWilayah[]): SeriWilayah[] {
  const bobot = (k: string) => (k === "11" ? 0 : k === "0000" ? 1 : 2);
  return [...seri].sort(
    (a, b) =>
      bobot(a.wilayah_kode) - bobot(b.wilayah_kode) ||
      a.wilayah_nama.localeCompare(b.wilayah_nama, "id"),
  );
}

function GrafikSeri({
  seri,
  satuan,
  frekuensi,
}: {
  seri: SeriWilayah[];
  satuan: string;
  frekuensi: string;
}) {
  const urut = useMemo(
    () => urutWilayah(seri.filter((s) => s.titik.length > 0)),
    [seri],
  );
  const [pilih, setPilih] = useState<string>();
  const aktif = urut.find((s) => s.wilayah_kode === pilih) ?? urut[0];
  const nasional =
    aktif?.wilayah_kode !== "0000"
      ? urut.find((s) => s.wilayah_kode === "0000")
      : undefined;
  const baris = useMemo(() => {
    if (!aktif) return [];
    const pembanding = new Map(
      nasional?.titik.map((t) => [t.periode, t.nilai]),
    );
    return aktif.titik.map((t) => ({
      periode: t.periode,
      nilai: t.nilai,
      nasional: pembanding.get(t.periode),
    }));
  }, [aktif, nasional]);

  if (!aktif)
    return (
      <EmptyState
        title="Belum ada observasi untuk digambar."
        className="py-6"
      />
    );
  return (
    <div className="space-y-2">
      {urut.length > 1 && (
        <Select value={aktif.wilayah_kode} onValueChange={setPilih}>
          <SelectTrigger
            size="sm"
            aria-label="Wilayah grafik"
            className="w-full text-[13px] sm:w-64 md:text-[13px]"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {urut.map((s) => (
              <SelectItem key={s.wilayah_kode} value={s.wilayah_kode}>
                {s.wilayah_nama}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      )}
      <p className="sr-only">
        {`Seri ${aktif.wilayah_nama}: ${aktif.titik.length} periode, dari ${teksNilaiIndikator(aktif.titik[0].nilai, satuan)} (${labelPeriode(aktif.titik[0].periode, frekuensi)}) ke ${teksNilaiIndikator(aktif.titik[aktif.titik.length - 1].nilai, satuan)} (${labelPeriode(aktif.titik[aktif.titik.length - 1].periode, frekuensi)}).`}
      </p>
      <div className="h-52" aria-hidden>
        <ResponsiveContainer width="100%" height="100%">
          <LineChart
            data={baris}
            margin={{ top: 8, right: 8, bottom: 0, left: 0 }}
          >
            <CartesianGrid vertical={false} stroke="var(--border)" />
            <XAxis
              dataKey="periode"
              tickFormatter={(p) => labelPeriode(String(p), frekuensi)}
              tick={{ fontSize: 11, fill: "var(--muted-foreground)" }}
              axisLine={false}
              tickLine={false}
              minTickGap={24}
            />
            <YAxis
              tickFormatter={(x: number) =>
                formatNilaiIndikator(x, satuan).angka
              }
              tick={{
                fontSize: 11,
                fill: "var(--muted-foreground)",
                fontFamily: "var(--font-mono)",
              }}
              axisLine={false}
              tickLine={false}
              width={56}
              domain={["auto", "auto"]}
            />
            <Tooltip
              content={
                <GlassTooltip
                  valueFormat={(x) => teksNilaiIndikator(x, satuan)}
                  labelFormat={(l) => labelPeriode(String(l), frekuensi)}
                />
              }
              cursor={{ stroke: garda.navy[300], strokeDasharray: "3 3" }}
            />
            <Line
              type="monotone"
              dataKey="nilai"
              name={aktif.wilayah_nama}
              stroke={garda.data[600]}
              strokeWidth={2}
              dot={baris.length <= 3}
              animationDuration={900}
            />
            {nasional && (
              <Line
                type="monotone"
                dataKey="nasional"
                name={nasional.wilayah_nama}
                stroke={garda.navy[400]}
                strokeWidth={1.5}
                strokeDasharray="4 3"
                dot={false}
                connectNulls
                animationDuration={900}
              />
            )}
          </LineChart>
        </ResponsiveContainer>
      </div>
      {nasional && (
        <p className="text-[11px] text-muted-foreground">
          Garis putus-putus: {nasional.wilayah_nama} sebagai pembanding.
        </p>
      )}
    </div>
  );
}

function TabelObservasi({
  seri,
  satuan,
  frekuensi,
}: {
  seri: SeriWilayah[];
  satuan: string;
  frekuensi: string;
}) {
  const [semua, setSemua] = useState(false);
  const urut = useMemo(() => urutWilayah(seri), [seri]);
  const periode = useMemo(
    () =>
      [...new Set(seri.flatMap((s) => s.titik.map((t) => t.periode)))]
        .sort()
        .reverse(),
    [seri],
  );
  const nilai = useMemo(
    () =>
      new Map(
        seri.map((s) => [
          s.wilayah_kode,
          new Map(s.titik.map((t) => [t.periode, t.nilai])),
        ]),
      ),
    [seri],
  );
  if (periode.length === 0)
    return <CatatanSheet>Belum ada observasi.</CatatanSheet>;
  const kolom = semua ? periode : periode.slice(0, PERIODE_RINGKAS);
  return (
    <div className="space-y-2">
      <div className="scrollbar-thin max-h-96 overflow-auto rounded-md border border-border">
        <table
          aria-label="Observasi per wilayah dan periode"
          className="w-max min-w-full border-collapse text-xs"
        >
          <thead className="sticky top-0 z-[2] bg-card">
            <tr>
              <th
                scope="col"
                className="sticky left-0 z-[3] border-b border-border bg-card px-2.5 py-2 text-left font-medium text-muted-foreground"
              >
                Wilayah
              </th>
              {kolom.map((p) => (
                <th
                  key={p}
                  scope="col"
                  className="border-b border-border px-2.5 py-2 text-right font-medium whitespace-nowrap text-muted-foreground"
                >
                  {labelPeriode(p, frekuensi)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {urut.map((s) => (
              <tr key={s.wilayah_kode} className="hover:bg-secondary/50">
                <th
                  scope="row"
                  className="sticky left-0 z-[1] max-w-48 truncate border-b border-border bg-card px-2.5 py-1.5 text-left font-medium text-foreground"
                  title={`${s.wilayah_nama} (${s.wilayah_kode})`}
                >
                  {s.wilayah_nama}
                </th>
                {kolom.map((p) => {
                  const x = nilai.get(s.wilayah_kode)?.get(p);
                  return (
                    <td
                      key={p}
                      className={cn(
                        "num border-b border-border px-2.5 py-1.5 text-right whitespace-nowrap",
                        x === undefined && toneClass.netral.text,
                      )}
                    >
                      {x === undefined
                        ? "–"
                        : formatNilaiIndikator(x, satuan).angka}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-muted-foreground">
        <span>
          {formatAngka(urut.length)} wilayah × {formatAngka(kolom.length)} dari{" "}
          {formatAngka(periode.length)} periode
          {satuan ? ` · satuan ${satuan}` : ""}
        </span>
        {periode.length > PERIODE_RINGKAS && (
          <button
            type="button"
            onClick={() => setSemua((x) => !x)}
            className="font-medium text-data-700 underline-offset-4 hover:underline dark:text-data-300"
          >
            {semua
              ? `Tampilkan ${PERIODE_RINGKAS} periode terakhir`
              : `Tampilkan semua ${formatAngka(periode.length)} periode`}
          </button>
        )}
      </div>
    </div>
  );
}
