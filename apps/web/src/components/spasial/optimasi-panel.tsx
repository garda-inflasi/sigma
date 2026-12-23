"use client";

import { ArrowRight, Loader2, Save, Ship } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { PanelTitle } from "@/components/garda/page-header";
import { SpringButton } from "@/components/garda/spring-button";
import { RegionMap } from "@/components/map/region-map";
import type { MarkerWilayah } from "@/lib/peta/aceh";
import { garisRencana } from "@/lib/peta/garis-rute";
import {
  KOMODITAS_NERACA_BAWAAN,
  META_PERKIRAAN,
  keteranganPerkiraan,
  legendaNeraca,
  markerNeracaTon,
} from "@/lib/peta/neraca-perkiraan";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type {
  GeometriWilayah,
  OptimasiParams,
  RencanaOptimasi,
} from "@/lib/api/spasial";
import { useCan } from "@/lib/auth/session-context";
import { KOMODITAS } from "@/lib/data/reference";
import { formatAngka, formatRupiah, formatTanggal } from "@/lib/format";
import { useNeracaWilayah, useOptimasiRute, useRiwayatOptimasi } from "@/lib/query/hooks";
import { FormBff } from "@/components/form/form-bff";
import { skemaDariValidasi } from "@/lib/form/skema";
import { useFormBff } from "@/lib/form/use-form-bff";
import { cn } from "@/lib/utils";

const TANPA = "__tanpa";

/**
 * Optimasi rute distribusi: rencana min-cost dari wilayah surplus ke defisit untuk
 * satu komoditas. Penyesuaian satu wilayah mensimulasikan skenario pasokan (what-if)
 * dan hanya berupa simulasi; rencana tanpa skenario dapat disimpan sebagai usulan rute.
 */
export function OptimasiPanel({
  markers,
  geometri,
}: {
  markers: MarkerWilayah[];
  geometri?: GeometriWilayah[];
}) {
  const bisaSimpan = useCan("logistik.kelola");
  const optimasi = useOptimasiRute();

  const [komoditas, setKomoditas] = useState(KOMODITAS_NERACA_BAWAAN);
  const [maksJam, setMaksJam] = useState("");
  const [wilayah, setWilayah] = useState(TANPA);
  const [ton, setTon] = useState("");
  const [hasil, setHasil] = useState<RencanaOptimasi>();

  const tonNum = Number(ton.replace(",", "."));
  const skenario =
    wilayah !== TANPA &&
    ton.trim() !== "" &&
    Number.isFinite(tonNum) &&
    tonNum !== 0;
  const maksJamNum = Number(maksJam.replace(",", "."));
  const jamValid =
    maksJam.trim() === "" ||
    (Number.isFinite(maksJamNum) && maksJamNum > 0 && maksJamNum <= 240);

  const params = (simpan: boolean): OptimasiParams => ({
    komoditasKode: komoditas,
    maksJamTempuh: maksJam.trim() ? maksJamNum : undefined,
    penyesuaian: skenario
      ? [{ kabupatenKode: wilayah, ton: tonNum }]
      : undefined,
    simpan,
  });
  // Toast hasil/galat dari hook mutasi; galat juga tampil di panel. Enter di isian = "Hitung rute optimal".
  const kiriman = useFormBff<OptimasiParams, RencanaOptimasi>({
    skema: skemaOptimasi,
    kirim: (p) => optimasi.mutateAsync(p),
    sukses: (rencana) => setHasil(rencana),
  });
  // Rencana komoditas bawaan langsung dihitung sekali supaya tab tidak kosong; tidak ada yang disimpan.
  const sudahHitung = useRef(false);
  useEffect(() => {
    if (sudahHitung.current) return;
    sudahHitung.current = true;
    void kiriman.kirimNilai({ komoditasKode: KOMODITAS_NERACA_BAWAAN });
  });

  return (
    <section
      className="glass space-y-4 rounded-xl p-5"
      aria-label="Optimasi rute"
    >
      <PanelTitle
        title="Optimasi rute distribusi"
        description="Rencana biaya terendah dari wilayah surplus ke wilayah defisit menurut neraca terbaru; volume tersalur dimaksimalkan lebih dulu. Jarak mengikuti jaringan jalan dan kapal penyeberangan."
      />
      <FormBff
        onKirim={kiriman.kirimDari(() => params(false))}
        sibuk={kiriman.pending}
        className="flex flex-wrap items-end gap-2"
      >
        <Medan label="Komoditas" className="w-full sm:w-52">
          <Select value={komoditas} onValueChange={setKomoditas}>
            <SelectTrigger
              aria-label="Komoditas optimasi"
              className="text-foreground md:text-[13px]"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {KOMODITAS.map((k) => (
                <SelectItem key={k.kode} value={k.kode}>
                  {k.nama}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Medan>
        <Medan label="Batas waktu tempuh (jam)" className="w-full sm:w-44">
          <Input
            inputMode="decimal"
            value={maksJam}
            onChange={(e) => setMaksJam(e.target.value)}
            placeholder="tanpa batas"
            className="text-foreground md:text-[13px]"
            aria-invalid={!jamValid}
          />
        </Medan>
        <Medan label="Skenario: wilayah" className="w-full sm:w-48">
          <Select value={wilayah} onValueChange={setWilayah}>
            <SelectTrigger className="text-foreground text-[13px] md:text-[13px]">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={TANPA}>Tanpa skenario</SelectItem>
              {markers.map((m) => (
                <SelectItem key={m.kode} value={m.kode}>
                  {m.nama}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Medan>
        <Medan label="Skenario: ubah surplus (ton)" className="w-full sm:w-48">
          <Input
            inputMode="decimal"
            value={ton}
            onChange={(e) => setTon(e.target.value)}
            placeholder="mis. -50 (panen gagal)"
            disabled={wilayah === TANPA}
            className="text-foreground md:text-[13px]"
          />
        </Medan>
        <SpringButton
          type="submit"
          variant="primary"
          className="w-full sm:w-auto"
          disabled={!jamValid || kiriman.pending}
        >
          {kiriman.pending && <Loader2 className="size-4 animate-spin" />}{" "}
          Hitung rute optimal
        </SpringButton>
        {bisaSimpan && (
          <Button
            type="button"
            variant="outline"
            className="w-full sm:w-auto"
            onClick={() => void kiriman.kirimNilai(params(true))}
            disabled={!jamValid || skenario || kiriman.pending}
            title={
              skenario
                ? "Skenario hanya simulasi dan tidak dapat disimpan"
                : undefined
            }
          >
            <Save className="size-4" /> Simpan sebagai usulan
          </Button>
        )}
      </FormBff>
      {kiriman.galat && (
        <p role="alert" className="text-sm text-defisit-ink dark:text-rose-300">
          {kiriman.galat.pesan}
        </p>
      )}
      {hasil && <Hasil hasil={hasil} markers={markers} geometri={geometri} />}
      <Riwayat />
    </section>
  );
}

/** Batas waktu tempuh opsional, 0–240 jam (server memeriksa ulang). */
const skemaOptimasi = skemaDariValidasi<OptimasiParams>((p) =>
  p.maksJamTempuh !== undefined && !(p.maksJamTempuh > 0 && p.maksJamTempuh <= 240)
    ? "Batas waktu tempuh harus lebih dari 0 dan paling lama 240 jam."
    : null,
);

/** Rencana yang pernah disimpan sebagai usulan rute (terbaru dulu, paling banyak 20). */
function Riwayat() {
  const { data, isLoading, isError, error } = useRiwayatOptimasi();
  return (
    <div className="space-y-2 border-t border-border pt-4" aria-label="Riwayat optimasi">
      <h3 className="text-sm font-semibold">Riwayat optimasi</h3>
      {isLoading ? (
        <p className="text-sm text-muted-foreground">Memuat riwayat…</p>
      ) : isError ? (
        <p role="alert" className="text-sm text-defisit-ink dark:text-rose-300">
          Gagal memuat riwayat optimasi{error instanceof Error ? `: ${error.message}` : "."}
        </p>
      ) : !data || data.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          Belum ada rencana yang disimpan. Hitung rute lalu pilih “Simpan sebagai usulan”.
        </p>
      ) : (
        <ul className="divide-y divide-border rounded-lg border border-border text-sm">
          {data.map((r) => (
            <li key={r.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
              <span className="font-medium">{r.komoditas}</span>
              <span className="text-xs text-muted-foreground">
                {r.perkiraan
                  ? `perkiraan, produksi ${formatTanggal(r.periode, "yyyy")}`
                  : `periode ${formatTanggal(r.periode, "MMMM yyyy")}`}
              </span>
              <span className="num text-xs text-muted-foreground">
                {formatAngka(r.totalVolumeTon, 1)} ton · {formatRupiah(r.totalBiaya, { compact: true })}
                {r.belumTerpenuhiTon > 0 && ` · defisit tersisa ${formatAngka(r.belumTerpenuhiTon, 1)} ton`}
              </span>
              <span className="ml-auto text-xs text-muted-foreground">
                oleh {r.dibuatOleh ?? "akun terhapus"}, {formatTanggal(r.dibuatPada, "d MMM yyyy, HH.mm")}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Hasil({
  hasil,
  markers,
  geometri,
}: {
  hasil: RencanaOptimasi;
  markers: MarkerWilayah[];
  geometri?: GeometriWilayah[];
}) {
  // Pilihan milik satu rencana: rencana baru dimulai tanpa pilihan.
  const [pilihan, setPilihan] = useState<{ rencana: RencanaOptimasi; idx: number }>();
  const dipilih = pilihan?.rencana === hasil ? pilihan.idx : undefined;
  const pilih = (idx: number) =>
    setPilihan(dipilih === idx ? undefined : { rencana: hasil, idx });
  const garis = useMemo(() => garisRencana(hasil, dipilih), [hasil, dipilih]);
  const { data: neraca } = useNeracaWilayah(hasil.komoditasKode);
  const penanda = useMemo(
    () => (neraca?.length ? markerNeracaTon(markers, neraca) : markers),
    [markers, neraca],
  );
  const tanpaGaris = hasil.rute.filter((r) => r.segmen.length === 0).length;
  const lewatLaut = hasil.rute.some((r) => r.sumberJarak === "MULTIMODA");

  return (
    <div className="space-y-3" aria-live="polite">
      <p className="text-sm">
        {hasil.komoditasNama}:{" "}
        <span className="num font-semibold">
          {formatAngka(hasil.totalVolumeTon, 1)} ton{hasil.perkiraan && " per bulan"}
        </span>{" "}
        tersalur lewat {hasil.rute.length} rute, estimasi biaya{" "}
        <span className="num font-semibold">
          {formatRupiah(hasil.totalBiaya, { compact: true })}
        </span>
        .
        {hasil.penghematanPersen !== null && (
          <span className="ml-2 text-muted-foreground">
            Hemat{" "}
            <span className="num font-medium text-foreground">
              {formatAngka(hasil.penghematanPersen, 1)}%
            </span>{" "}
            dibanding rencana serakah (pasangan terdekat dulu).
          </span>
        )}
        {hasil.optimasiId && (
          <span className="ml-2 text-muted-foreground">
            Disimpan sebagai {hasil.optimasiKode ?? hasil.optimasiId}.
          </span>
        )}
      </p>
      {hasil.perkiraan && (
        <p className="text-xs text-muted-foreground">
          {keteranganPerkiraan(neraca) ??
            "Neracanya perkiraan dari produksi BPS dikurangi konsumsi rumah tangga, bukan data resmi."}
        </p>
      )}
      {hasil.keteranganSumber && (
        <p className="text-xs text-muted-foreground">{hasil.keteranganSumber}</p>
      )}
      {hasil.rute.length > 0 && (
        <div className="grid gap-3 lg:grid-cols-2">
          <RegionMap
            markers={penanda}
            metaStatus={neraca?.length ? META_PERKIRAAN : undefined}
            legenda={neraca?.length ? legendaNeraca(penanda) : undefined}
            geometri={geometri}
            garisUkur={garis}
            onSelectRute={pilih}
            className="h-80 lg:h-full lg:min-h-80"
          />
          <ul
            aria-label="Rute dalam rencana"
            className="divide-y divide-border self-start rounded-lg border border-border text-sm"
          >
            {hasil.rute.map((r, i) => (
              <li key={r.id}>
                <button
                  type="button"
                  aria-pressed={dipilih === i}
                  onClick={() => pilih(i)}
                  className={cn(
                    "flex w-full flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-left transition-colors hover:bg-secondary/60",
                    dipilih === i && "bg-secondary",
                  )}
                >
                  <span className="flex min-w-0 items-center gap-2 font-medium">
                    {r.asal}
                    <ArrowRight
                      className="size-3.5 shrink-0 text-muted-foreground"
                      aria-hidden
                    />
                    {r.tujuan}
                    {r.sumberJarak === "MULTIMODA" && (
                      <span className="inline-flex items-center gap-1 text-xs font-normal text-muted-foreground">
                        <Ship className="size-3.5" aria-hidden />
                        dengan kapal
                      </span>
                    )}
                  </span>
                  <span className="num ml-auto text-xs text-muted-foreground">
                    {formatAngka(r.volumeTon, 1)} ton ·{" "}
                    {formatAngka(r.jarakKm, 1)} km
                    {r.sumberJarak === "ESTIMASI" && " (perkiraan)"} ·{" "}
                    {formatAngka(r.jamTempuh, 1)} jam ·{" "}
                    {formatRupiah(r.biaya, { compact: true })}
                  </span>
                  {r.alasanDampak && (
                    <span className="basis-full text-xs text-amber-700 dark:text-amber-400">
                      Terkena gangguan: {r.alasanDampak}
                    </span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
      {(tanpaGaris > 0 || lewatLaut) && (
        <p className="text-xs text-muted-foreground">
          {lewatLaut &&
            "Jarak laut dihitung dengan tarif ton-km yang sama seperti jarak darat; tarif kapal belum termasuk. "}
          {tanpaGaris > 0 &&
            `Garis ${tanpaGaris} rute belum dapat digambar; jarak dan biayanya tetap dihitung.`}
        </p>
      )}
      <Sisa judul="Defisit belum terpenuhi" items={hasil.belumTerpenuhi} />
      <Sisa judul="Surplus tak tersalurkan" items={hasil.surplusSisa} />
    </div>
  );
}

function Sisa({
  judul,
  items,
}: {
  judul: string;
  items: RencanaOptimasi["belumTerpenuhi"];
}) {
  if (items.length === 0) return null;
  return (
    <p className="text-xs text-muted-foreground">
      <span className="font-medium text-foreground">{judul}:</span>{" "}
      {items.map((s) => `${s.nama} ${formatAngka(s.ton, 1)} ton`).join(", ")}
    </p>
  );
}

function Medan({
  label,
  className,
  children,
}: {
  label: string;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <label
      className={cn(
        "flex min-w-0 flex-col gap-1 text-xs text-muted-foreground",
        className,
      )}
    >
      {label}
      {children}
    </label>
  );
}
