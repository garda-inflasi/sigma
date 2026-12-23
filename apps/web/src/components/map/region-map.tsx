"use client";

import dynamic from "next/dynamic";
import { useMemo, useState } from "react";
import { Shimmer } from "@/components/garda/shimmer";
import type { GeometriWilayah } from "@/lib/api/spasial";
import type { GangguanPeta } from "./region-map-leaflet";
import {
  META_STATUS,
  teksDeltaWilayah,
  type LegendaPeta,
  type MarkerWilayah,
  type MetaStatus,
  type StatusWilayah,
  type TitikPeta,
} from "@/lib/peta/aceh";
import { GAYA_GARIS, jenisTampil, type GarisUkurPeta } from "@/lib/peta/garis-rute";
import { cn } from "@/lib/utils";

const PetaLeaflet = dynamic(() => import("./region-map-leaflet"), {
  ssr: false,
  loading: () => <Shimmer className="size-full rounded-none" />,
});

const URUTAN_STATUS: StatusWilayah[] = [
  "defisit",
  "waspada",
  "normal",
  "surplus",
  "tanpa_data",
];

/**
 * Peta interaktif Provinsi Aceh: poligon status per kabupaten/kota, pin ibu kota, serta pasar dan cold storage
 * opsional. `onKlikPeta` menerima koordinat `(lat, lng)` titik yang diklik.
 */
export function RegionMap({
  markers,
  metaStatus = META_STATUS,
  legenda,
  geometri,
  titikLain,
  titikCari,
  garisUkur,
  gangguanJalan,
  onSelectRute,
  isLoading,
  selected,
  onSelect,
  onKlikPeta,
  onKlikTitik,
  aksiPopup,
  fokusPilihan,
  className,
}: {
  markers?: MarkerWilayah[];
  metaStatus?: MetaStatus;
  /** Menggantikan legenda status, untuk penanda yang membawa `tampilan` sendiri. */
  legenda?: LegendaPeta;
  geometri?: GeometriWilayah[];
  titikLain?: TitikPeta[];
  titikCari?: { lat: number; lng: number };
  garisUkur?: GarisUkurPeta | null;
  gangguanJalan?: GangguanPeta[];
  onSelectRute?: (idx: number) => void;
  isLoading?: boolean;
  selected?: string;
  onSelect?: (kode: string) => void;
  onKlikPeta?: (lat: number, lng: number) => void;
  onKlikTitik?: (titik: TitikPeta) => void;
  aksiPopup?: { label: string; onClick: (kode: string) => void };
  fokusPilihan?: boolean;
  className?: string;
}) {
  const [tampilPasar, setTampilPasar] = useState(true);
  const [tampilCold, setTampilCold] = useState(true);
  const [tampilPertanian, setTampilPertanian] = useState(true);
  const [tampilPerkampungan, setTampilPerkampungan] = useState(true);
  const jumlahPasar = titikLain?.filter((t) => t.jenis === "pasar").length ?? 0;
  const jumlahCold =
    titikLain?.filter((t) => t.jenis === "cold-storage").length ?? 0;
  const jumlahPertanian =
    titikLain?.filter((t) => t.jenis === "pertanian").length ?? 0;
  const jumlahPerkampungan =
    titikLain?.filter((t) => t.jenis === "perkampungan").length ?? 0;
  const titikTampil = useMemo(
    () =>
      titikLain?.filter((t) => {
        if (t.jenis === "pasar") return tampilPasar;
        if (t.jenis === "cold-storage") return tampilCold;
        if (t.jenis === "pertanian") return tampilPertanian;
        return tampilPerkampungan;
      }),
    [titikLain, tampilPasar, tampilCold, tampilPertanian, tampilPerkampungan],
  );

  const jenisGaris = jenisTampil(garisUkur);

  return (
    <div
      role="region"
      aria-label="Peta Provinsi Aceh"
      data-lenis-prevent
      className={cn(
        "relative isolate overflow-hidden rounded-lg border border-border bg-secondary",
        onKlikPeta && "[&_.leaflet-container]:cursor-crosshair",
        className,
      )}
    >
      {isLoading || !markers ? (
        <Shimmer className="size-full rounded-none" />
      ) : (
        <div className="absolute inset-0 z-0">
          <PetaLeaflet
            markers={markers}
            metaStatus={metaStatus}
            geometri={geometri}
            titikLain={titikTampil}
            titikCari={titikCari}
            garisUkur={garisUkur}
            gangguanJalan={gangguanJalan}
            onSelectRute={onSelectRute}
            selected={selected}
            onSelect={onSelect}
            onKlikPeta={onKlikPeta}
            onKlikTitik={onKlikTitik}
            aksiPopup={aksiPopup}
            fokusPilihan={fokusPilihan}
          />
        </div>
      )}

      <div className="pointer-events-none absolute top-2 left-2 z-10 flex max-w-[calc(100%-3.75rem)] flex-col items-start gap-1.5">
        <ul
          aria-label={legenda?.label ?? "Legenda status wilayah"}
          className="pointer-events-auto flex flex-wrap gap-x-2.5 gap-y-1 rounded-md border border-border bg-card/95 px-2 py-1 text-[11px] text-muted-foreground shadow-ambient-xs"
        >
          {(
            legenda?.items.map((l) => ({ ...l, arti: undefined })) ??
            URUTAN_STATUS.filter(
              (s) =>
                s !== "tanpa_data" || markers?.some((m) => m.status === s),
            ).map((s) => metaStatus[s])
          ).map((l) => (
            <li
              key={l.label}
              title={l.arti}
              className={cn(
                "inline-flex items-center gap-1",
                l.arti && "cursor-help",
              )}
            >
              <span
                aria-hidden
                className="size-2 rounded-full"
                style={{ backgroundColor: l.warna }}
              />
              {l.label}
            </li>
          ))}
        </ul>
        {jenisGaris.length > 0 && (
          <ul
            aria-label="Legenda garis rute"
            className="pointer-events-auto flex flex-wrap gap-x-2.5 gap-y-1 rounded-md border border-border bg-card/95 px-2 py-1 text-[11px] text-muted-foreground shadow-ambient-xs"
          >
            {jenisGaris.map((j) => (
              <li key={j} className="inline-flex items-center gap-1.5">
                <svg aria-hidden width="22" height="6" viewBox="0 0 22 6">
                  <line
                    x1="2"
                    y1="3"
                    x2="20"
                    y2="3"
                    stroke={GAYA_GARIS[j].warna}
                    strokeWidth="3"
                    strokeLinecap="round"
                    strokeDasharray={
                      GAYA_GARIS[j].putus && (j === "laut" ? "0.5 5" : "4 5")
                    }
                  />
                </svg>
                {GAYA_GARIS[j].label}
              </li>
            ))}
          </ul>
        )}
        {(jumlahPasar > 0 ||
          jumlahCold > 0 ||
          jumlahPertanian > 0 ||
          jumlahPerkampungan > 0) && (
          <div
            className="pointer-events-auto flex flex-wrap gap-1"
            role="group"
            aria-label="Lapisan peta"
          >
            {jumlahPasar > 0 && (
              <TombolLapisan
                aktif={tampilPasar}
                onClick={() => setTampilPasar((v) => !v)}
                kelasPin="garda-pin-pasar"
              >
                Pasar <span className="num">{jumlahPasar}</span>
              </TombolLapisan>
            )}
            {jumlahCold > 0 && (
              <TombolLapisan
                aktif={tampilCold}
                onClick={() => setTampilCold((v) => !v)}
                kelasPin="garda-pin-cold"
              >
                Cold storage <span className="num">{jumlahCold}</span>
              </TombolLapisan>
            )}
            {jumlahPertanian > 0 && (
              <TombolLapisan
                aktif={tampilPertanian}
                onClick={() => setTampilPertanian((v) => !v)}
                kelasPin="garda-pin-pertanian"
              >
                Pertanian <span className="num">{jumlahPertanian}</span>
              </TombolLapisan>
            )}
            {jumlahPerkampungan > 0 && (
              <TombolLapisan
                aktif={tampilPerkampungan}
                onClick={() => setTampilPerkampungan((v) => !v)}
                kelasPin="garda-pin-perkampungan"
              >
                Perkampungan <span className="num">{jumlahPerkampungan}</span>
              </TombolLapisan>
            )}
          </div>
        )}
      </div>

      {/* Jalur keyboard dan pembaca layar ke tiap wilayah; muncul saat mendapat fokus. */}
      {markers && (
        <ul aria-label="Daftar wilayah di peta">
          {markers.map((m) => (
            <li key={m.kode}>
              <button
                type="button"
                aria-label={m.tampilan?.aria ?? `${m.nama}: ${m.komoditas}`}
                aria-pressed={m.kode === selected}
                onClick={() => onSelect?.(m.kode)}
                className="sr-only focus:not-sr-only focus:absolute focus:bottom-8 focus:left-2 focus:z-20 focus:rounded-md focus:border focus:border-border focus:bg-card focus:px-2.5 focus:py-1.5 focus:text-xs focus:font-medium focus:shadow-ambient"
              >
                {m.nama} ·{" "}
                {m.tampilan?.label ?? metaStatus[m.status]?.label ?? m.status} ·{" "}
                {m.tampilan?.nilai ?? teksDeltaWilayah(m)}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function TombolLapisan({
  aktif,
  onClick,
  kelasPin,
  children,
}: {
  aktif: boolean;
  onClick: () => void;
  kelasPin: string;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      aria-pressed={aktif}
      onClick={onClick}
      className={cn(
        "inline-flex h-6 items-center gap-1.5 rounded-md border border-border bg-card/95 px-2 text-[11px] font-medium shadow-ambient-xs transition-colors hover:bg-secondary",
        aktif ? "text-foreground" : "text-muted-foreground opacity-70",
      )}
    >
      <span
        aria-hidden
        className={cn(kelasPin, "scale-75", !aktif && "grayscale")}
      />
      {children}
    </button>
  );
}
