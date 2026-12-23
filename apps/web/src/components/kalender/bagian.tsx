"use client";

import { AlertTriangle, ExternalLink } from "lucide-react";
import type { ReactNode } from "react";
import { FormAlert } from "@/components/form/form-field";
import { StatusBadge } from "@/components/garda/status-badge";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  pesanGalatKalender,
  type KodeNama,
  type PeristiwaRingkas,
  type RegulasiRingkas,
  type StatusKalender,
} from "@/lib/api/kalender";
import { KABUPATEN } from "@/lib/data/reference";
import { hariIniWib } from "@/lib/ml/forecast";
import {
  META_STATUS,
  metaKategori,
  namaRegulasi,
  teksRentang,
  urlAman,
} from "@/lib/kalender/tampilan";
import { useRegulasi } from "@/lib/query/kalender-hooks";
import { cn } from "@/lib/utils";

export const OPSI_KABUPATEN = KABUPATEN.map((k) => ({
  value: k.kode,
  label: `${k.jenis === "Kota" ? "Kota " : ""}${k.nama}`,
}));

export const tahunIni = () => Number(hariIniWib().slice(0, 4));

/** Referensi kalender mulai 2018; ke depan sejauh tahun yang wajar disusun lebih awal. */
export const opsiTahun = () =>
  Array.from({ length: tahunIni() + 4 - 2018 + 1 }, (_, i) => {
    const t = String(2018 + i);
    return { value: t, label: t };
  }).reverse();

/** Titik warna kategori berikut namanya. */
export function LabelKategori({
  kategori,
  className,
}: {
  kategori: string;
  className?: string;
}) {
  const m = metaKategori(kategori);
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 text-xs whitespace-nowrap",
        className,
      )}
    >
      <span aria-hidden className={cn("size-2 rounded-full", m.isi)} />
      {m.label}
    </span>
  );
}

export function StatusKalenderBadge({ status }: { status: StatusKalender }) {
  const m = META_STATUS[status] ?? { tone: "netral", label: status };
  return <StatusBadge tone={m.tone}>{m.label}</StatusBadge>;
}

export const LencanaPerkiraan = () => (
  <span
    title="Tanggal belum ditetapkan resmi dan masih dapat bergeser"
    className="inline-flex h-[22px] items-center rounded-md border border-dashed border-waspada px-2 text-xs font-medium whitespace-nowrap text-waspada-ink dark:text-amber-300"
  >
    Perkiraan
  </span>
);

export function TautanLuar({
  url,
  children,
}: {
  url: string | null;
  children: ReactNode;
}) {
  const aman = urlAman(url);
  if (!aman) return <>{children}</>;
  return (
    <a
      href={aman}
      target="_blank"
      rel="noopener noreferrer"
      className="inline-flex items-start gap-1 text-data-700 underline-offset-4 hover:underline dark:text-data-300"
    >
      <span className="min-w-0 [overflow-wrap:anywhere]">{children}</span>
      <ExternalLink className="mt-0.5 size-3.5 shrink-0" aria-hidden />
      <span className="sr-only">(buka di tab baru)</span>
    </a>
  );
}

export const TautanRegulasi = ({ r }: { r: RegulasiRingkas }) => (
  <TautanLuar url={r.url_sumber}>{namaRegulasi(r)}</TautanLuar>
);

export function DaftarRingkas({
  items,
  label,
}: {
  items: readonly PeristiwaRingkas[];
  label: string;
}) {
  return (
    <ul aria-label={label} className="flex flex-col gap-1 text-[13px]">
      {items.map((p) => (
        <li
          key={p.kode}
          className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5"
        >
          <span className="font-medium">{p.nama}</span>
          <span className="num text-xs text-muted-foreground">
            {teksRentang(p.tanggal_mulai, p.tanggal_selesai)}
          </span>
          <LabelKategori kategori={p.kategori} />
          {p.kepastian === "PERKIRAAN" && (
            <span className="text-xs text-waspada-ink dark:text-amber-300">
              perkiraan
            </span>
          )}
        </li>
      ))}
    </ul>
  );
}

export function GalatForm({ error }: { error: unknown }) {
  if (!error) return null;
  return (
    <FormAlert className="flex items-start gap-2">
      <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
      <span className="min-w-0">{pesanGalatKalender(error)}</span>
    </FormAlert>
  );
}

/** Select sederhana satu nilai untuk formulir. */
export function PilihSatu<T extends string>({
  id,
  value,
  onChange,
  options,
  disabled,
  describedBy,
}: {
  id: string;
  value: T;
  onChange: (v: T) => void;
  options: readonly { value: T; label: string }[];
  disabled?: boolean;
  describedBy?: string;
}) {
  return (
    <Select
      value={value}
      onValueChange={(v) => onChange(v as T)}
      disabled={disabled}
    >
      <SelectTrigger id={id} className="w-full" aria-describedby={describedBy}>
        <SelectValue />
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

const TANPA = "__tanpa";

/** Pilihan dasar hukum dari `/v1/kalender/regulasi`. Gagal dimuat tampil sebagai galat, bukan daftar kosong. */
export function PilihRegulasi({
  id,
  value,
  onChange,
}: {
  id: string;
  value: string;
  onChange: (id: string) => void;
}) {
  const { data, isLoading, error } = useRegulasi();
  return (
    <>
      <PilihSatu
        id={id}
        value={value || TANPA}
        onChange={(v) => onChange(v === TANPA ? "" : v)}
        disabled={isLoading || !!error}
        options={[
          {
            value: TANPA,
            label: isLoading ? "Memuat…" : "Belum ada dasar hukum",
          },
          ...(data ?? []).map((r) => ({
            value: r.id,
            label: `${namaRegulasi(r)}: ${r.tentang}`,
          })),
        ]}
      />
      {error && (
        <p role="alert" className="text-xs text-destructive">
          Daftar dasar hukum gagal dimuat: {pesanGalatKalender(error)}
        </p>
      )}
    </>
  );
}

/** Pilihan jamak berupa kotak centang; pilihan lama yang tidak ada di `options` tetap ikut tampil. */
export function PilihBanyak({
  legenda,
  options,
  value,
  onChange,
  tambahan = [],
  galat,
}: {
  legenda: string;
  options: readonly { value: string; label: string }[];
  value: readonly string[];
  onChange: (v: string[]) => void;
  tambahan?: readonly KodeNama[];
  galat?: string;
}) {
  const semua = [
    ...options,
    ...tambahan
      .filter((t) => !options.some((o) => o.value === t.kode))
      .map((t) => ({ value: t.kode, label: t.nama })),
  ];
  return (
    <fieldset className="min-w-0">
      <legend className="text-sm leading-snug font-medium">
        {legenda}{" "}
        <span className="num text-xs font-normal text-muted-foreground">
          ({value.length} dipilih)
        </span>
      </legend>
      <div
        className={cn(
          "scrollbar-thin mt-1.5 grid max-h-40 grid-cols-2 gap-x-3 overflow-y-auto rounded-lg border border-control-border p-2 sm:grid-cols-3",
          galat && "border-destructive",
        )}
      >
        {semua.map((o) => (
          <label
            key={o.value}
            className="flex min-h-8 min-w-0 cursor-pointer items-center gap-2 text-[13px]"
          >
            <Checkbox
              checked={value.includes(o.value)}
              onCheckedChange={(v) =>
                onChange(
                  v === true
                    ? [...value, o.value]
                    : value.filter((x) => x !== o.value),
                )
              }
            />
            <span className="min-w-0 truncate">{o.label}</span>
          </label>
        ))}
      </div>
      {galat && (
        <p role="alert" className="mt-1 text-xs font-medium text-destructive">
          {galat}
        </p>
      )}
    </fieldset>
  );
}
