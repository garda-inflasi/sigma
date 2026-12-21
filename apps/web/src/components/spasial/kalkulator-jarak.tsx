"use client";

import {
  ArrowRightLeft,
  Car,
  CheckCircle2,
  ChevronDown,
  Navigation,
  Plus,
  RotateCcw,
  Route,
  ShieldAlert,
  Truck,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { StatusBadge } from "@/components/garda/status-badge";
import { FormBff } from "@/components/form/form-bff";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type {
  JarakSpasialResult,
  JenisGangguanJalan,
  TingkatGangguanJalan,
} from "@/lib/api/spasial-jarak";
import {
  haversineKm,
  type MarkerWilayah,
  type TitikPeta,
} from "@/lib/peta/aceh";
import {
  formatDurasi,
  formatKm,
  formatSelisih,
  garisLurus,
  garisPerjalanan,
  type GarisUkurPeta,
} from "@/lib/peta/garis-rute";
import {
  useCreateGangguanJalan,
  useGangguanJalan,
  useJarakSpasial,
  useUpdateGangguanJalan,
} from "@/lib/query/hooks";
import { useCan } from "@/lib/auth/session-context";
import { cn } from "@/lib/utils";
import {
  CatatanPerkiraan,
  PeringatanJalan,
  RincianPerjalanan,
} from "./rincian-perjalanan";

type JenisTitik = TitikPeta["jenis"] | "wilayah";

interface PilihanTitik {
  id: string;
  jenis: JenisTitik;
  nama: string;
  lat: number;
  lng: number;
}

const JENIS_LABEL: Record<JenisTitik, string> = {
  wilayah: "Pusat kabupaten/kota",
  pertanian: "Sentra Pertanian",
  perkampungan: "Perkampungan",
  pasar: "Pasar",
  "cold-storage": "Cold Storage",
};

const JENIS_GANGGUAN_LABEL: Record<JenisGangguanJalan, string> = {
  LONGSOR: "Tanah Longsor",
  BANJIR: "Banjir / Genangan",
  JEMBATAN_PUTUS: "Jembatan Putus",
  JALAN_RUSAK: "Jalan Rusak Berat",
  PENUTUPAN: "Penutupan Jalan",
};

/** Titik terpilih tetap ada di daftar walau jenisnya biasanya hanya di sisi lain (setelah tukar arah). */
const dengan = (daftar: PilihanTitik[], terpilih?: PilihanTitik) =>
  terpilih && !daftar.includes(terpilih) ? [...daftar, terpilih] : daftar;

function labelSumber(h: JarakSpasialResult): string {
  switch (h.sumber_rute) {
    case "VALHALLA_OSM":
    case "OSRM_OSM":
      return h.moda === "MULTIMODA"
        ? "Jalan OpenStreetMap dan kapal"
        : "Jaringan jalan OpenStreetMap";
    case "SIMULASI_JARINGAN_JALAN":
      return "Simulasi jaringan jalan";
    default:
      return "Perkiraan garis lurus";
  }
}

/**
 * Pilihan titik dikelompokkan per jenis supaya daftar panjang tetap mudah dibaca. Fungsi biasa, bukan komponen:
 * `Select` membaca label dan teks pencarian langsung dari elemen anaknya.
 */
function kelompokTitik(titik: PilihanTitik[]) {
  return (Object.keys(JENIS_LABEL) as JenisTitik[]).map((jenis) => {
    const isi = titik.filter((t) => t.jenis === jenis);
    return isi.length === 0 ? null : (
      <SelectGroup key={jenis}>
        <SelectLabel className="text-[11px]">{JENIS_LABEL[jenis]}</SelectLabel>
        {isi.map((t) => (
          <SelectItem key={t.id} value={t.id} className="text-xs">
            {t.nama}
          </SelectItem>
        ))}
      </SelectGroup>
    );
  });
}

function toneFoodLoss(risiko: "RENDAH" | "SEDANG" | "TINGGI") {
  if (risiko === "TINGGI") return "defisit" as const;
  if (risiko === "SEDANG") return "waspada" as const;
  return "normal" as const;
}

/**
 * Rute truk antara dua titik: jalan sebenarnya, pengalihan saat jalan tertutup, dan kapal penyeberangan untuk
 * titik di pulau berbeda. Tanpa mesin rute hanya ada perkiraan garis lurus, dan itu dinyatakan di panel.
 */
export function KalkulatorJarakPanel({
  titikLain,
  wilayah,
  onChangeGaris,
  ruteTerpilihIdx = 0,
  onSelectRute,
}: {
  titikLain: TitikPeta[];
  wilayah?: MarkerWilayah[];
  onChangeGaris: (g: GarisUkurPeta | null) => void;
  ruteTerpilihIdx?: number;
  onSelectRute?: (idx: number) => void;
}) {
  const [asalId, setAsalId] = useState<string>("");
  const [tujuanId, setTujuanId] = useState<string>("");
  const [profil, setProfil] = useState<"truck" | "auto">("truck");
  const [tampilGangguan, setTampilGangguan] = useState(false);
  const [tampilFormGangguan, setTampilFormGangguan] = useState(false);

  const [judulBaru, setJudulBaru] = useState("");
  const [jenisBaru, setJenisBaru] = useState<JenisGangguanJalan>("LONGSOR");
  const [tingkatBaru, setTingkatBaru] =
    useState<TingkatGangguanJalan>("TUTUP_TOTAL");
  const [ruasBaru, setRuasBaru] = useState("");
  const [latBaru, setLatBaru] = useState("");
  const [lngBaru, setLngBaru] = useState("");
  const [radiusBaru, setRadiusBaru] = useState("450");

  const bisaKelolaLogistik = useCan("logistik.kelola");
  const { data: gangguanAktif = [] } = useGangguanJalan(true);
  const buatGangguan = useCreateGangguanJalan();
  const ubahGangguan = useUpdateGangguanJalan();

  const daftarTitik = useMemo<PilihanTitik[]>(
    () => [
      ...(wilayah ?? []).map((w) => ({
        id: `wilayah-${w.kode}`,
        jenis: "wilayah" as const,
        nama: w.nama,
        lat: w.lat,
        lng: w.lng,
      })),
      ...titikLain,
    ],
    [wilayah, titikLain],
  );
  const daftarTujuan = useMemo(
    () =>
      daftarTitik.filter(
        (t) => t.jenis !== "pertanian" && t.jenis !== "perkampungan",
      ),
    [daftarTitik],
  );
  const daftarAsal = useMemo(
    () => daftarTitik.filter((t) => t.jenis !== "cold-storage"),
    [daftarTitik],
  );

  // Tukar arah boleh menempatkan titik mana pun di kedua sisi, jadi keduanya dicari di daftar penuh.
  const asal = useMemo(
    () => daftarTitik.find((t) => t.id === asalId),
    [daftarTitik, asalId],
  );
  const tujuan = useMemo(
    () => daftarTitik.find((t) => t.id === tujuanId),
    [daftarTitik, tujuanId],
  );

  const queryParams = useMemo(() => {
    if (!asal) return null;
    return {
      asalLat: asal.lat,
      asalLng: asal.lng,
      tujuanLat: tujuan?.lat,
      tujuanLng: tujuan?.lng,
      faktorJalan: 1.3,
      profil,
    };
  }, [asal, tujuan, profil]);

  const jarak = useJarakSpasial(queryParams, Boolean(asal));
  // Selama pasangan baru dihitung, `data` masih milik pasangan sebelumnya dan tidak boleh digambar.
  const hasilApi = jarak.isPlaceholderData ? undefined : jarak.data;
  const memuatRute = jarak.isFetching;
  const galatRute =
    jarak.isError && !hasilApi
      ? jarak.error instanceof Error
        ? jarak.error.message
        : "Coba lagi."
      : undefined;

  const daftarRute = hasilApi?.rute ?? [];
  const idxAman =
    ruteTerpilihIdx >= 0 && ruteTerpilihIdx < daftarRute.length
      ? ruteTerpilihIdx
      : 0;
  const ruteDipilih = daftarRute[idxAman];
  const lurusKm =
    asal && tujuan
      ? Math.round(
          haversineKm(asal.lat, asal.lng, tujuan.lat, tujuan.lng) * 10,
        ) / 10
      : null;

  useEffect(() => {
    onSelectRute?.(0);
  }, [asalId, tujuanId, profil, onSelectRute]);

  const garis = useMemo<GarisUkurPeta | null>(() => {
    if (!asal || !tujuan) return null;
    if (hasilApi) {
      const g = garisPerjalanan(hasilApi, idxAman);
      if (g.garis.length > 0) return g;
    }
    const km = formatKm(lurusKm ?? 0);
    return garisLurus(
      asal,
      tujuan,
      hasilApi
        ? `Tidak ada rute · garis lurus ${km}`
        : galatRute !== undefined
          ? `Rute gagal dihitung · garis lurus ${km}`
          : `Menghitung rute · garis lurus ${km}`,
    );
  }, [asal, tujuan, hasilApi, idxAman, lurusKm, galatRute]);

  useEffect(() => {
    onChangeGaris(garis);
  }, [garis, onChangeGaris]);

  const pilihFasilitasDariSaran = (lat: number, lng: number, nama: string) => {
    const cocok = daftarTujuan.find(
      (t) =>
        Math.abs(t.lat - lat) < 0.0005 &&
        Math.abs(t.lng - lng) < 0.0005 &&
        t.nama === nama,
    );
    if (cocok) {
      setTujuanId(cocok.id);
    }
  };

  const isiKoordinatTengah = () => {
    if (ruteDipilih?.geometry?.coordinates?.length) {
      const coords = ruteDipilih.geometry.coordinates;
      const mid = coords[Math.floor(coords.length / 2)];
      setLngBaru(mid[0].toFixed(4));
      setLatBaru(mid[1].toFixed(4));
      return;
    }
    if (asal && tujuan) {
      setLatBaru(((asal.lat + tujuan.lat) / 2).toFixed(4));
      setLngBaru(((asal.lng + tujuan.lng) / 2).toFixed(4));
      return;
    }
    if (asal) {
      setLatBaru(asal.lat.toFixed(4));
      setLngBaru(asal.lng.toFixed(4));
    }
  };

  return (
    <div className="max-h-[44vh] shrink-0 overflow-y-auto border-t border-border bg-card/90 px-3 py-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <div className="flex items-center gap-1.5 font-medium text-foreground">
            <Navigation className="size-3.5 text-primary" />
            <span>Rute truk ke pasar &amp; cold storage</span>
          </div>
          {hasilApi && tujuan && (
            <Badge
              variant="outline"
              className="h-5 gap-1 px-1.5 text-[10px] font-medium"
            >
              <Route className="size-2.5" />
              {labelSumber(hasilApi)}
            </Badge>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <div className="inline-flex rounded-md border border-border bg-background p-0.5">
            <button
              type="button"
              aria-pressed={profil === "truck"}
              onClick={() => setProfil("truck")}
              className={cn(
                "inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium transition-colors",
                profil === "truck"
                  ? "bg-primary text-primary-foreground"
                  : "text-muted-foreground hover:text-foreground",
              )}
              title="Rute angkutan barang / truk logistik"
            >
              <Truck className="size-3" />
              Truk
            </button>
            <button
              type="button"
              aria-pressed={profil === "auto"}
              onClick={() => setProfil("auto")}
              className={cn(
                "inline-flex items-center gap-1 rounded px-2 py-0.5 text-[11px] font-medium transition-colors",
                profil === "auto"
                  ? "bg-primary text-primary-foreground"
                  : "text-muted-foreground hover:text-foreground",
              )}
              title="Rute mobil bak / kendaraan umum"
            >
              <Car className="size-3" />
              Mobil Bak
            </button>
          </div>

          <Button
            type="button"
            variant={gangguanAktif.length > 0 ? "outline" : "ghost"}
            size="sm"
            className={cn(
              "h-6 gap-1 px-2 text-[11px]",
              gangguanAktif.length > 0 &&
                "border-destructive/40 text-destructive hover:bg-destructive/10",
            )}
            aria-expanded={tampilGangguan}
            onClick={() => setTampilGangguan((v) => !v)}
          >
            <ShieldAlert className="size-3" />
            Gangguan ({gangguanAktif.length})
            <ChevronDown
              className={cn(
                "size-3 transition-transform",
                tampilGangguan && "rotate-180",
              )}
            />
          </Button>

          {(asalId || tujuanId) && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-6 gap-1 px-2 text-[11px] text-muted-foreground"
              onClick={() => {
                setAsalId("");
                setTujuanId("");
                onChangeGaris(null);
              }}
            >
              <RotateCcw className="size-3" /> Reset
            </Button>
          )}
        </div>
      </div>

      <div className="mt-2 grid gap-2 sm:grid-cols-[1fr_auto_1fr]">
        <Select value={asalId} onValueChange={setAsalId}>
          <SelectTrigger aria-label="Titik asal" className="h-8 text-xs">
            <SelectValue placeholder="Pilih asal..." />
          </SelectTrigger>
          <SelectContent className="z-[1000] max-h-60">
            {kelompokTitik(dengan(daftarAsal, asal))}
          </SelectContent>
        </Select>

        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label="Tukar titik asal dan tujuan"
          className="h-8 px-2"
          disabled={!asalId && !tujuanId}
          onClick={() => {
            const a = asalId;
            setAsalId(tujuanId);
            setTujuanId(a);
          }}
        >
          <ArrowRightLeft className="size-3.5" />
        </Button>

        <Select value={tujuanId} onValueChange={setTujuanId}>
          <SelectTrigger aria-label="Titik tujuan" className="h-8 text-xs">
            <SelectValue placeholder="Pilih tujuan..." />
          </SelectTrigger>
          <SelectContent className="z-[1000] max-h-60">
            {kelompokTitik(dengan(daftarTujuan, tujuan))}
          </SelectContent>
        </Select>
      </div>

      {asal && tujuan && !hasilApi && (
        <div className="mt-2.5 flex flex-wrap items-center gap-2 rounded-md border border-border bg-secondary/60 px-2.5 py-1.5">
          {galatRute === undefined ? (
            <p role="status" className="text-muted-foreground">
              Menghitung rute… garis lurus{" "}
              <strong className="num">{formatKm(lurusKm ?? 0)}</strong>
            </p>
          ) : (
            <>
              <p role="alert" className="text-destructive">
                Rute gagal dihitung: {galatRute}
              </p>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-6 px-2 text-[11px]"
                onClick={() => void jarak.refetch()}
              >
                Coba lagi
              </Button>
            </>
          )}
        </div>
      )}

      {/* Ringkasan rute terpilih */}
      {asal && tujuan && hasilApi && (
        <div className="mt-2.5 space-y-2">
          <PeringatanJalan hasil={hasilApi} />
          <CatatanPerkiraan hasil={hasilApi} />

          {ruteDipilih && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-primary/25 bg-primary/5 px-2.5 py-1.5">
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
                <span>
                  {hasilApi.moda === "MULTIMODA" ? "Jarak darat dan laut" : "Jarak jalan"}:{" "}
                  <strong className="num text-foreground">
                    {formatKm(ruteDipilih.jarak_km)}
                  </strong>
                </span>
                <span>
                  Waktu tempuh:{" "}
                  <strong className="num text-foreground">
                    ~{formatDurasi(ruteDipilih.durasi_menit)}
                  </strong>
                </span>
                {typeof hasilApi.jarak_lurus_km === "number" && (
                  <span className="text-muted-foreground">
                    Garis lurus:{" "}
                    <strong className="num">
                      {formatKm(hasilApi.jarak_lurus_km)}
                    </strong>
                  </span>
                )}
                {memuatRute && (
                  <span className="text-[11px] text-muted-foreground">
                    Memperbarui…
                  </span>
                )}
              </div>
              <StatusBadge tone={toneFoodLoss(ruteDipilih.risiko_food_loss)}>
                Risiko food loss: {ruteDipilih.risiko_food_loss}
              </StatusBadge>
            </div>
          )}

          <RincianPerjalanan
            hasil={hasilApi}
            namaAsal={asal.nama}
            namaTujuan={tujuan.nama}
          />

          {/* Kartu pilihan Jalur Utama / Pengalihan / Alternatif */}
          {hasilApi.moda !== "MULTIMODA" && daftarRute.length > 0 && (
            <div className="grid gap-1.5 sm:grid-cols-2 lg:grid-cols-3">
              {daftarRute.map((opt, idx) => {
                const aktif = idx === idxAman;
                const adalahPengalihan = opt.tipe === "Jalur Pengalihan";
                return (
                  <button
                    key={`${opt.tipe}-${idx}`}
                    type="button"
                    aria-pressed={aktif}
                    onClick={() => onSelectRute?.(idx)}
                    className={cn(
                      "flex flex-col items-start gap-1 rounded-md border px-2.5 py-1.5 text-left transition-colors",
                      aktif
                        ? adalahPengalihan
                          ? "border-emerald-600/60 bg-emerald-500/10"
                          : "border-primary bg-primary/10"
                        : "border-border bg-background/80 hover:bg-muted/60",
                    )}
                  >
                    <div className="flex w-full items-center justify-between gap-1.5">
                      <span
                        className={cn(
                          "text-[11px] font-semibold",
                          adalahPengalihan
                            ? "text-emerald-700 dark:text-emerald-400"
                            : aktif
                              ? "text-primary"
                              : "text-foreground",
                        )}
                      >
                        {opt.tipe}
                      </span>
                      <span className="num text-[11px] font-medium text-foreground">
                        {formatKm(opt.jarak_km)} · {formatDurasi(opt.durasi_menit)}
                      </span>
                    </div>
                    <span className="line-clamp-1 text-[10.5px] text-muted-foreground">
                      {opt.ringkasan_jalan}
                    </span>
                    {opt.terdampak_gangguan ? (
                      <span className="text-[10px] text-amber-700 dark:text-amber-400">
                        {opt.alasan ?? "Melintasi titik gangguan"}
                      </span>
                    ) : opt.selisih_km !== undefined ? (
                      <span className="num text-[10px] text-muted-foreground">
                        {formatSelisih(opt.selisih_km, opt.selisih_menit ?? 0)}{" "}
                        dari jalur utama
                      </span>
                    ) : null}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      )}

      {/* Rekomendasi fasilitas terdekat (berbasis matriks waktu tempuh jalan) */}
      {asal &&
        !tujuan &&
        ((hasilApi?.pasar_terdekat?.length ?? 0) > 0 ||
          (hasilApi?.cold_storage_terdekat?.length ?? 0) > 0) && (
          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            <span className="text-[11px] text-muted-foreground">
              Fasilitas terdekat:
            </span>
            {[
              ...(hasilApi?.pasar_terdekat ?? []).slice(0, 2),
              ...(hasilApi?.cold_storage_terdekat ?? []).slice(0, 2),
            ].map((f) => {
              const mnt = f.estimasi_menit_tempuh ?? f.menit_tempuh ?? 0;
              return (
                <button
                  key={`${f.jenis ?? "F"}-${f.kode}`}
                  type="button"
                  onClick={() =>
                    pilihFasilitasDariSaran(f.lat, f.lng, f.nama)
                  }
                  className="inline-flex items-center gap-1 rounded-md border border-border bg-background px-2 py-0.5 text-[11px] hover:border-primary hover:bg-primary/5"
                >
                  <span className="font-medium text-foreground">{f.nama}</span>
                  <span className="num text-muted-foreground">
                    {formatKm(f.jarak_jalan_km)} · {formatDurasi(mnt)}
                  </span>
                </button>
              );
            })}
          </div>
        )}

      {/* Drawer gangguan & penutupan jalan */}
      {tampilGangguan && (
        <div className="mt-2.5 space-y-2 rounded-md border border-border bg-background/70 p-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="text-[11px] font-semibold text-foreground">
              Daftar Gangguan &amp; Bencana Jalan Aktif
            </p>
            {bisaKelolaLogistik && (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-6 gap-1 px-2 text-[11px]"
                onClick={() => {
                  if (!tampilFormGangguan) {
                    isiKoordinatTengah();
                  }
                  setTampilFormGangguan((v) => !v);
                }}
              >
                <Plus className="size-3" />
                {tampilFormGangguan ? "Tutup Form" : "Laporkan Gangguan"}
              </Button>
            )}
          </div>

          {gangguanAktif.length === 0 ? (
            <p className="text-[11px] text-muted-foreground">
              Belum ada laporan gangguan jalan yang aktif.
            </p>
          ) : (
            <div className="space-y-1.5">
              {gangguanAktif.map((g) => (
                <div
                  key={g.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border border-border/80 bg-card px-2 py-1.5"
                >
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge
                        variant={
                          g.tingkat === "TUTUP_TOTAL"
                            ? "destructive"
                            : "secondary"
                        }
                        className="h-4 px-1.5 text-[10px]"
                      >
                        {g.tingkat === "TUTUP_TOTAL"
                          ? "Tutup Total"
                          : "Terhambat"}
                      </Badge>
                      <span className="font-medium text-foreground">
                        {g.judul}
                      </span>
                    </div>
                    <p className="text-[10.5px] text-muted-foreground">
                      {JENIS_GANGGUAN_LABEL[g.jenis]} · Radius {g.radius_m} m
                      {g.ruas_jalan ? ` · ${g.ruas_jalan}` : ""}
                    </p>
                  </div>
                  {bisaKelolaLogistik && (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="h-6 gap-1 px-2 text-[11px] text-emerald-700 hover:bg-emerald-500/10"
                      disabled={ubahGangguan.isPending}
                      onClick={() =>
                        ubahGangguan.mutate({
                          id: g.id,
                          payload: { aktif: false },
                        })
                      }
                    >
                      <CheckCircle2 className="size-3" /> Selesai
                    </Button>
                  )}
                </div>
              ))}
            </div>
          )}

          {bisaKelolaLogistik && tampilFormGangguan && (
            <FormBff
              className="grid gap-2 border-t border-border pt-2 sm:grid-cols-2 lg:grid-cols-3"
              sibuk={buatGangguan.isPending}
              onKirim={() => {
                const latNum = Number(latBaru);
                const lngNum = Number(lngBaru);
                const radNum = Number(radiusBaru) || 450;
                if (
                  !judulBaru.trim() ||
                  Number.isNaN(latNum) ||
                  Number.isNaN(lngNum)
                ) {
                  return;
                }
                buatGangguan.mutate(
                  {
                    judul: judulBaru.trim(),
                    jenis: jenisBaru,
                    tingkat: tingkatBaru,
                    ruas_jalan: ruasBaru.trim(),
                    lat: latNum,
                    lng: lngNum,
                    radius_m: radNum,
                  },
                  {
                    onSuccess: () => {
                      setJudulBaru("");
                      setRuasBaru("");
                      setTampilFormGangguan(false);
                    },
                  },
                );
              }}
            >
              <Input
                value={judulBaru}
                onChange={(e) => setJudulBaru(e.target.value)}
                placeholder="Judul gangguan (mis. Longsor Bireuen KM 42)"
                className="h-7 text-xs sm:col-span-2"
                required
              />
              <select
                value={jenisBaru}
                onChange={(e) =>
                  setJenisBaru(e.target.value as JenisGangguanJalan)
                }
                className="h-7 rounded-md border border-input bg-background px-2 text-xs"
              >
                <option value="LONGSOR">Tanah Longsor</option>
                <option value="BANJIR">Banjir / Genangan</option>
                <option value="JEMBATAN_PUTUS">Jembatan Putus</option>
                <option value="JALAN_RUSAK">Jalan Rusak Berat</option>
                <option value="PENUTUPAN">Penutupan Jalan</option>
              </select>
              <select
                value={tingkatBaru}
                onChange={(e) =>
                  setTingkatBaru(e.target.value as TingkatGangguanJalan)
                }
                className="h-7 rounded-md border border-input bg-background px-2 text-xs"
              >
                <option value="TUTUP_TOTAL">Tutup Total (Alihkan Rute)</option>
                <option value="TERHAMBAT">Terhambat (Peringatan)</option>
              </select>
              <Input
                value={ruasBaru}
                onChange={(e) => setRuasBaru(e.target.value)}
                placeholder="Ruas jalan terdampak"
                className="h-7 text-xs"
              />
              <div className="flex gap-1.5">
                <Input
                  value={latBaru}
                  onChange={(e) => setLatBaru(e.target.value)}
                  placeholder="Lat (4.918)"
                  className="h-7 text-xs"
                  required
                />
                <Input
                  value={lngBaru}
                  onChange={(e) => setLngBaru(e.target.value)}
                  placeholder="Lng (96.762)"
                  className="h-7 text-xs"
                  required
                />
              </div>
              <div className="flex items-center gap-1.5 sm:col-span-2 lg:col-span-3">
                <Input
                  value={radiusBaru}
                  onChange={(e) => setRadiusBaru(e.target.value)}
                  placeholder="Radius meter (450)"
                  className="h-7 w-28 text-xs"
                />
                <Button
                  type="submit"
                  size="sm"
                  className="h-7 px-3 text-xs"
                  disabled={buatGangguan.isPending}
                >
                  {buatGangguan.isPending
                    ? "Menyimpan..."
                    : "Simpan & Hitung Ulang Rute"}
                </Button>
              </div>
            </FormBff>
          )}
        </div>
      )}
    </div>
  );
}
