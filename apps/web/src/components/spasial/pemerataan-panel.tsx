"use client";

import {
  ArrowRight,
  FlaskConical,
  Loader2,
  Plus,
  RotateCcw,
  Ship,
  X,
} from "lucide-react";
import { useMemo, useState } from "react";
import { FormBff } from "@/components/form/form-bff";
import { EmptyState } from "@/components/garda/empty-state";
import { IsiPas, KOLOM_PAS, PanelPas } from "@/components/garda/halaman-pas";
import { PanelGalat } from "@/components/garda/panel-galat";
import { SpringButton } from "@/components/garda/spring-button";
import { StatusBadge } from "@/components/garda/status-badge";
import { RegionMap } from "@/components/map/region-map";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { BATAS_MAKS_JAM, BATAS_TON_PENYESUAIAN } from "@/lib/api/pemerataan";
import type { GeometriWilayah } from "@/lib/api/spasial";
import { KOMODITAS } from "@/lib/data/reference";
import type { AnalisisPemerataan, SkenarioPemerataan } from "@/lib/data/types";
import { skemaDariValidasi } from "@/lib/form/skema";
import { useFormBff } from "@/lib/form/use-form-bff";
import { formatAngka, formatRupiah } from "@/lib/format";
import type { MarkerWilayah } from "@/lib/peta/aceh";
import { garisAliran } from "@/lib/peta/garis-rute";
import {
  META_KATEGORI,
  META_LANGKAH,
  formatBps,
  formatPp,
  markerDariPemerataan,
} from "@/lib/peta/pemerataan";
import { usePemerataanInflasi, useSimulasiPemerataan } from "@/lib/query/hooks";
import { cn } from "@/lib/utils";

const SEMUA = "__semua";
const MAKS_PENYESUAIAN = 10;

interface BarisPenyesuaian {
  id: number;
  kabupatenKode: string;
  ton: string;
}

const angkaIsian = (s: string) => Number(s.trim().replace(",", "."));

/** Validasi klien yang sama dengan batas server; pesan per form. */
const skemaSimulasi = skemaDariValidasi<SkenarioPemerataan>((s) => {
  if (
    s.maksJamTempuh !== undefined &&
    !(s.maksJamTempuh > 0 && s.maksJamTempuh <= BATAS_MAKS_JAM)
  )
    return `Batas waktu tempuh harus lebih dari 0 dan paling lama ${BATAS_MAKS_JAM} jam.`;
  if (
    s.efektivitas !== undefined &&
    !(s.efektivitas >= 0 && s.efektivitas <= 1)
  )
    return "Efektivitas harus 0–100%.";
  const salah = (s.penyesuaian ?? []).find(
    (p) =>
      !p.kabupatenKode ||
      !Number.isFinite(p.ton) ||
      p.ton === 0 ||
      Math.abs(p.ton) > BATAS_TON_PENYESUAIAN,
  );
  if (salah)
    return `Setiap penyesuaian butuh wilayah dan perubahan neraca bukan nol, paling banyak ±${formatAngka(BATAS_TON_PENYESUAIAN)} ton.`;
  return null;
});

const totalVolume = (a?: AnalisisPemerataan) =>
  a?.aliran.reduce((s, x) => s + x.volumeTon, 0) ?? 0;
const totalBiaya = (a?: AnalisisPemerataan) =>
  a?.aliran.reduce((s, x) => s + x.biayaRp, 0) ?? 0;

/**
 * Lapisan Pemerataan di /peta: garis aliran surplus → defisit (putus-putus bergerak, berpanah) di peta Leaflet,
 * daftar aliran, paket solusi, dan simulasi what-if yang dihitung server tanpa menulis data.
 */
export function PemerataanPanel({
  geometri,
  markersCadangan,
}: {
  geometri?: GeometriWilayah[];
  /** Status wilayah biasa, dipakai bila analisis belum punya daftar wilayah. */
  markersCadangan?: MarkerWilayah[];
}) {
  const [komoditas, setKomoditas] = useState(SEMUA);
  const kodeKomoditas = komoditas === SEMUA ? "" : komoditas;
  const dasar = usePemerataanInflasi(kodeKomoditas);
  const simulasi = useSimulasiPemerataan();
  // Hasil simulasi hanya berlaku untuk komoditas yang disimulasikan.
  const [hasil, setHasil] = useState<{
    komoditas: string;
    data: AnalisisPemerataan;
  }>();
  const hasilSim = hasil?.komoditas === kodeKomoditas ? hasil.data : undefined;
  const tampil = hasilSim ?? dasar.data;

  // Pilihan aliran milik satu hasil: hasil baru dimulai tanpa pilihan.
  const [pilihan, setPilihan] = useState<{
    sumber: AnalisisPemerataan;
    idx: number;
  }>();
  const dipilih =
    pilihan && pilihan.sumber === tampil ? pilihan.idx : undefined;
  const pilihAliran = (idx: number) =>
    tampil && setPilihan(dipilih === idx ? undefined : { sumber: tampil, idx });
  const [kab, setKab] = useState<string>();

  const markers = useMemo(
    () =>
      tampil && tampil.wilayah.length > 0
        ? markerDariPemerataan(tampil.wilayah)
        : (markersCadangan ?? []),
    [tampil, markersCadangan],
  );
  const garis = useMemo(
    () => (tampil ? garisAliran(tampil.aliran, dipilih) : null),
    [tampil, dipilih],
  );
  const wilayahUrut = useMemo(
    () =>
      [...(dasar.data?.wilayah ?? [])].sort((a, b) =>
        a.nama.localeCompare(b.nama, "id"),
      ),
    [dasar.data],
  );

  // ── Isian simulasi ──
  const [efektivitas, setEfektivitas] = useState(70);
  const [maksJam, setMaksJam] = useState("");
  const [gangguan, setGangguan] = useState<string[]>([]);
  const [penyesuaian, setPenyesuaian] = useState<BarisPenyesuaian[]>([]);
  const [idBerikut, setIdBerikut] = useState(1);

  const skenario = (): SkenarioPemerataan => ({
    komoditasKode: kodeKomoditas || undefined,
    efektivitas: efektivitas / 100,
    maksJamTempuh: maksJam.trim() ? angkaIsian(maksJam) : undefined,
    gangguanTambahan: gangguan.length > 0 ? gangguan : undefined,
    penyesuaian:
      penyesuaian.length > 0
        ? penyesuaian.map((p) => ({
            kabupatenKode: p.kabupatenKode,
            ton: angkaIsian(p.ton),
          }))
        : undefined,
  });
  const kiriman = useFormBff<SkenarioPemerataan, AnalisisPemerataan>({
    skema: skemaSimulasi,
    kirim: (s) => simulasi.mutateAsync(s),
    sukses: (data, s) => setHasil({ komoditas: s.komoditasKode ?? "", data }),
  });

  const ubahBaris = (id: number, ubah: Partial<BarisPenyesuaian>) =>
    setPenyesuaian((rows) =>
      rows.map((r) => (r.id === id ? { ...r, ...ubah } : r)),
    );

  if (dasar.isError && !dasar.data)
    return (
      <PanelGalat
        judul="Analisis pemerataan gagal dimuat"
        error={dasar.error}
        onCoba={() => void dasar.refetch()}
      />
    );

  return (
    <IsiPas kolom="lg:grid-cols-[minmax(0,1fr)_23rem]">
      <section
        aria-label="Peta aliran pemerataan"
        className="glass flex min-w-0 flex-col overflow-hidden rounded-lg lg:h-full lg:min-h-0"
      >
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border px-3 py-2">
          <Select value={komoditas} onValueChange={setKomoditas}>
            <SelectTrigger
              aria-label="Komoditas pemerataan"
              className="w-full text-foreground sm:w-56 md:text-[13px]"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={SEMUA}>Semua komoditas</SelectItem>
              {KOMODITAS.map((k) => (
                <SelectItem key={k.kode} value={k.kode}>
                  {k.nama}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <StatusBadge tone={hasilSim ? "waspada" : "data"}>
            {hasilSim ? "Hasil simulasi" : "Kondisi dasar"}
          </StatusBadge>
          {tampil?.moranGlobal && (
            <span
              className="text-xs text-muted-foreground"
              title={tampil.moranGlobal.interpretasi}
            >
              Moran&apos;s I{" "}
              <span className="num font-medium text-foreground">
                {formatAngka(tampil.moranGlobal.nilai, 3)}
              </span>
            </span>
          )}
          {tampil && (
            <span className="num ml-auto text-xs text-muted-foreground">
              {tampil.aliran.length} aliran ·{" "}
              {formatAngka(totalVolume(tampil), 1)} ton ·{" "}
              {formatRupiah(totalBiaya(tampil), { compact: true })}
            </span>
          )}
        </div>
        <RegionMap
          markers={markers}
          geometri={geometri}
          garisUkur={garis}
          onSelectRute={pilihAliran}
          isLoading={dasar.isLoading}
          selected={kab}
          onSelect={setKab}
          className="h-[52dvh] rounded-none border-0 lg:h-auto lg:min-h-0 lg:flex-1"
        />
        <div className="max-h-60 shrink-0 overflow-y-auto border-t border-border">
          {!tampil ? null : tampil.aliran.length === 0 ? (
            <EmptyState
              title="Belum ada aliran"
              description="Tidak ada pasangan surplus → defisit yang memenuhi syarat."
              className="py-6"
            />
          ) : (
            <ul
              aria-label="Aliran surplus ke defisit"
              className="divide-y divide-border text-sm"
            >
              {tampil.aliran.map((a, i) => (
                <li key={`${a.asalKode}-${a.tujuanKode}-${a.komoditasKode}`}>
                  <button
                    type="button"
                    aria-pressed={dipilih === i}
                    onClick={() => pilihAliran(i)}
                    className={cn(
                      "flex w-full flex-wrap items-center gap-x-3 gap-y-0.5 px-3 py-1.5 text-left transition-colors hover:bg-secondary/60",
                      dipilih === i && "bg-secondary",
                    )}
                  >
                    <span className="flex min-w-0 items-center gap-1.5 font-medium">
                      {a.asalNama}
                      <ArrowRight
                        className="size-3.5 shrink-0 text-muted-foreground"
                        aria-label="ke"
                      />
                      {a.tujuanNama}
                      {a.moda !== "DARAT" && (
                        <span className="inline-flex items-center gap-1 text-xs font-normal text-muted-foreground">
                          <Ship className="size-3.5" aria-hidden /> dengan kapal
                        </span>
                      )}
                    </span>
                    <span className="num ml-auto text-xs text-muted-foreground">
                      {a.komoditasNama} · {formatAngka(a.volumeTon, 1)} ton ·{" "}
                      {formatAngka(a.jarakKm, 1)} km ·{" "}
                      {formatAngka(a.jamTempuh, 1)} jam ·{" "}
                      {formatRupiah(a.biayaRp, { compact: true })}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>

      <div className={KOLOM_PAS}>
        <PanelPas
          judul="Simulasi pemerataan"
          deskripsi="What-if; dihitung server tanpa menyimpan data."
        >
          <FormBff
            onKirim={kiriman.kirimDari(skenario)}
            sibuk={kiriman.pending}
            className="space-y-3"
            aria-label="Simulasi pemerataan"
          >
            <label className="flex flex-col gap-1 text-xs text-muted-foreground">
              <span className="flex justify-between">
                Efektivitas penyaluran{" "}
                <span className="num font-semibold text-foreground">
                  {efektivitas}%
                </span>
              </span>
              <input
                type="range"
                min={0}
                max={100}
                step={5}
                value={efektivitas}
                onChange={(e) => setEfektivitas(Number(e.target.value))}
                aria-valuetext={`${efektivitas}%`}
                className="w-full accent-data-600"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs text-muted-foreground">
              Batas waktu tempuh (jam)
              <Input
                inputMode="decimal"
                value={maksJam}
                onChange={(e) => setMaksJam(e.target.value)}
                placeholder="tanpa batas"
                className="text-foreground md:text-[13px]"
              />
            </label>
            <fieldset className="space-y-1">
              <legend className="text-xs text-muted-foreground">
                Gangguan jalan tambahan
              </legend>
              <div className="flex max-h-28 flex-wrap gap-1 overflow-y-auto rounded-md border border-border p-1.5">
                {wilayahUrut.length === 0 && (
                  <span className="text-xs text-muted-foreground">
                    Memuat wilayah…
                  </span>
                )}
                {wilayahUrut.map((w) => {
                  const aktif = gangguan.includes(w.kode);
                  return (
                    <button
                      key={w.kode}
                      type="button"
                      aria-pressed={aktif}
                      onClick={() =>
                        setGangguan((g) =>
                          aktif
                            ? g.filter((k) => k !== w.kode)
                            : [...g, w.kode],
                        )
                      }
                      className={cn(
                        "rounded-md border px-1.5 py-0.5 text-[11px] transition-colors",
                        aktif
                          ? "border-defisit bg-defisit-soft text-defisit-ink dark:bg-defisit/20 dark:text-rose-300"
                          : "border-border bg-secondary/60 text-muted-foreground hover:text-foreground",
                      )}
                    >
                      {w.nama}
                    </button>
                  );
                })}
              </div>
            </fieldset>
            <fieldset className="space-y-1.5">
              <legend className="text-xs text-muted-foreground">
                Penyesuaian neraca (ton, mis. −50 panen gagal)
              </legend>
              {penyesuaian.map((p, i) => (
                <div key={p.id} className="flex items-center gap-1.5">
                  <Select
                    value={p.kabupatenKode}
                    onValueChange={(v) => ubahBaris(p.id, { kabupatenKode: v })}
                  >
                    <SelectTrigger
                      aria-label={`Wilayah penyesuaian ${i + 1}`}
                      className="min-w-0 flex-1 text-foreground md:text-[13px]"
                    >
                      <SelectValue placeholder="Pilih wilayah…" />
                    </SelectTrigger>
                    <SelectContent>
                      {wilayahUrut.map((w) => (
                        <SelectItem key={w.kode} value={w.kode}>
                          {w.nama}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                  <Input
                    inputMode="decimal"
                    aria-label={`Perubahan neraca ${i + 1} (ton)`}
                    value={p.ton}
                    onChange={(e) => ubahBaris(p.id, { ton: e.target.value })}
                    placeholder="ton"
                    className="w-24 text-foreground md:text-[13px]"
                  />
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    aria-label={`Hapus penyesuaian ${i + 1}`}
                    onClick={() =>
                      setPenyesuaian((rows) =>
                        rows.filter((r) => r.id !== p.id),
                      )
                    }
                  >
                    <X className="size-4" />
                  </Button>
                </div>
              ))}
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={penyesuaian.length >= MAKS_PENYESUAIAN}
                onClick={() => {
                  setPenyesuaian((rows) => [
                    ...rows,
                    { id: idBerikut, kabupatenKode: "", ton: "" },
                  ]);
                  setIdBerikut((n) => n + 1);
                }}
              >
                <Plus className="size-3.5" /> Tambah penyesuaian
              </Button>
            </fieldset>
            <div className="flex flex-wrap gap-2">
              <SpringButton
                type="submit"
                variant="primary"
                disabled={kiriman.pending}
              >
                {kiriman.pending ? (
                  <Loader2 className="size-4 animate-spin" />
                ) : (
                  <FlaskConical className="size-4" />
                )}
                Jalankan simulasi
              </SpringButton>
              {hasilSim && (
                <Button
                  type="button"
                  variant="ghost"
                  onClick={() => setHasil(undefined)}
                >
                  <RotateCcw className="size-4" /> Kondisi dasar
                </Button>
              )}
            </div>
            {kiriman.galat && (
              <p
                role="alert"
                className="text-sm text-defisit-ink dark:text-rose-300"
              >
                {kiriman.galat.pesan}
              </p>
            )}
          </FormBff>
          {hasilSim && (
            <DampakSimulasi dasar={dasar.data} simulasi={hasilSim} />
          )}
        </PanelPas>

        <PanelPas
          judul="Paket solusi"
          deskripsi="Langkah per daerah defisit, urut prioritas."
        >
          {!tampil || tampil.paket.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              Belum ada paket solusi.
            </p>
          ) : (
            <ol aria-label="Paket solusi pemerataan" className="space-y-2">
              {tampil.paket.slice(0, 8).map((p) => (
                <li key={`${p.kabupatenKode}-${p.komoditasKode}`}>
                  <button
                    type="button"
                    onClick={() => setKab(p.kabupatenKode)}
                    aria-pressed={kab === p.kabupatenKode}
                    className={cn(
                      "w-full rounded-lg border border-border bg-card/70 p-2.5 text-left text-[13px] hover:bg-secondary/60",
                      kab === p.kabupatenKode && "bg-secondary",
                    )}
                  >
                    <span className="flex flex-wrap items-center gap-x-2">
                      <span className="num font-semibold">#{p.prioritas}</span>
                      <span className="font-semibold">{p.kabupatenNama}</span>
                      <span className="text-xs text-muted-foreground">
                        {p.komoditasNama}
                      </span>
                      {(() => {
                        const w = tampil.wilayah.find(
                          (x) => x.kode === p.kabupatenKode,
                        );
                        return w ? (
                          <StatusBadge
                            tone={META_KATEGORI[w.kategori].tone}
                            className="ml-auto h-5 text-[10px]"
                            dot={false}
                          >
                            {META_KATEGORI[w.kategori].label}
                          </StatusBadge>
                        ) : null;
                      })()}
                    </span>
                    <span className="mt-1 block text-xs text-muted-foreground">
                      {p.langkah
                        .map((l) => META_LANGKAH[l.jenis].label)
                        .filter((v, i, arr) => arr.indexOf(v) === i)
                        .join(" · ")}
                    </span>
                    <span className="num mt-1 block text-xs">
                      Harga −{formatAngka(p.estimasi.penurunanHargaPct, 1)}% ·
                      inflasi kab{" "}
                      {formatPp(p.estimasi.penurunanInflasiKabPp, 3)}
                    </span>
                  </button>
                </li>
              ))}
            </ol>
          )}
          {tampil && (
            <p className="mt-2 text-[11px] text-muted-foreground">
              {tampil.dampak.catatan ||
                "Estimasi berbasis elastisitas harga & bobot IHK; bukan angka resmi."}
            </p>
          )}
        </PanelPas>
      </div>
    </IsiPas>
  );
}

/** Perbandingan hasil simulasi dengan kondisi dasar. */
function DampakSimulasi({
  dasar,
  simulasi,
}: {
  dasar?: AnalisisPemerataan;
  simulasi: AnalisisPemerataan;
}) {
  const baris: { label: string; nilai: string; selisih: string | null }[] = [
    {
      label: "Penurunan inflasi provinsi",
      nilai: formatPp(simulasi.dampak.provinsiPp, 3),
      selisih: dasar
        ? selisih(simulasi.dampak.provinsiPp - dasar.dampak.provinsiPp, "pp", 3)
        : null,
    },
    {
      label: "Andil nasional",
      nilai: formatBps(simulasi.dampak.nasionalBps),
      selisih: dasar
        ? selisih(
            simulasi.dampak.nasionalBps - dasar.dampak.nasionalBps,
            "bps",
            2,
          )
        : null,
    },
    {
      label: "Volume tersalur",
      nilai: `${formatAngka(totalVolume(simulasi), 1)} ton`,
      selisih: dasar
        ? selisih(totalVolume(simulasi) - totalVolume(dasar), "ton", 1)
        : null,
    },
    {
      label: "Biaya logistik",
      nilai: formatRupiah(totalBiaya(simulasi), { compact: true }),
      selisih: dasar
        ? selisihRupiah(totalBiaya(simulasi) - totalBiaya(dasar))
        : null,
    },
    {
      label: "Jumlah aliran",
      nilai: String(simulasi.aliran.length),
      selisih: dasar
        ? selisih(simulasi.aliran.length - dasar.aliran.length, "", 0)
        : null,
    },
  ];
  const s = simulasi.skenario;
  return (
    <div
      className="mt-3 space-y-2 border-t border-border pt-3"
      aria-live="polite"
    >
      <h3 className="text-sm font-semibold">Dampak simulasi</h3>
      <dl aria-label="Dampak simulasi" className="space-y-1 text-[13px]">
        {baris.map((b) => (
          <div
            key={b.label}
            className="flex flex-wrap items-baseline justify-between gap-x-2"
          >
            <dt className="text-muted-foreground">{b.label}</dt>
            <dd className="num font-semibold">
              {b.nilai}
              {b.selisih && (
                <span className="ml-1.5 text-xs font-normal text-muted-foreground">
                  ({b.selisih} vs dasar)
                </span>
              )}
            </dd>
          </div>
        ))}
      </dl>
      {s && (
        <p className="text-[11px] text-muted-foreground">
          Skenario dipakai server: efektivitas{" "}
          {formatAngka((s.efektivitas ?? 0) * 100)}%
          {s.maksJamTempuh !== undefined &&
            `, maks ${s.maksJamTempuh.toLocaleString("id-ID", { maximumFractionDigits: 1 })} jam`}
          {s.gangguanTambahan &&
            s.gangguanTambahan.length > 0 &&
            `, gangguan ${s.gangguanTambahan.length} wilayah`}
          {s.penyesuaian &&
            s.penyesuaian.length > 0 &&
            `, ${s.penyesuaian.length} penyesuaian neraca`}
          .
        </p>
      )}
    </div>
  );
}

function selisih(n: number, satuan: string, digit: number): string {
  const nilai = Math.abs(n).toLocaleString("id-ID", {
    minimumFractionDigits: digit,
    maximumFractionDigits: digit,
  });
  return `${n > 0 ? "+" : n < 0 ? "−" : "±"}${nilai}${satuan ? ` ${satuan}` : ""}`;
}

function selisihRupiah(n: number): string {
  return `${n > 0 ? "+" : n < 0 ? "−" : "±"}${formatRupiah(Math.abs(n), { compact: true })}`;
}
