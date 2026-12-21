"use client";

import { AlertTriangle, ExternalLink, Info, Ship, Truck } from "lucide-react";
import type {
  JarakSpasialResult,
  PenyeberanganRute,
  RincianWaktu,
  SegmenRute,
} from "@/lib/api/spasial-jarak";
import { formatAngka } from "@/lib/format";
import {
  GAYA_GARIS,
  dariJaringanJalan,
  formatDurasi,
  formatKm,
  formatSelisih,
} from "@/lib/peta/garis-rute";
import { cn } from "@/lib/utils";

const JENIS_KAPAL: Record<PenyeberanganRute["jenis_kapal"], string> = {
  RORO: "kapal ro-ro",
  KMP: "kapal motor penyeberangan",
  PERINTIS: "kapal perintis",
};

const KOLOM_ESTIMASI: Record<string, string> = {
  jarak_laut_km: "jarak laut",
  durasi_layar_menit: "lama berlayar",
  frekuensi_harian: "jadwal",
  waktu_tunggu_pelabuhan_menit: "waktu tunggu",
  waktu_bongkar_muat_menit: "bongkar muat",
};

const BAGIAN_WAKTU: { kunci: keyof RincianWaktu; label: string; warna: string }[] = [
  { kunci: "darat_asal_menit", label: "Darat ke pelabuhan", warna: GAYA_GARIS.utama.warna },
  { kunci: "tunggu_menit", label: "Tunggu di pelabuhan", warna: "#94a3b8" },
  { kunci: "layar_menit", label: "Berlayar", warna: GAYA_GARIS.laut.warna },
  { kunci: "bongkar_muat_menit", label: "Bongkar muat", warna: "#d97706" },
  { kunci: "darat_antara_menit", label: "Darat antarpelabuhan", warna: "#6366f1" },
  { kunci: "darat_tujuan_menit", label: "Darat ke tujuan", warna: "#059669" },
];

/** Peringatan jalur utama tertutup: alasan, selisih jalur pengganti, atau pernyataan bahwa penggantinya tidak ada. */
export function PeringatanJalan({ hasil }: { hasil: JarakSpasialResult }) {
  if (!hasil.jalur_utama_diblokir) return null;
  const { delta_km: km, delta_menit: menit, status_alternatif: status } = hasil;
  const judul =
    status === "TIDAK_ADA"
      ? "Jalur utama terblokir dan tidak ada jalur lain"
      : status === "GAGAL_DIHITUNG"
        ? "Jalur utama terblokir, jalur lain belum dapat dihitung"
        : "Jalur utama terblokir, rute dialihkan";
  return (
    <div
      role="status"
      className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-2.5 py-2 text-[11px] text-destructive"
    >
      <AlertTriangle aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <div className="space-y-0.5">
        <p className="font-semibold">{judul}</p>
        {hasil.alasan_dampak && (
          <p className="text-foreground/85">{hasil.alasan_dampak}.</p>
        )}
        {status !== "TIDAK_ADA" &&
          typeof km === "number" &&
          typeof menit === "number" && (
            <p className="text-foreground/85">
              Selisih dari jalur utama:{" "}
              <strong className="num">{formatSelisih(km, menit)}</strong>
            </p>
          )}
        {hasil.pesan_alternatif && (
          <p className="text-foreground/85">{hasil.pesan_alternatif}</p>
        )}
      </div>
    </div>
  );
}

/** Muncul hanya bila sebagian angka berupa perkiraan, supaya garis lurus tidak disangka jalan. */
export function CatatanPerkiraan({ hasil }: { hasil: JarakSpasialResult }) {
  if (hasil.sumber_rute === "VALHALLA_OSM" || !hasil.keterangan_sumber) return null;
  return (
    <p
      role="status"
      className="flex items-start gap-2 rounded-md border border-border bg-secondary/60 px-2.5 py-1.5 text-[11px] text-muted-foreground"
    >
      <Info aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <span>
        {hasil.keterangan_sumber}
        {!hasil.rute?.length && !hasil.rute_diblokir && hasil.pesan_alternatif
          ? ` ${hasil.pesan_alternatif}`
          : ""}
      </span>
    </p>
  );
}

/** Ruas darat dan laut beserta rincian waktu untuk perjalanan antarpulau. */
export function RincianPerjalanan({
  hasil,
  namaAsal,
  namaTujuan,
}: {
  hasil: JarakSpasialResult;
  namaAsal: string;
  namaTujuan: string;
}) {
  const segmen = hasil.segmen ?? [];
  if (hasil.moda !== "MULTIMODA" || segmen.length === 0) return null;
  const nama = (s: SegmenRute, i: number) => ({
    dari: i === 0 ? namaAsal : s.dari,
    ke: i === segmen.length - 1 ? namaTujuan : s.ke,
  });
  return (
    <div className="space-y-2 rounded-md border border-border bg-background/70 p-2.5">
      {/* Perjalanan yang buntu tidak punya waktu tempuh. */}
      {hasil.rincian_waktu && !segmen.some((s) => s.terblokir) && (
        <Waktu rincian={hasil.rincian_waktu} />
      )}
      <ol aria-label="Ruas perjalanan" className="space-y-1.5">
        {segmen.map((s, i) => {
          const { dari, ke } = nama(s, i);
          const Ikon = s.moda === "LAUT" ? Ship : Truck;
          return (
            <li key={s.urutan} className="flex items-start gap-2">
              <Ikon
                aria-hidden
                className={cn(
                  "mt-0.5 size-3.5 shrink-0",
                  s.terblokir ? "text-destructive" : "text-muted-foreground",
                )}
              />
              <div className="min-w-0 flex-1">
                <p className="text-[11px] font-medium text-foreground">
                  <span className="sr-only">
                    {s.moda === "LAUT" ? "Kapal: " : "Darat: "}
                  </span>
                  {dari} → {ke}
                  <span className="num ml-1.5 font-normal text-muted-foreground">
                    {formatKm(s.jarak_km)} · {formatDurasi(s.durasi_menit)}
                  </span>
                </p>
                <p className="text-[10.5px] text-muted-foreground">
                  {s.penyeberangan ? (
                    <InfoKapal kapal={s.penyeberangan} />
                  ) : s.terblokir ? (
                    "Ruas ini terblokir dan tidak punya jalan lain."
                  ) : !dariJaringanJalan(s.sumber) ? (
                    "Perkiraan garis lurus, bukan jalan sebenarnya."
                  ) : (
                    `${s.dialihkan ? "Dialihkan lewat " : ""}${s.ringkasan}`
                  )}
                </p>
              </div>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

function Waktu({ rincian }: { rincian: RincianWaktu }) {
  const bagian = BAGIAN_WAKTU.filter((b) => rincian[b.kunci] > 0);
  return (
    <div>
      <div aria-hidden className="flex h-2 gap-px overflow-hidden rounded-full">
        {bagian.map((b) => (
          <span
            key={b.kunci}
            style={{ flexGrow: rincian[b.kunci], backgroundColor: b.warna }}
          />
        ))}
      </div>
      <dl
        aria-label="Rincian waktu"
        className="mt-1.5 flex flex-wrap gap-x-4 gap-y-1 text-[11px]"
      >
        {bagian.map((b) => (
          <div key={b.kunci} className="flex items-center gap-1.5">
            <span
              aria-hidden
              className="size-2 rounded-full"
              style={{ backgroundColor: b.warna }}
            />
            <dt className="text-muted-foreground">{b.label}</dt>
            <dd className="num font-medium text-foreground">
              {formatDurasi(rincian[b.kunci])}
            </dd>
          </div>
        ))}
        <div className="flex items-center gap-1.5">
          <dt className="text-muted-foreground">Total</dt>
          <dd className="num font-semibold text-foreground">
            {formatDurasi(rincian.total_menit)}
          </dd>
        </div>
      </dl>
    </div>
  );
}

function InfoKapal({ kapal }: { kapal: PenyeberanganRute }) {
  const perkiraan = kapal.kolom_estimasi.map((k) => KOLOM_ESTIMASI[k] ?? k);
  const jadwal =
    kapal.frekuensi_harian >= 1
      ? `sekitar ${formatAngka(kapal.frekuensi_harian)} kali sehari`
      : `sekitar ${formatAngka(kapal.frekuensi_harian * 7)} kali seminggu`;
  return (
    <>
      {kapal.nama_kapal} ({JENIS_KAPAL[kapal.jenis_kapal] ?? kapal.jenis_kapal}
      ), berangkat {jadwal}. Menunggu jadwal kapal belum dihitung dalam total.
      {perkiraan.length > 0 && ` Angka perkiraan: ${perkiraan.join(", ")}.`}{" "}
      <a
        href={kapal.sumber}
        target="_blank"
        rel="noreferrer"
        title={kapal.keterangan}
        className="inline-flex items-center gap-0.5 underline underline-offset-2 hover:text-foreground"
      >
        Sumber data
        <ExternalLink aria-hidden className="size-2.5" />
      </a>
    </>
  );
}
