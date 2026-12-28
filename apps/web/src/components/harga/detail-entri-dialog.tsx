"use client";

import { motion } from "motion/react";
import dynamic from "next/dynamic";
import { Check, ExternalLink, MapPin, MapPinOff, TriangleAlert, X } from "lucide-react";
import type { ReactNode } from "react";
import {
  ActivityTimeline,
  ChecklistProgress,
  MetaGrid,
  MetaItem,
  type TimelineEntry,
} from "@/components/garda/inspector";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Shimmer } from "@/components/garda/shimmer";
import { STATUS_ENTRI, StatusBadge } from "@/components/garda/status-badge";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { MODE_MOCK } from "@/lib/api/client";
import type { EntriHarga, StatusEntri } from "@/lib/data/types";
import { toneClass } from "@/lib/design/tokens";
import { formatPersen, formatRupiah, formatTanggal } from "@/lib/format";
import { fadeUp, stagger } from "@/lib/motion/presets";
import { useDetailHarga, useRiwayatStatus } from "@/lib/query/hooks";
import { cn } from "@/lib/utils";
import { FotoBuktiBesar } from "./foto-bukti";
import { LineageEntri } from "./lineage-entri";

const PetaLokasi = dynamic(() => import("./peta-lokasi-leaflet"), {
  ssr: false,
  loading: () => <Shimmer className="size-full rounded-none" />,
});

const ALUR: StatusEntri[] = ["DRAF", "DIAJUKAN", "DIVALIDASI", "DIPUBLIKASI"];
/** Entri KONFLIK sudah dicatat, tetapi belum diajukan: petugasnya masih harus mengecek harganya. */
const posisiAlur = (s: StatusEntri) => (s === "KONFLIK" ? 0 : ALUR.indexOf(s));
/** Arti deviasi satu entri dalam kalimat, memakai ambang warna yang sama dengan tabel. */
function artiDeviasi(pct: number) {
  const a = Math.abs(pct);
  if (a === 0) return "Sama dengan median 7 hari pasar ini.";
  const posisi = `${formatPersen(a)} ${pct > 0 ? "di atas" : "di bawah"} median 7 hari pasar ini`;
  if (a > 25) return `${posisi}. Periksa lebih dulu sebelum divalidasi.`;
  if (a > 10) return `${posisi}. Perlu dicermati.`;
  return `${posisi}. Selisihnya kecil.`;
}

/** Timeline alur entri: draf → diajukan → divalidasi → dipublikasi (atau ditolak). */
function AlurEntri({ e }: { e: EntriHarga }) {
  const ditolak = e.status === "DITOLAK";
  const idx = ditolak ? 1 : posisiAlur(e.status);
  const label: Record<StatusEntri, string> = {
    DRAF: "Dicatat agen",
    DIAJUKAN: "Diajukan & cek otomatis",
    DIVALIDASI: "Divalidasi koordinator",
    DIPUBLIKASI: "Dipublikasi ke gold layer",
    DITOLAK: "Ditolak",
    KONFLIK: "Perlu dicek petugas",
  };
  return (
    <motion.ol
      variants={stagger(0.08)}
      initial="hidden"
      animate="show"
      className="relative space-y-4 pl-7"
    >
      <span className="absolute top-2 bottom-2 left-[9px] w-0.5 bg-border" />
      {[...ALUR, ...(ditolak ? (["DITOLAK"] as StatusEntri[]) : [])].map(
        (s, i) => {
          const done = ditolak ? i <= 1 || s === "DITOLAK" : i <= idx;
          const tone = s === "DITOLAK" ? "defisit" : done ? "data" : "netral";
          return (
            <motion.li key={s} variants={fadeUp} className="relative">
              <span
                className={cn(
                  "absolute top-0.5 -left-7 grid size-5 place-items-center rounded-full text-white",
                  done ? toneClass[tone].bg : "bg-navy-300",
                )}
              >
                {s === "DITOLAK" ? (
                  <X className="size-3" />
                ) : done ? (
                  <Check className="size-3" />
                ) : null}
              </span>
              <p
                className={cn(
                  "text-[13px]",
                  done ? "font-medium" : "text-muted-foreground",
                )}
              >
                {label[s]}
              </p>
              {done && s === "DRAF" && (
                <p className="text-xs text-muted-foreground">
                  {e.petugasNama},{" "}
                  <span className="num">
                    {formatTanggal(e.dicatatPada, "d MMM HH.mm")}
                  </span>
                </p>
              )}
              {done && s === "DIAJUKAN" && (
                <p className="text-xs text-muted-foreground">
                  Rentang wajar, outlier, geofence, duplikasi
                </p>
              )}
            </motion.li>
          );
        },
      )}
    </motion.ol>
  );
}

/** Bendera validasi otomatis, catatan petugas, dan harga pembanding dari server. */
function BuktiOtomatis({ id }: { id: string }) {
  const { data, isLoading, isError, error } = useDetailHarga(id);
  if (isLoading)
    return (
      <div role="status" aria-label="Memuat cek otomatis">
        <Shimmer className="h-10 w-full" />
      </div>
    );
  if (isError)
    return <PanelGalat judul="Cek otomatis gagal dimuat." error={error} />;
  if (!data) return null;
  return (
    <div className="space-y-3">
      {data.bendera.length > 0 ? (
        <ul className="space-y-1.5">
          {data.bendera.map((b) => (
            <li
              key={b.kode}
              className="flex items-start gap-2 rounded-md bg-waspada-soft px-3 py-2 text-[13px] text-waspada-ink"
            >
              <TriangleAlert className="mt-0.5 size-4 shrink-0" />
              {b.label}
            </li>
          ))}
        </ul>
      ) : (
        <p className="rounded-md bg-normal-soft px-3 py-2 text-[13px] text-normal-ink">
          Lolos semua cek otomatis.
        </p>
      )}
      {data.catatan && (
        <p className="rounded-md bg-muted p-3 text-[13px] whitespace-pre-line">
          <span className="font-medium">Catatan petugas:</span> {data.catatan}
        </p>
      )}
      {data.median ? (
        <p className="text-xs text-muted-foreground">
          Pembanding <span className="num">{formatRupiah(data.median)}</span>
        </p>
      ) : null}
    </div>
  );
}

/** Linimasa perpindahan status dari server: siapa, kapan, dan alasannya. */
function RiwayatEntri({ id }: { id: string }) {
  const { data, isLoading, isError, error } = useRiwayatStatus(id);
  if (isLoading)
    return (
      <div role="status" aria-label="Memuat riwayat" className="space-y-3">
        <Shimmer className="h-10 w-full" />
        <Shimmer className="h-10 w-full" />
      </div>
    );
  if (isError)
    return <PanelGalat judul="Riwayat status gagal dimuat." error={error} />;
  const entries: TimelineEntry[] = (data ?? []).map((h, i) => ({
    id: `${h.ke}-${h.waktu}-${i}`,
    title: STATUS_ENTRI[h.ke].label,
    meta: `${h.olehNama ?? "Sistem"}, ${formatTanggal(h.waktu, "d MMM HH.mm")}`,
    note: h.alasan ?? undefined,
    tone: h.ke === "DITOLAK" ? "defisit" : "data",
  }));
  return (
    <ActivityTimeline entries={entries} empty="Belum ada riwayat status." />
  );
}

/** Peta lokasi petugas terhadap pasar dan geofence-nya, beserta koordinat dan jaraknya. */
function LokasiEntri({ entri }: { entri: EntriHarga }) {
  const { data, isLoading, isError, error } = useDetailHarga(entri.id);
  const petugas =
    data?.lat !== undefined && data.lng !== undefined
      ? { lat: data.lat, lng: data.lng }
      : undefined;
  return (
    <div className="space-y-2.5">
      {isLoading ? (
        <div role="status" aria-label="Memuat lokasi">
          <Shimmer className="h-64 w-full rounded-lg" />
        </div>
      ) : isError ? (
        <PanelGalat judul="Lokasi gagal dimuat." error={error} />
      ) : petugas || data?.pasar ? (
        // `isolate`: lapisan z-index Leaflet tidak boleh naik ke atas dialog foto.
        <div
          role="region"
          aria-label="Peta lokasi pencatatan"
          className="isolate h-64 overflow-hidden rounded-lg border border-border"
        >
          <PetaLokasi
            petugas={petugas}
            pasar={data?.pasar}
            dalamGeofence={entri.dalamGeofence}
          />
        </div>
      ) : (
        <div className="grid h-64 place-items-center content-center gap-2 rounded-lg bg-muted text-[13px] text-muted-foreground">
          <MapPinOff className="size-5" strokeWidth={1.75} />
          Koordinat tidak tersedia
        </div>
      )}
      {(petugas || data?.pasar) && (
        <ul
          aria-label="Keterangan peta"
          className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground"
        >
          {petugas && (
            <li className="inline-flex items-center gap-1.5">
              <span
                className={cn(
                  "size-2.5 rounded-full",
                  entri.dalamGeofence ? "bg-[#16a34a]" : "bg-[#d97706]",
                )}
              />
              Petugas
            </li>
          )}
          {data?.pasar && (
            <li className="inline-flex items-center gap-1.5">
              <span className="size-2.5 rounded-full bg-[#0d9488]" />
              Pasar
            </li>
          )}
          {data?.pasar?.radiusMeter && (
            <li className="inline-flex items-center gap-1.5">
              <span className="size-2.5 rounded-full border border-dashed border-[#0d9488]" />
              Geofence{" "}
              <span className="num">
                {data.pasar.radiusMeter.toLocaleString("id-ID")} m
              </span>
            </li>
          )}
        </ul>
      )}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
        <span
          className={cn(
            "inline-flex items-center gap-1.5 text-[13px] font-medium",
            entri.dalamGeofence ? "text-normal-ink" : "text-waspada-ink",
          )}
        >
          {entri.dalamGeofence ? (
            <MapPin className="size-3.5" strokeWidth={1.75} />
          ) : (
            <MapPinOff className="size-3.5" strokeWidth={1.75} />
          )}
          {entri.dalamGeofence ? "Dalam geofence" : "Di luar geofence"}
        </span>
        {data?.jarakMeter ? (
          <span className="num">
            {data.jarakMeter.toLocaleString("id-ID")} m dari pasar
          </span>
        ) : null}
        {petugas ? (
          <>
            <span className="num">
              GPS {petugas.lat.toFixed(5)}, {petugas.lng.toFixed(5)}
            </span>
            <a
              className="inline-flex items-center gap-1 text-data-700 underline-offset-4 hover:underline dark:text-data-300"
              href={`https://www.openstreetmap.org/?mlat=${petugas.lat}&mlon=${petugas.lng}#map=17/${petugas.lat}/${petugas.lng}`}
              target="_blank"
              rel="noreferrer"
            >
              Buka peta <ExternalLink className="size-3" />
            </a>
          </>
        ) : data ? (
          <span>Petugas tidak mengirim koordinat GPS.</span>
        ) : null}
      </div>
    </div>
  );
}

function Bagian({
  judul,
  children,
  className,
}: {
  judul: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={cn(
        "flex min-w-0 flex-col gap-3 rounded-lg border border-border p-4",
        className,
      )}
    >
      <h3 className="text-[13px] font-semibold">{judul}</h3>
      {children}
    </section>
  );
}

/**
 * Detail satu entri harga di tengah layar. Urutannya mengikuti cara validator menilai: harga dan deviasinya, bukti
 * (foto dan lokasi) berdampingan, hasil cek, lalu riwayat dan asal data.
 */
export function DetailEntriDialog({
  entri,
  onTutup,
}: {
  entri: EntriHarga | null;
  onTutup: () => void;
}) {
  return (
    <Dialog open={!!entri} onOpenChange={(buka) => !buka && onTutup()}>
      <DialogContent
        className="overflow-hidden sm:max-w-3xl lg:max-w-5xl"
        // Fokus ke modalnya, bukan ke tombol foto yang kebetulan pertama.
        onOpenAutoFocus={(ev) => {
          ev.preventDefault();
          (ev.currentTarget as HTMLElement | null)?.focus();
        }}
      >
        {entri && <IsiDetail key={entri.id} entri={entri} />}
      </DialogContent>
    </Dialog>
  );
}

function IsiDetail({ entri }: { entri: EntriHarga }) {
  const alur = ALUR.map((st) => ({
    id: st,
    label: STATUS_ENTRI[st].label,
    done:
      entri.status === "DITOLAK"
        ? st === "DRAF" || st === "DIAJUKAN"
        : ALUR.indexOf(st) <= posisiAlur(entri.status),
  }));
  const status = STATUS_ENTRI[entri.status];
  return (
    <>
      <DialogHeader>
        <div className="flex flex-wrap items-center gap-2">
          <DialogTitle className="text-lg">{entri.komoditasNama}</DialogTitle>
          <StatusBadge tone={status.tone}>{status.label}</StatusBadge>
        </div>
        <DialogDescription>
          {entri.pasarNama}, {entri.wilayah}
        </DialogDescription>
      </DialogHeader>
      <DialogBody>
        <div className="flex shrink-0 flex-wrap items-baseline gap-x-4 gap-y-1 rounded-lg bg-secondary/60 px-4 py-3">
          <p className="num text-display-md font-semibold">
            {formatRupiah(entri.harga)}
            <span className="text-sm font-normal text-muted-foreground">
              /{entri.satuan}
            </span>
          </p>
          <p className="text-[13px] text-muted-foreground">
            {artiDeviasi(entri.deviasiPct)}
          </p>
        </div>
        {entri.alasanPenolakan && (
          <p className="shrink-0 rounded-md bg-defisit-soft p-3 text-[13px] text-defisit-ink">
            <span className="font-medium">Alasan penolakan:</span>{" "}
            {entri.alasanPenolakan}
          </p>
        )}
        <div className="grid shrink-0 gap-4 lg:grid-cols-2">
          <Bagian judul="Foto bukti">
            <FotoBuktiBesar entri={entri} />
          </Bagian>
          <Bagian judul="Lokasi pencatatan">
            <LokasiEntri entri={entri} />
          </Bagian>
          <Bagian judul="Rincian">
            <MetaGrid>
              <MetaItem label="Deviasi (median 7 hari)">
                <span className="num">
                  {formatPersen(entri.deviasiPct, { signed: true })}
                </span>
              </MetaItem>
              <MetaItem label="Petugas">{entri.petugasNama}</MetaItem>
              <MetaItem label="Dicatat">
                <span className="num">
                  {formatTanggal(entri.dicatatPada, "d MMM yyyy, HH.mm")}
                </span>
              </MetaItem>
              <MetaItem label="Kualitas / tipe">
                {entri.kualitas} · {entri.tipe}
              </MetaItem>
            </MetaGrid>
          </Bagian>
          {!MODE_MOCK && (
            <Bagian judul="Cek otomatis">
              <BuktiOtomatis id={entri.id} />
            </Bagian>
          )}
          <Bagian judul="Progres alur">
            <ChecklistProgress label="Progres alur entri" items={alur} />
          </Bagian>
          <Bagian judul="Aktivitas">
            {MODE_MOCK ? (
              <AlurEntri e={entri} />
            ) : (
              <RiwayatEntri id={entri.id} />
            )}
          </Bagian>
          <Bagian judul="Asal data" className="lg:col-span-2">
            <LineageEntri id={entri.id} />
          </Bagian>
        </div>
      </DialogBody>
    </>
  );
}
