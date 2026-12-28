"use client";

import { Camera, ImageOff, Maximize2, Minimize2 } from "lucide-react";
import { useEffect, useState } from "react";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Shimmer } from "@/components/garda/shimmer";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { MODE_MOCK } from "@/lib/api/client";
import type { UkuranFoto } from "@/lib/api/harga";
import type { EntriHarga } from "@/lib/data/types";
import { formatRupiah, formatTanggal } from "@/lib/format";
import { useFotoHarga } from "@/lib/query/hooks";
import { cn } from "@/lib/utils";

/** Alamat `blob:` untuk isi foto; dilepas saat komponen hilang atau fotonya berganti. */
function useAlamatBlob(isi: Blob | undefined) {
  const [alamat, setAlamat] = useState<string>();
  useEffect(() => {
    if (!isi) return;
    const url = URL.createObjectURL(isi);
    setAlamat(url);
    return () => {
      URL.revokeObjectURL(url);
      setAlamat(undefined);
    };
  }, [isi]);
  return alamat;
}

function useFoto(id: string, ukuran: UkuranFoto) {
  const { data, isError, error, refetch } = useFotoHarga(id, ukuran);
  return { alamat: useAlamatBlob(data), isError, error, refetch };
}

const teksAlt = (e: EntriHarga) => `Foto bukti ${e.komoditasNama}, ${e.pasarNama}`;

/** Foto asli; komponen ini baru dipasang saat dialog dibuka, jadi berkas besarnya tidak ikut dimuat bersama tabel. */
function FotoAsli({ entri }: { entri: EntriHarga }) {
  const { alamat, isError, error, refetch } = useFoto(entri.id, "asli");
  const [penuh, setPenuh] = useState(false);
  if (isError)
    return (
      <PanelGalat
        judul="Foto asli gagal dimuat."
        error={error}
        onCoba={() => void refetch()}
      />
    );
  if (!alamat)
    return (
      <div role="status" aria-label="Memuat foto asli">
        <Shimmer className="h-[50dvh] w-full rounded-lg" />
      </div>
    );
  return (
    <>
      <div
        tabIndex={0}
        role="region"
        aria-label="Foto asli"
        className="scrollbar-thin max-h-[65dvh] min-h-0 overflow-auto rounded-lg bg-muted text-center"
      >
        {/* eslint-disable-next-line @next/next/no-img-element -- alamat blob: tidak bisa lewat next/image */}
        <img
          src={alamat}
          alt={teksAlt(entri)}
          className={cn(
            penuh
              ? "max-w-none"
              : "mx-auto max-h-[65dvh] max-w-full object-contain",
          )}
        />
      </div>
      <Button
        variant="outline"
        size="sm"
        className="self-end"
        onClick={() => setPenuh((p) => !p)}
      >
        {penuh ? <Minimize2 /> : <Maximize2 />}
        {penuh ? "Paskan ke layar" : "Ukuran sebenarnya"}
      </Button>
    </>
  );
}

/**
 * Foto di modal detail: versi asli yang dipaskan ke bingkainya, dengan versi kecil (sudah ada dari tabel) sebagai
 * pengganti selama yang asli dimuat. Klik membuka dialog ukuran sebenarnya.
 */
export function FotoBuktiBesar({ entri }: { entri: EntriHarga }) {
  if (!entri.adaFoto || MODE_MOCK)
    return (
      <div className="grid min-h-64 flex-1 place-items-center content-center gap-2 rounded-lg bg-muted text-[13px] text-muted-foreground">
        <Camera className="size-5" strokeWidth={1.75} />
        {entri.adaFoto ? "Terlampir" : "Tanpa foto"}
      </div>
    );
  return <FotoBesar entri={entri} />;
}

function FotoBesar({ entri }: { entri: EntriHarga }) {
  const kecil = useFoto(entri.id, "thumb");
  const asli = useFoto(entri.id, "asli");
  const [buka, setBuka] = useState(false);
  if (asli.isError)
    return (
      <PanelGalat
        judul="Foto gagal dimuat."
        error={asli.error}
        onCoba={() => void asli.refetch()}
      />
    );
  const alamat = asli.alamat ?? kecil.alamat;
  return (
    <>
      <button
        type="button"
        onClick={() => setBuka(true)}
        aria-label={`Lihat ${teksAlt(entri).toLowerCase()}`}
        className="relative block min-h-64 w-full flex-1 overflow-hidden rounded-lg bg-muted outline-none focus-visible:ring-[3px] focus-visible:ring-ring/30"
      >
        {alamat ? (
          // eslint-disable-next-line @next/next/no-img-element -- alamat blob: tidak bisa lewat next/image
          <img
            src={alamat}
            alt={teksAlt(entri)}
            className={cn(
              "absolute inset-0 size-full object-contain transition",
              !asli.alamat && "blur-sm",
            )}
          />
        ) : (
          <Shimmer className="absolute inset-0 size-full" />
        )}
        <span className="absolute right-2 bottom-2 inline-flex items-center gap-1.5 rounded-md bg-navy-950/70 px-2 py-1 text-xs font-medium text-white">
          <Maximize2 className="size-3.5" /> Perbesar
        </span>
      </button>
      <DialogFoto entri={entri} buka={buka} onBuka={setBuka} />
    </>
  );
}

/** Kotak yang sama untuk foto dan ikon, supaya sejajar dari baris ke baris dan muat di tinggi baris tabel. */
const KOTAK_SEL = "size-8 shrink-0";

/**
 * Foto bukti petugas di sel tabel: versi kecil di tempat, versi asli dalam dialog saat diklik. Tanpa foto (atau di mode mock, yang
 * tidak punya berkas) hanya ikon kamera.
 */
export function FotoBukti({ entri }: { entri: EntriHarga }) {
  if (!entri.adaFoto || MODE_MOCK)
    return (
      <span className={cn(KOTAK_SEL, "grid place-items-center")}>
        <Camera
          className={cn(
            "size-4",
            entri.adaFoto ? "text-data-600" : "opacity-25",
          )}
          aria-label={entri.adaFoto ? "Ada foto" : "Tanpa foto"}
        />
      </span>
    );
  return <FotoKecil entri={entri} />;
}

function DialogFoto({
  entri,
  buka,
  onBuka,
}: {
  entri: EntriHarga;
  buka: boolean;
  onBuka: (buka: boolean) => void;
}) {
  return (
    <Dialog open={buka} onOpenChange={onBuka}>
      <DialogContent className="sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>Foto bukti {entri.komoditasNama}</DialogTitle>
          <DialogDescription>
            {entri.pasarNama}, {formatRupiah(entri.harga)}/{entri.satuan}
            {entri.petugasNama ? `, ${entri.petugasNama}` : ""},{" "}
            {formatTanggal(entri.dicatatPada, "d MMM yyyy, HH.mm")}
          </DialogDescription>
        </DialogHeader>
        <FotoAsli entri={entri} />
      </DialogContent>
    </Dialog>
  );
}

function FotoKecil({ entri }: { entri: EntriHarga }) {
  const { alamat, isError } = useFoto(entri.id, "thumb");
  const [buka, setBuka] = useState(false);
  return (
    // Klik di dialog ikut merambat lewat pohon React ke baris tabel, yang akan membuka panel detail.
    <span className="flex shrink-0" onClick={(ev) => ev.stopPropagation()}>
      <button
        type="button"
        onClick={() => setBuka(true)}
        aria-label={`Lihat ${teksAlt(entri).toLowerCase()}`}
        title={isError ? "Foto tidak bisa dimuat" : "Lihat foto asli"}
        className={cn(
          KOTAK_SEL,
          "relative grid place-items-center overflow-hidden rounded-md border border-border bg-muted text-muted-foreground outline-none hover:border-data-600 focus-visible:ring-[3px] focus-visible:ring-ring/30",
        )}
      >
        {alamat ? (
          // eslint-disable-next-line @next/next/no-img-element -- alamat blob: tidak bisa lewat next/image
          <img
            src={alamat}
            alt=""
            className="absolute inset-0 size-full object-cover"
          />
        ) : isError ? (
          <ImageOff className="size-4" />
        ) : (
          <Shimmer className="size-full" />
        )}
      </button>
      <DialogFoto entri={entri} buka={buka} onBuka={setBuka} />
    </span>
  );
}
