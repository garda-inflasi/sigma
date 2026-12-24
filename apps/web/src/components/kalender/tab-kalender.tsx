"use client";

import { CalendarDays, ChevronLeft, ChevronRight, Loader2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import { IsiPas, KOLOM_PAS, PanelPas } from "@/components/garda/halaman-pas";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Segmented } from "@/components/garda/segmented";
import { FilterSelect } from "@/components/master/filter-select";
import { Button } from "@/components/ui/button";
import { useHariIniWib } from "@/lib/hooks/use-waktu";
import { Checkbox } from "@/components/ui/checkbox";
import {
  BATAS_HALAMAN_KALENDER,
  KATEGORI_KALENDER,
  type Kategori,
  type Peristiwa,
} from "@/lib/api/kalender";
import {
  beririsan,
  kisiBulan,
  peristiwaPada,
  pindahFokus,
  tambahBulan,
  tambahHari,
} from "@/lib/kalender/kisi";
import {
  metaKategori,
  teksCakupan,
  teksRentang,
} from "@/lib/kalender/tampilan";
import { useDaftarKalender } from "@/lib/query/kalender-hooks";
import { cn } from "@/lib/utils";
import {
  LabelKategori,
  LencanaPerkiraan,
  OPSI_KABUPATEN,
  StatusKalenderBadge,
} from "./bagian";

const NAMA_BULAN = [
  "Januari",
  "Februari",
  "Maret",
  "April",
  "Mei",
  "Juni",
  "Juli",
  "Agustus",
  "September",
  "Oktober",
  "November",
  "Desember",
];
const NAMA_HARI = [
  "Senin",
  "Selasa",
  "Rabu",
  "Kamis",
  "Jumat",
  "Sabtu",
  "Minggu",
];
const MAKS_CHIP = 3;

const tahunDari = (iso: string) => Number(iso.slice(0, 4));
const bulanDari = (iso: string) => Number(iso.slice(5, 7));
const panjang = (iso: string, i: number) =>
  `${NAMA_HARI[i]}, ${Number(iso.slice(8))} ${NAMA_BULAN[bulanDari(iso) - 1]} ${tahunDari(iso)}`;

/**
 * Tab "Kalender": tampilan bulan (kisi yang bisa dijelajahi dengan papan ketik) atau tahun, berwarna per kategori.
 * Bawaan hanya peristiwa disetujui, yaitu yang dibaca model; draf dan usulan dapat ikut ditampilkan.
 */
export function TabKalender({ onBuka }: { onBuka: (id: string) => void }) {
  const hariIni = useHariIniWib();
  const [tampilan, setTampilan] = useState<"bulan" | "tahun">("bulan");
  const [pilih, setPilih] = useState(hariIni);
  const [kabupaten, setKabupaten] = useState<string>();
  const [kategori, setKategori] = useState<string>();
  const [denganUsulan, setDenganUsulan] = useState(false);
  const tahun = tahunDari(pilih);

  // Satu permintaan per tahun, dilebihkan seminggu untuk hari bulan tetangga di tepi kisi.
  const { data, isLoading, error, refetch } = useDaftarKalender({
    dari: tambahHari(`${tahun}-01-01`, -7),
    sampai: tambahHari(`${tahun}-12-31`, 7),
    status: denganUsulan ? "DISETUJUI,DIAJUKAN,DRAF" : "DISETUJUI",
    kabupaten,
    kategori,
    limit: BATAS_HALAMAN_KALENDER,
  });
  const items = useMemo(() => data?.data ?? [], [data]);
  const geser = (n: number) =>
    setPilih((p) => tambahBulan(p, tampilan === "bulan" ? n : n * 12));

  return (
    <>
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        <Button
          variant="outline"
          size="icon-sm"
          aria-label={
            tampilan === "bulan" ? "Bulan sebelumnya" : "Tahun sebelumnya"
          }
          onClick={() => geser(-1)}
        >
          <ChevronLeft />
        </Button>
        <h2
          aria-live="polite"
          className="min-w-36 text-center text-display-sm font-semibold"
        >
          {tampilan === "bulan" ? `${NAMA_BULAN[bulanDari(pilih) - 1]} ` : ""}
          {tahun}
        </h2>
        <Button
          variant="outline"
          size="icon-sm"
          aria-label={
            tampilan === "bulan" ? "Bulan berikutnya" : "Tahun berikutnya"
          }
          onClick={() => geser(1)}
        >
          <ChevronRight />
        </Button>
        <Button variant="outline" size="sm" onClick={() => setPilih(hariIni)}>
          Hari ini
        </Button>
        <Segmented
          size="sm"
          layoutId="tampilan-kalender"
          value={tampilan}
          onChange={setTampilan}
          options={[
            { value: "bulan", label: "Bulan" },
            { value: "tahun", label: "Tahun" },
          ]}
        />
        <FilterSelect
          label="Kabupaten/kota"
          value={kabupaten}
          onChange={setKabupaten}
          options={OPSI_KABUPATEN}
        />
        <FilterSelect
          label="Kategori"
          value={kategori}
          onChange={setKategori}
          options={KATEGORI_KALENDER.map((k) => ({
            value: k,
            label: metaKategori(k).label,
          }))}
        />
        <label className="flex min-h-8 cursor-pointer items-center gap-2 text-[13px]">
          <Checkbox
            checked={denganUsulan}
            onCheckedChange={(v) => setDenganUsulan(v === true)}
          />
          Tampilkan draf dan usulan
        </label>
        {isLoading && (
          <span
            role="status"
            className="flex items-center gap-1.5 text-xs text-muted-foreground"
          >
            <Loader2 className="size-3.5 animate-spin" aria-hidden /> Memuat
            peristiwa…
          </span>
        )}
      </div>

      {error && !data ? (
        <PanelGalat
          judul="Kalender gagal dimuat"
          error={error}
          onCoba={() => void refetch()}
        />
      ) : (
        <>
          {data && data.total > items.length && (
            <p role="status" className="shrink-0 text-xs text-waspada-ink">
              Hanya {items.length} dari {data.total} peristiwa yang tampil.
              Persempit dengan filter kabupaten atau kategori.
            </p>
          )}
          {tampilan === "bulan" ? (
            <TampilanBulan
              pilih={pilih}
              setPilih={setPilih}
              hariIni={hariIni}
              items={items}
              memuat={isLoading}
              onBuka={onBuka}
            />
          ) : (
            <TampilanTahun
              tahun={tahun}
              hariIni={hariIni}
              items={items}
              memuat={isLoading}
              onBulan={(b) => {
                setPilih(`${tahun}-${String(b).padStart(2, "0")}-01`);
                setTampilan("bulan");
              }}
            />
          )}
          <Legenda />
        </>
      )}
    </>
  );
}

function Legenda() {
  return (
    <ul
      aria-label="Legenda warna"
      className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground"
    >
      {KATEGORI_KALENDER.map((k: Kategori) => (
        <li key={k}>
          <LabelKategori kategori={k} />
        </li>
      ))}
      <li className="flex items-center gap-1.5 text-xs">
        <span
          aria-hidden
          className="size-3 rounded border border-dashed border-foreground"
        />
        Garis putus: tanggal perkiraan
      </li>
    </ul>
  );
}

function TampilanBulan({
  pilih,
  setPilih,
  hariIni,
  items,
  memuat,
  onBuka,
}: {
  pilih: string;
  setPilih: (iso: string) => void;
  hariIni: string;
  items: Peristiwa[];
  memuat: boolean;
  onBuka: (id: string) => void;
}) {
  const kisi = useRef<HTMLDivElement>(null);
  const daftar = useRef<HTMLUListElement>(null);
  // Fokus dipindah sesudah render karena sel tujuan bisa berada di bulan lain.
  const pindah = useRef(false);
  useEffect(() => {
    if (!pindah.current) return;
    pindah.current = false;
    kisi.current
      ?.querySelector<HTMLElement>(`[data-tanggal="${pilih}"]`)
      ?.focus();
  }, [pilih]);

  const bulan = bulanDari(pilih);
  const minggu = kisiBulan(tahunDari(pilih), bulan);
  const terpilih = peristiwaPada(items, pilih);

  return (
    <IsiPas kolom="lg:grid-cols-[minmax(0,1fr)_20rem]">
      <PanelPas tanpaPadding className={KOLOM_PAS}>
        <div
          ref={kisi}
          role="grid"
          aria-label={`Kalender ${NAMA_BULAN[bulan - 1]} ${tahunDari(pilih)}`}
          aria-busy={memuat || undefined}
          className={cn("min-w-0", memuat && "opacity-60")}
          onKeyDown={(e) => {
            if (e.ctrlKey || e.metaKey || e.altKey) return;
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              daftar.current?.querySelector("button")?.focus();
              return;
            }
            const tujuan = pindahFokus(pilih, e.key);
            if (!tujuan) return;
            e.preventDefault();
            pindah.current = true;
            setPilih(tujuan);
          }}
        >
          <div role="row" className="grid grid-cols-7 border-b border-border">
            {NAMA_HARI.map((h) => (
              <span
                key={h}
                role="columnheader"
                aria-label={h}
                className="bg-secondary px-1.5 py-1.5 text-center text-[11px] font-medium text-muted-foreground sm:text-left"
              >
                {h.slice(0, 3)}
              </span>
            ))}
          </div>
          {minggu.map((m) => (
            <div
              key={m[0]}
              role="row"
              className="grid grid-cols-7 border-b border-border last:border-b-0"
            >
              {m.map((h, i) => {
                const ada = peristiwaPada(items, h);
                const libur = i === 6 || ada.some((p) => p.hari_libur);
                return (
                  <div
                    key={h}
                    role="gridcell"
                    data-tanggal={h}
                    tabIndex={h === pilih ? 0 : -1}
                    aria-selected={h === pilih}
                    aria-current={h === hariIni ? "date" : undefined}
                    aria-label={`${panjang(h, i)}. ${
                      memuat
                        ? "Memuat"
                        : ada.length === 0
                          ? "Tidak ada peristiwa"
                          : `${ada.length} peristiwa: ${ada
                              .map(
                                (p) =>
                                  p.nama +
                                  (p.kepastian === "PERKIRAAN"
                                    ? " (perkiraan)"
                                    : ""),
                              )
                              .join(", ")}`
                    }`}
                    onClick={() => setPilih(h)}
                    className={cn(
                      "flex min-h-14 min-w-0 cursor-pointer flex-col gap-0.5 border-r border-border p-1 outline-none last:border-r-0 hover:bg-secondary/60 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset sm:min-h-24",
                      bulanDari(h) !== bulan && "bg-secondary/40 opacity-60",
                      h === pilih && "bg-accent",
                    )}
                  >
                    <span
                      className={cn(
                        "num grid size-6 place-items-center rounded-full text-xs",
                        libur &&
                          "font-semibold text-defisit-ink dark:text-rose-300",
                        h === hariIni &&
                          "bg-primary text-primary-foreground dark:text-primary-foreground",
                      )}
                    >
                      {Number(h.slice(8))}
                    </span>
                    <span className="hidden min-w-0 flex-col gap-0.5 sm:flex">
                      {ada.slice(0, MAKS_CHIP).map((p) => (
                        <Chip key={p.id} p={p} />
                      ))}
                      {ada.length > MAKS_CHIP && (
                        <span className="text-[11px] text-muted-foreground">
                          +{ada.length - MAKS_CHIP} lagi
                        </span>
                      )}
                    </span>
                    <span className="flex flex-wrap gap-0.5 sm:hidden">
                      {ada.slice(0, 4).map((p) => (
                        <span
                          key={p.id}
                          className={cn(
                            "size-2 rounded-full",
                            p.kepastian === "PERKIRAAN"
                              ? `border-2 ${metaKategori(p.kategori).garis}`
                              : metaKategori(p.kategori).isi,
                          )}
                        />
                      ))}
                    </span>
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      </PanelPas>

      <PanelPas judul={panjang(pilih, minggu.flat().indexOf(pilih) % 7)}>
        {memuat ? (
          <p className="text-[13px] text-muted-foreground">Memuat peristiwa…</p>
        ) : terpilih.length === 0 ? (
          <EmptyState
            icon={CalendarDays}
            title="Tidak ada peristiwa"
            description="Pilih tanggal lain atau ubah filter."
            className="py-6"
          />
        ) : (
          <ul
            ref={daftar}
            aria-label="Peristiwa pada tanggal terpilih"
            className="flex flex-col gap-2"
          >
            {terpilih.map((p) => (
              <li key={p.id}>
                <button
                  type="button"
                  onClick={() => onBuka(p.id)}
                  className={cn(
                    "flex w-full flex-col gap-1 rounded-lg border border-l-4 border-border p-2.5 text-left outline-none hover:bg-secondary focus-visible:ring-2 focus-visible:ring-ring",
                    metaKategori(p.kategori).garis,
                    "border-y-border border-r-border dark:border-y-border dark:border-r-border",
                  )}
                >
                  <span className="text-[13px] font-medium">{p.nama}</span>
                  <span className="num text-xs text-muted-foreground">
                    {teksRentang(p.tanggal_mulai, p.tanggal_selesai)}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {teksCakupan(p)}
                  </span>
                  <span className="flex flex-wrap items-center gap-1.5">
                    <LabelKategori kategori={p.kategori} />
                    {p.hari_libur && <span className="text-xs">· Libur</span>}
                    {p.kepastian === "PERKIRAAN" && <LencanaPerkiraan />}
                    {p.status !== "DISETUJUI" && (
                      <StatusKalenderBadge status={p.status} />
                    )}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </PanelPas>
    </IsiPas>
  );
}

function Chip({ p }: { p: Peristiwa }) {
  const m = metaKategori(p.kategori);
  return (
    <span
      title={p.nama}
      className={cn(
        "flex min-w-0 items-center gap-1 rounded border bg-card px-1 text-[11px] leading-4 text-foreground",
        m.garis,
        p.kepastian === "PERKIRAAN" && "border-dashed",
        p.status !== "DISETUJUI" && "italic opacity-70",
      )}
    >
      <span
        aria-hidden
        className={cn("size-1.5 shrink-0 rounded-full", m.isi)}
      />
      <span className="truncate">{p.nama}</span>
    </span>
  );
}

function TampilanTahun({
  tahun,
  hariIni,
  items,
  memuat,
  onBulan,
}: {
  tahun: number;
  hariIni: string;
  items: Peristiwa[];
  memuat: boolean;
  onBulan: (bulan: number) => void;
}) {
  return (
    <IsiPas>
      <PanelPas>
        <div
          aria-busy={memuat || undefined}
          className={cn(
            "grid gap-3 sm:grid-cols-2 md:grid-cols-3 xl:grid-cols-4",
            memuat && "opacity-60",
          )}
        >
          {NAMA_BULAN.map((nama, b) => {
            const minggu = kisiBulan(tahun, b + 1);
            const hari = minggu.flat().filter((h) => bulanDari(h) === b + 1);
            const jumlah = items.filter((p) =>
              beririsan(p, hari[0], hari.at(-1)!),
            ).length;
            return (
              <button
                key={nama}
                type="button"
                onClick={() => onBulan(b + 1)}
                aria-label={`Buka ${nama} ${tahun}${memuat ? "" : `, ${jumlah} peristiwa`}`}
                className="rounded-lg border border-border p-2.5 text-left outline-none hover:bg-secondary/60 focus-visible:ring-2 focus-visible:ring-ring"
              >
                <span className="flex items-baseline justify-between text-[13px] font-semibold">
                  {nama}
                  <span className="num text-xs font-normal text-muted-foreground">
                    {memuat ? "…" : `${jumlah} peristiwa`}
                  </span>
                </span>
                <span className="mt-1.5 grid grid-cols-7 gap-0.5">
                  {minggu.flat().map((h) => {
                    if (bulanDari(h) !== b + 1) return <span key={h} />;
                    const ada = peristiwaPada(items, h);
                    // Peristiwa terpendek paling khas untuk hari itu: meugang tidak tertutup Ramadan sebulan.
                    const utama = [...ada].sort(
                      (x, y) => lama(x) - lama(y),
                    )[0] as Peristiwa | undefined;
                    const m = utama && metaKategori(utama.kategori);
                    return (
                      <span
                        key={h}
                        title={ada.map((p) => p.nama).join(", ") || undefined}
                        className={cn(
                          "num flex h-6 flex-col items-center justify-center rounded text-[11px] leading-none text-muted-foreground",
                          utama && "font-semibold text-foreground",
                          h === hariIni && "ring-1 ring-ring",
                        )}
                      >
                        {Number(h.slice(8))}
                        {utama && m && (
                          <span
                            className={cn(
                              "mt-0.5 h-1.5 w-4 rounded-full",
                              utama.kepastian === "PERKIRAAN"
                                ? `border border-dashed ${m.garis}`
                                : m.isi,
                            )}
                          />
                        )}
                      </span>
                    );
                  })}
                </span>
              </button>
            );
          })}
        </div>
      </PanelPas>
    </IsiPas>
  );
}

const lama = (p: Peristiwa) =>
  p.tanggal_selesai
    ? Date.parse(p.tanggal_selesai) - Date.parse(p.tanggal_mulai)
    : Infinity;
