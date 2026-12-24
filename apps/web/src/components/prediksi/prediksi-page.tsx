"use client";

import type { ColumnDef } from "@tanstack/react-table";
import {
  Archive,
  ArrowRightLeft,
  ClipboardCheck,
  Cpu,
  Download,
  FlaskConical,
  Gauge,
  LineChart,
  ListOrdered,
  MapPinOff,
  RefreshCw,
  Rocket,
} from "lucide-react";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { DataTable, SelTeks } from "@/components/data-table/data-table";
import { EmptyState } from "@/components/garda/empty-state";
import {
  HalamanPas,
  IsiPas,
  PanelPas,
  RingkasanKeputusan,
  type ItemRingkas,
} from "@/components/garda/halaman-pas";
import { KomoditasIcon } from "@/components/garda/komoditas-icon";
import { PageHeader } from "@/components/garda/page-header";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Shimmer } from "@/components/garda/shimmer";
import { SpringButton } from "@/components/garda/spring-button";
import { StatusBadge } from "@/components/garda/status-badge";
import { ViewTabs } from "@/components/garda/view-tabs";
import { CountUp } from "@/components/motion/count-up";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  alasanTakBisaSegarkan,
  modelUsang,
  ringkasEvaluasi,
  ringkasSegarkan,
  teksPersen,
  teksRupiah,
  type BarisModel,
  type BarisProyeksi,
} from "@/lib/api/prediksi";
import { ApiError } from "@/lib/api/client";
import { useCan } from "@/lib/auth/session-context";
import { exportCsv } from "@/lib/csv";
import { KABUPATEN, KOMODITAS } from "@/lib/data/reference";
import {
  formatPersen,
  formatRupiah,
  formatTanggal,
} from "@/lib/format";
import { WaktuRelatif } from "@/components/waktu/waktu-relatif";
import { GLOSARIUM } from "@/lib/glosarium";
import { useSegmenHalaman, useTabHalaman } from "@/lib/hooks/use-tab-halaman";
import { TAB_HALAMAN } from "@/lib/rute/halaman";
import {
  useAksiModel,
  useEvaluasiPrediksi,
  useLatihModel,
  useModelPrediksi,
  useProyeksiRingkasan,
  useSegarkanProyeksi,
  useSimulasi,
  useStatusMl,
  useXai,
} from "@/lib/query/hooks";
import { cn } from "@/lib/utils";
import { PemilihSiklusMl } from "@/components/ml/siklus-ml";
import { namaKomoditasMl } from "@/lib/ml/label";
import { useMlAktif } from "@/lib/query/ml-hooks";
import { BannerPeringatan, labelKabupaten } from "./konteks-proyeksi";
import {
  PilihKomoditasEvaluasi,
  TabEvaluasi,
  TombolHitungUlang,
} from "./tab-evaluasi";
import { PanelPenjelasan, PanelProyeksi } from "./panel-proyeksi";
import {
  barisKomoditasMl,
  KABUPATEN_ML_BAWAAN,
  PilihWilayahMl,
  TabModelMl,
  TabProyeksiMl,
  usePrediksiMl,
  wilayahTersediaMl,
} from "./prediksi-ml";

/** Kode kabupaten/kota dari URL bila termasuk 23 kab/kota Aceh; selain itu bawaan. */
const kabupatenSah = (kode: string | null) =>
  kode && KABUPATEN.some((k) => k.kode === kode) ? kode : KABUPATEN_ML_BAWAAN;

const TAB = TAB_HALAMAN["/prediksi"];
const KOMODITAS_BAWAAN = "CBM-KRT";
const KOMODITAS_PILOT = KOMODITAS.filter((k) => k.pilot);

/** Naik di atas 5% perlu tindakan, turun di bawah 3% menguntungkan pembeli; tanpa angka tidak dinilai. */
const toneProyeksi = (pct: number | null) =>
  pct === null
    ? "netral"
    : pct > 5
      ? "defisit"
      : pct < -3
        ? "surplus"
        : "normal";

const TANPA_PROYEKSI = {
  title: "Belum ada proyeksi harga",
  description:
    "Proyeksi terbit otomatis setelah siklus ML pertama selesai, atau setelah model komoditas dilatih dan dipromosikan di tab Model.",
};

const TANPA_MODEL = {
  title: "Belum ada model",
  description:
    "Model terbit otomatis dari siklus ML saat ada harga baru, atau latih model komoditas dari harga tervalidasi dengan tombol di atas.",
};

const TEKS_TONE = {
  netral: "text-muted-foreground",
  defisit: "text-defisit-ink",
  surplus: "text-surplus-ink",
  normal: "text-normal-ink",
} as const;

function Slider({
  label,
  v,
  set,
  min,
  max,
  unit,
}: {
  label: string;
  v: number;
  set: (n: number) => void;
  min: number;
  max: number;
  unit: string;
}) {
  return (
    <label className="block">
      <span className="flex justify-between gap-2 text-[13px]">
        <span>{label}</span>
        <span className="num text-muted-foreground">
          {v}
          {unit}
        </span>
      </span>
      <input
        type="range"
        min={min}
        max={max}
        value={v}
        onChange={(e) => set(Number(e.target.value))}
        className="mt-2 w-full accent-[var(--color-data-600)]"
      />
    </label>
  );
}

/**
 * Simulasi what-if yang dihitung dan disimpan server dari proyeksi model komoditas terpilih.
 * Koefisien sensitivitas masih asumsi (belum diestimasi dari data) dan diberi label tegas.
 */
function SimulasiSkenario({
  kode,
  nama,
  kabupaten,
  className,
}: {
  kode: string;
  nama: string;
  kabupaten: string;
  className?: string;
}) {
  const [hujan, setHujan] = useState(100);
  const [pasokan, setPasokan] = useState(0);
  const [subsidi, setSubsidi] = useState(0);
  const { mutate, data: hasil, isPending, reset } = useSimulasi();
  // Hasil milik komoditas atau wilayah sebelumnya tidak boleh tampak berlaku untuk yang baru dipilih.
  useEffect(() => {
    reset();
  }, [kode, kabupaten, reset]);

  return (
    <IsiPas
      kolom="lg:grid-cols-[minmax(0,24rem)_minmax(0,1fr)]"
      className={className}
    >
      <PanelPas
        judul="Simulasi skenario"
        deskripsi={`${nama}, ${labelKabupaten(kabupaten)}, 14 hari`}
      >
        <div className="space-y-4">
          <Slider
            label="Curah hujan sentra (vs normal)"
            v={hujan}
            set={setHujan}
            min={50}
            max={250}
            unit="%"
          />
          <Slider
            label="Tambahan pasokan antardaerah"
            v={pasokan}
            set={setPasokan}
            min={0}
            max={40}
            unit="%"
          />
          <Slider
            label="Subsidi ongkos angkut"
            v={subsidi}
            set={setSubsidi}
            min={0}
            max={30}
            unit="%"
          />
          <SpringButton
            disabled={isPending}
            onClick={() =>
              mutate({
                komoditasKode: kode,
                kabupatenKode: kabupaten,
                hujanPct: hujan,
                pasokanPct: pasokan,
                subsidiPct: subsidi,
              })
            }
          >
            {isPending ? "Menghitung" : "Hitung simulasi"}
          </SpringButton>
        </div>
      </PanelPas>
      <PanelPas
        judul="Hasil simulasi"
        deskripsi="Perkiraan harga bila skenario terjadi"
      >
        {hasil ? (
          <div
            className={cn(
              "rounded-lg p-4",
              hasil.hasilPct > 5
                ? "bg-defisit-soft/70 dark:bg-defisit/15"
                : hasil.hasilPct < -3
                  ? "bg-surplus-soft/70 dark:bg-surplus/15"
                  : "bg-normal-soft/70 dark:bg-normal/15",
            )}
          >
            <p className="text-xs text-muted-foreground">
              Proyeksi perubahan harga (model{" "}
              {formatPersen(hasil.dasarPct, { signed: true })})
            </p>
            <p className="mt-1 text-3xl font-semibold">
              <CountUp
                value={hasil.hasilPct}
                onView={false}
                duration={0.5}
                format={(n) => formatPersen(n, { signed: true })}
              />
            </p>
            <p className="num mt-1 text-xs text-muted-foreground">
              Rentang {formatPersen(hasil.rentang[0], { signed: true })} s.d.{" "}
              {formatPersen(hasil.rentang[1], { signed: true })} ·{" "}
              {formatRupiah(hasil.proyeksi)}
            </p>
            <ul className="mt-3 space-y-0.5 text-xs text-muted-foreground">
              {hasil.efek.map((e) => (
                <li key={e.faktor} className="flex justify-between gap-2">
                  <span>
                    {e.faktor} ({e.sumber.toLowerCase()})
                  </span>
                  <span className="num">
                    {formatPersen(e.efekPct, { signed: true })}
                  </span>
                </li>
              ))}
            </ul>
            <p role="note" className="mt-3 text-xs text-muted-foreground">
              {hasil.catatan}
            </p>
          </div>
        ) : (
          <EmptyState
            icon={FlaskConical}
            title="Belum ada simulasi"
            description="Atur skenario di kiri, lalu tekan Hitung simulasi."
            className="py-10"
          />
        )}
      </PanelPas>
    </IsiPas>
  );
}

export function PrediksiPage() {
  const [segmen, ubahSegmen] = useSegmenHalaman();
  const router = useRouter();
  const [tab, setTab] = useTabHalaman(TAB, "proyeksi");
  const mlAktif = useMlAktif();
  // Komoditas dan kabupaten ikut path (`/prediksi/simulasi/CBR-RWT/1174`); nilai bawaan tidak ditulis. Kabupaten berlaku
  // di kedua mode (Staging: /v1/prediksi?kabupaten=, Prod: lampiran ML).
  const kode = segmen.komoditas ?? KOMODITAS_BAWAAN;
  const setKode = useCallback(
    (komoditas: string) => ubahSegmen({ komoditas }),
    [ubahSegmen],
  );
  const kabupaten = kabupatenSah(segmen.kabupaten ?? null);
  const setKabupaten = useCallback(
    (kab: string) => ubahSegmen({ kabupaten: kab }),
    [ubahSegmen],
  );
  const {
    data: xai,
    isLoading: memuatXai,
    isFetching: menyegarkanXai,
    isError: xaiGalat,
    error: galatXai,
    refetch: muatUlangXai,
  } = useXai(kode, !mlAktif, kabupaten);
  const ringkasanProyeksi = useProyeksiRingkasan(kabupaten);
  const { data: proyeksiLama, isLoading: memuatProyeksiLama } =
    ringkasanProyeksi;
  const registri = useModelPrediksi();
  const { data: model, isLoading: memuatModel } = registri;
  // Mode Prod dengan hasil training: proyeksi, tabel komoditas, dan metrik model mengikuti siklus pilihan (?cycle_id=).
  const ml = usePrediksiMl(kode, kabupaten);
  const barisMl = ml.aktif ? barisKomoditasMl(ml) : undefined;
  const proyeksi = ml.aktif ? barisMl : proyeksiLama;
  const memuatProyeksi = ml.aktif ? barisMl === undefined : memuatProyeksiLama;
  const bisaKelola = useCan("model.kelola");
  const { data: statusMl } = useStatusMl();
  const latih = useLatihModel();
  const aksiModel = useAksiModel();
  const segarkan = useSegarkanProyeksi();
  const evaluasi = useEvaluasiPrediksi();
  const resetSegarkan = segarkan.reset;
  // Hasil penyegaran milik komoditas sebelumnya tidak boleh tampak berlaku untuk yang baru dipilih.
  useEffect(() => {
    resetSegarkan();
  }, [kode, resetSegarkan]);
  const barisTerpilih = proyeksi?.find((p) => p.id === kode);
  const namaTerpilih = barisTerpilih?.nama ?? namaKomoditasMl(kode);
  const namaWilayah = labelKabupaten(kabupaten);
  // Kab/kota yang punya proyeksi komoditas ini; diingat per komoditas agar tetap terlihat saat wilayah terpilih kosong.
  const tersediaXai =
    xai?.komoditasKode === kode ? xai.konteks?.kabupatenTersedia : undefined;
  const [tersediaTerakhir, setTersediaTerakhir] = useState<{
    kode: string;
    daftar: string[];
  }>({ kode, daftar: [] });
  if (
    tersediaXai?.length &&
    (tersediaTerakhir.kode !== kode || tersediaTerakhir.daftar !== tersediaXai)
  ) {
    setTersediaTerakhir({ kode, daftar: tersediaXai });
  }
  const kabupatenTersedia =
    mlAktif && ml.aktif
      ? wilayahTersediaMl(ml)
      : (tersediaXai ??
        barisTerpilih?.kabupatenTersedia ??
        (tersediaTerakhir.kode === kode ? tersediaTerakhir.daftar : []));
  const xaiTanpaWilayah =
    xaiGalat && galatXai instanceof ApiError && galatXai.status === 404;
  const semuaBaris = [...(proyeksi ?? []), ...(model ?? [])];
  const demo = semuaBaris.some((r) => r.demo);
  const alasanSegarkan = alasanTakBisaSegarkan(
    model,
    kode,
    !!statusMl?.tersedia,
  );
  const catatanSegarkan =
    bisaKelola && alasanSegarkan
      ? `Segarkan proyeksi ${namaTerpilih} belum bisa: ${alasanSegarkan[0].toLowerCase()}${alasanSegarkan.slice(1)}`
      : null;

  const opsiKomoditas = useMemo(() => {
    const daftar = proyeksi?.length
      ? proyeksi.map((p) => ({ kode: p.id, nama: p.nama }))
      : KOMODITAS_PILOT.map((k) => ({ kode: k.kode, nama: k.nama }));
    return daftar.some((d) => d.kode === kode)
      ? daftar
      : [{ kode, nama: namaKomoditasMl(kode) }, ...daftar];
  }, [proyeksi, kode]);

  const perluTindakan = useMemo(
    () => (proyeksi ?? []).filter((p) => (p.pct ?? 0) > 5).length,
    [proyeksi],
  );

  const ringkasan: ItemRingkas[] = [
    {
      label: `Proyeksi ${namaTerpilih}`,
      nilai: xai ? teksPersen(xai.perubahanPct, { signed: true }) : "–",
      keterangan: xai
        ? `dalam ${xai.horizonHari} hari`
        : xaiGalat
          ? "Belum tersedia"
          : "Memuat…",
      tone: xai ? toneProyeksi(xai.perubahanPct) : "netral",
      arti: GLOSARIUM.delta,
    },
    {
      label: "Harga kini",
      nilai: xai ? teksRupiah(xai.hargaKini) : "–",
      keterangan:
        barisTerpilih?.proyeksi != null
          ? `Menjadi ${formatRupiah(barisTerpilih.proyeksi)}`
          : "per kg",
      tone: "data",
    },
    {
      label: "Perlu tindakan",
      nilai: memuatProyeksi ? "–" : `${perluTindakan} komoditas`,
      keterangan: "Diproyeksi naik di atas 5%",
      tone: perluTindakan > 0 ? "defisit" : "normal",
      arti: "Buka daftar semua komoditas, urut dari kenaikan terbesar.",
      onClick: () => setTab("komoditas"),
    },
    {
      label: "Akurasi model",
      nilai: xai ? teksPersen(xai.model.mape) : "–",
      keterangan:
        xai && xai.model.mape === null
          ? "Belum dapat diuji"
          : "Rata-rata meleset",
      tone: "netral",
      arti: GLOSARIUM.mape,
      onClick: () => setTab("model"),
    },
  ];

  const kolomProyeksi = useMemo<ColumnDef<BarisProyeksi>[]>(
    () => [
      {
        accessorKey: "nama",
        header: "Komoditas",
        cell: ({ row: { original: r } }) => (
          <button
            type="button"
            onClick={() => {
              setKode(r.id);
              setTab("proyeksi");
            }}
            className="flex max-w-full min-w-0 items-center gap-2 text-left font-medium hover:text-data-700"
          >
            <KomoditasIcon
              kode={r.id}
              className="shrink-0 text-muted-foreground"
            />
            <SelTeks>{r.nama}</SelTeks>
          </button>
        ),
      },
      {
        accessorKey: "pct",
        header: "Perubahan",
        cell: ({ getValue }) => {
          const v = getValue<number | null>();
          return (
            <span
              className={cn("num font-semibold", TEKS_TONE[toneProyeksi(v)])}
            >
              {teksPersen(v, { signed: true })}
            </span>
          );
        },
      },
      {
        accessorKey: "kini",
        header: "Harga kini",
        cell: ({ row: { original: r } }) => (
          <span className="num">
            {teksRupiah(r.kini)}
            {r.kini !== null && r.tanggalHarga && (
              <span className="block text-xs text-muted-foreground">
                {formatTanggal(r.tanggalHarga)}
              </span>
            )}
            {r.dataBasi && (
              <StatusBadge tone="waspada" className="mt-0.5">
                Data basi
              </StatusBadge>
            )}
          </span>
        ),
      },
      {
        accessorKey: "proyeksi",
        header: "Proyeksi 14 hari",
        cell: ({ getValue }) => (
          <span className="num font-semibold">
            {teksRupiah(getValue<number | null>())}
          </span>
        ),
      },
      {
        id: "interval",
        header: "Rentang 80%",
        cell: ({ row: { original: r } }) => (
          <span className="num text-xs text-muted-foreground">
            {r.lo === null && r.hi === null
              ? "–"
              : `${teksPersen(r.lo, { signed: true })} s.d. ${teksPersen(r.hi, { signed: true })}`}
          </span>
        ),
      },
      {
        accessorKey: "mape",
        header: "MAPE",
        cell: ({ getValue }) => (
          <span className="num">{teksPersen(getValue<number | null>())}</span>
        ),
      },
    ],
    [setTab],
  );

  const kolomModel = useMemo<ColumnDef<BarisModel>[]>(
    () => [
      {
        accessorKey: "komoditas",
        header: "Komoditas",
        cell: ({ row: { original: r } }) => (
          <span className="block min-w-0">
            <SelTeks className="max-w-[13rem] font-medium">
              {r.komoditas}
            </SelTeks>
            <span className="num block text-xs whitespace-nowrap text-muted-foreground">
              {r.versi}
            </span>
          </span>
        ),
      },
      {
        accessorKey: "status",
        header: "Status",
        filterFn: "equals",
        cell: ({ getValue }) => {
          const s = getValue<BarisModel["status"]>();
          return (
            <StatusBadge
              tone={
                s === "PRODUKSI"
                  ? "normal"
                  : s === "KANDIDAT"
                    ? "data"
                    : "netral"
              }
            >
              {s === "PRODUKSI"
                ? "Produksi"
                : s === "KANDIDAT"
                  ? "Kandidat"
                  : "Arsip"}
            </StatusBadge>
          );
        },
      },
      { accessorKey: "versi", header: "Versi" },
      {
        accessorKey: "mape",
        header: "MAPE backtest",
        cell: ({ getValue }) => (
          <span className="num">{teksPersen(getValue<number | null>())}</span>
        ),
      },
      {
        accessorKey: "baselineMape",
        header: "Baseline naif",
        cell: ({ getValue }) => {
          const v = getValue<number | null>();
          return (
            <span className="num text-muted-foreground">{teksPersen(v)}</span>
          );
        },
      },
      {
        accessorKey: "mapeRealisasi",
        header: "MAPE realisasi",
        cell: ({ row: { original: r } }) => (
          <span className="num text-muted-foreground">
            {r.mapeRealisasi === null
              ? "–"
              : `${formatPersen(r.mapeRealisasi)} (${r.nEvaluasi})`}
          </span>
        ),
      },
      {
        accessorKey: "dilatihPada",
        header: "Dilatih",
        cell: ({ row: { original: r } }) => (
          <span className="flex items-center gap-1.5 whitespace-nowrap text-muted-foreground">
            <span className="num"><WaktuRelatif waktu={r.dilatihPada} /></span>
            {modelUsang(r) && <StatusBadge tone="waspada">Usang</StatusBadge>}
            {r.demo && <StatusBadge tone="netral">Demo</StatusBadge>}
            {r.terbitan && <StatusBadge tone="data">Otomatis</StatusBadge>}
            {!r.terbitan && r.asalModel === "SIKLUS_ML" && (
              <span title={r.labelSumber ?? undefined}>
                <StatusBadge tone="data">Siklus ML</StatusBadge>
              </span>
            )}
          </span>
        ),
      },
      {
        accessorKey: "drift",
        header: "Drift (PSI)",
        cell: ({ getValue }) => {
          const v = getValue<number | null>();
          return (
            <span
              className={cn(
                "num",
                (v ?? 0) > 0.1 ? "text-waspada-ink" : "text-muted-foreground",
              )}
            >
              {v === null ? "–" : v.toFixed(2).replace(".", ",")}
            </span>
          );
        },
      },
    ],
    [],
  );

  const tombolModel = bisaKelola ? (
    <>
      <SpringButton
        variant="soft"
        size="sm"
        title={alasanSegarkan ?? undefined}
        disabled={segarkan.isPending || alasanSegarkan !== null}
        onClick={() => segarkan.mutate(kode)}
      >
        <RefreshCw className={cn(segarkan.isPending && "animate-spin")} />{" "}
        Segarkan proyeksi
      </SpringButton>
      <SpringButton
        variant="soft"
        size="sm"
        disabled={evaluasi.isPending}
        onClick={() => evaluasi.mutate()}
      >
        <ClipboardCheck /> Evaluasi akurasi
      </SpringButton>
    </>
  ) : undefined;

  const adaHasil =
    segarkan.data || segarkan.isError || evaluasi.data || evaluasi.isError;

  return (
    <HalamanPas>
      <PageHeader
        title="Prediksi harga"
        description="Arah harga 14 hari dan alasannya."
        tabs={
          <ViewTabs
            layoutId="tab-prediksi"
            label="Tampilan prediksi"
            value={tab}
            onChange={setTab}
            tabs={[
              { value: "proyeksi", label: "Proyeksi", icon: <LineChart /> },
              {
                value: "komoditas",
                label: "Komoditas",
                icon: <ListOrdered />,
                count: proyeksi?.length,
              },
              { value: "simulasi", label: "Simulasi", icon: <FlaskConical /> },
              {
                value: "model",
                label: "Model",
                icon: <Cpu />,
                count: model?.length,
              },
              { value: "evaluasi", label: "Evaluasi", icon: <Gauge /> },
            ]}
          />
        }
        actions={
          // Evaluasi berlaku untuk seluruh Aceh dan semua siklus: hanya komoditas yang bisa disaring.
          tab === "evaluasi" ? (
            <>
              <PilihKomoditasEvaluasi
                kode={segmen.komoditas ?? null}
                onChange={(k) => ubahSegmen({ komoditas: k ?? undefined })}
              />
              <TombolHitungUlang />
            </>
          ) : (
            <>
              <PilihWilayahMl
                value={kabupaten}
                onChange={setKabupaten}
                tersedia={kabupatenTersedia}
                className="h-9 lg:w-40 min-[88rem]:w-48"
              />
              <Select value={kode} onValueChange={setKode}>
                <SelectTrigger
                  aria-label="Pilih komoditas"
                  className="w-full text-[13px] sm:w-52 md:text-[13px] lg:w-40 min-[88rem]:w-52"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {opsiKomoditas.map((k) => (
                    <SelectItem key={k.kode} value={k.kode}>
                      {k.nama}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <PemilihSiklusMl />
            </>
          )
        }
      />

      {demo && (
        <p
          role="note"
          className="shrink-0 rounded-lg border border-waspada/30 bg-waspada-soft/60 px-3 py-1.5 text-xs text-waspada-ink dark:bg-waspada/10"
        >
          {semuaBaris.every((r) => r.demo)
            ? "Data demo: proyeksi dan registri model di halaman ini berasal dari seed contoh, bukan keluaran model sungguhan."
            : "Sebagian data demo: model bertanda Demo dan proyeksinya berasal dari seed contoh, bukan keluaran model sungguhan."}
        </p>
      )}

      {adaHasil && (
        <div className="shrink-0 space-y-1.5 text-[13px]">
          {segarkan.data && (
            <p
              role="status"
              className="rounded-lg bg-normal-soft/70 px-3 py-1.5 dark:bg-normal/15"
            >
              Hasil penyegaran: {ringkasSegarkan(segarkan.data, namaTerpilih)}
            </p>
          )}
          {segarkan.isError && (
            <p
              role="alert"
              className="rounded-lg bg-defisit-soft/70 px-3 py-1.5 text-defisit-ink dark:bg-defisit/15"
            >
              Penyegaran gagal: {segarkan.error.message}
            </p>
          )}
          {evaluasi.data && (
            <p
              role="status"
              className="rounded-lg bg-normal-soft/70 px-3 py-1.5 dark:bg-normal/15"
            >
              Hasil evaluasi: {ringkasEvaluasi(evaluasi.data)}
            </p>
          )}
          {evaluasi.isError && (
            <p
              role="alert"
              className="rounded-lg bg-defisit-soft/70 px-3 py-1.5 text-defisit-ink dark:bg-defisit/15"
            >
              Evaluasi gagal: {evaluasi.error.message}
            </p>
          )}
        </div>
      )}

      {tab === "proyeksi" && mlAktif && ml.aktif && (
        <TabProyeksiMl
          ml={ml}
          kode={kode}
          kabupaten={kabupaten}
          onKabupaten={setKabupaten}
          onKomoditas={setKode}
          bukaKomoditas={() => setTab("komoditas")}
          bukaModel={() => setTab("model")}
          tanpaPilihWilayah
        />
      )}

      {tab === "proyeksi" && mlAktif && !ml.aktif && (
        <IsiPas>
          {ml.forecast.jenis === "memuat" ? (
            <div className="grid gap-3 lg:grid-cols-[minmax(0,1fr)_22rem]">
              <Shimmer className="h-80 w-full rounded-lg" />
              <Shimmer className="h-64 w-full rounded-lg" />
            </div>
          ) : (
            <EmptyState
              icon={LineChart}
              title="Proyeksi harga belum tersedia di Mode Prod"
              description="Siklus training terbaru belum memiliki seri forecast harga harian untuk wilayah atau komoditas ini."
            />
          )}
        </IsiPas>
      )}

      {tab === "proyeksi" && !mlAktif && (
        <>
          {xai && <BannerPeringatan peringatan={xai.konteks?.peringatan} />}
          <RingkasanKeputusan items={ringkasan} label="Ringkasan proyeksi" />
          <IsiPas kolom="lg:grid-cols-[minmax(0,1fr)_22rem]">
            {xai ? (
              <>
                <PanelProyeksi
                  data={xai}
                  wilayah={
                    xai.kabupatenKode
                      ? labelKabupaten(xai.kabupatenKode, xai.kabupatenNama)
                      : namaWilayah
                  }
                  memuatUlang={menyegarkanXai}
                  aksiModel={tombolModel}
                  catatan={catatanSegarkan}
                />
                <PanelPenjelasan data={xai} />
              </>
            ) : xaiTanpaWilayah ? (
              <PanelPas
                judul={`Proyeksi harga ${namaTerpilih}`}
                deskripsi={namaWilayah}
                className="lg:col-span-2"
              >
                <EmptyState
                  icon={MapPinOff}
                  title={`Belum ada proyeksi ${namaTerpilih} untuk ${namaWilayah}`}
                  description={
                    kabupatenTersedia.length > 0
                      ? `Proyeksi komoditas ini tersedia untuk ${kabupatenTersedia.map((k) => labelKabupaten(k)).join(", ")}.`
                      : "Pilih kabupaten/kota lain atau komoditas lain."
                  }
                  action={
                    kabupatenTersedia.length > 0 ? (
                      <div className="flex flex-wrap justify-center gap-2">
                        {kabupatenTersedia.map((k) => (
                          <button
                            key={k}
                            type="button"
                            onClick={() => setKabupaten(k)}
                            className="rounded-md border border-border px-2.5 py-1 text-xs hover:bg-secondary"
                          >
                            {labelKabupaten(k)}
                          </button>
                        ))}
                      </div>
                    ) : undefined
                  }
                  className="py-10"
                />
              </PanelPas>
            ) : xaiGalat ? (
              <PanelGalat
                judul="Proyeksi gagal dimuat."
                error={galatXai}
                onCoba={() => void muatUlangXai()}
                className="lg:col-span-2"
              />
            ) : (
              <>
                <Shimmer
                  aria-busy={memuatXai}
                  className="h-80 w-full rounded-lg lg:h-full"
                />
                <Shimmer className="h-64 w-full rounded-lg lg:h-full" />
              </>
            )}
          </IsiPas>
        </>
      )}

      {tab === "komoditas" && (
        <IsiPas>
          <p className="shrink-0 text-[13px] text-muted-foreground">
            Klik nama komoditas untuk melihat proyeksinya. Centang beberapa
            untuk diteruskan ke kanban intervensi.
          </p>
          {!ml.aktif && ringkasanProyeksi.isError && !proyeksi ? (
            <PanelGalat
              judul="Daftar proyeksi gagal dimuat."
              error={ringkasanProyeksi.error}
              onCoba={() => void ringkasanProyeksi.refetch()}
            />
          ) : (
            <DataTable
              isiPenuh
              empty={proyeksi?.length ? undefined : TANPA_PROYEKSI}
              data={proyeksi}
              isLoading={memuatProyeksi}
              columns={kolomProyeksi}
              getRowId={(r) => r.id}
              entityLabel="komoditas"
              pageSize={25}
              initialSorting={[{ id: "pct", desc: true }]}
              searchPlaceholder="Cari komoditas"
              rowTone={(r) => {
                const tone = toneProyeksi(r.pct);
                return tone === "defisit" || tone === "surplus"
                  ? tone
                  : undefined;
              }}
              bulkActions={[
                {
                  id: "teruskan",
                  label: "Teruskan ke intervensi",
                  icon: ArrowRightLeft,
                  perm: "intervensi.kelola",
                  tone: "data",
                  run: (r) => {
                    toast.success(`${r.length} kartu intervensi dibuat`);
                    router.push("/intervensi");
                  },
                },
                {
                  id: "ekspor",
                  label: "Ekspor CSV",
                  icon: Download,
                  run: (r) =>
                    exportCsv(
                      r,
                      [
                        { header: "Komoditas", value: (x) => x.nama },
                        { header: "Kini", value: (x) => x.kini },
                        { header: "Proyeksi", value: (x) => x.proyeksi },
                        { header: "Perubahan (%)", value: (x) => x.pct },
                      ],
                      "proyeksi",
                    ),
                },
              ]}
            />
          )}
        </IsiPas>
      )}

      {/* Tetap terpasang agar isian dan hasil simulasi tidak hilang saat berpindah tab. */}
      <SimulasiSkenario
        kode={kode}
        nama={namaTerpilih}
        kabupaten={kabupaten}
        className={cn(tab !== "simulasi" && "hidden lg:hidden")}
      />

      {tab === "model" && (
        <IsiPas>
          {bisaKelola && (
            <div className="flex shrink-0 flex-col gap-2 text-[13px]">
              <div className="flex flex-wrap items-center gap-2">
                <SpringButton
                  size="sm"
                  disabled={latih.isPending || !statusMl?.tersedia}
                  onClick={() => latih.mutate(kode)}
                >
                  <Cpu /> Latih model {namaTerpilih}
                </SpringButton>
                {tombolModel}
              </div>
              <p role="status" className="text-xs text-muted-foreground">
                {statusMl?.tersedia
                  ? `Layanan ML ${statusMl.versi} siap. `
                  : "Layanan ML tidak tersedia; proyeksi yang sudah ada tetap tampil. "}
                Model baru berstatus kandidat sampai dipromosikan di tabel.{" "}
                {catatanSegarkan ??
                  "Segarkan meramal ulang dari harga terbaru tanpa melatih ulang."}
              </p>
            </div>
          )}
          {ml.aktif && <TabModelMl ml={ml} kabupaten={kabupaten} />}
          {!ml.aktif && (
            <p className="shrink-0 text-xs text-muted-foreground">
              MAPE backtest bukan jaminan akurasi ke depan. MAPE realisasi
              dihitung dari proyeksi yang sudah jatuh tempo (jumlahnya dalam
              kurung).
            </p>
          )}
          {!ml.aktif && registri.isError && !model && (
            <PanelGalat
              judul="Registri model gagal dimuat."
              error={registri.error}
              onCoba={() => void registri.refetch()}
            />
          )}
          {!ml.aktif && !(registri.isError && !model) && (
            <DataTable
              isiPenuh
              empty={model?.length ? undefined : TANPA_MODEL}
              data={model}
              isLoading={memuatModel}
              columns={kolomModel}
              getRowId={(r) => r.id}
              entityLabel="model"
              pageSize={25}
              hiddenColumns={["versi"]}
              searchPlaceholder="Cari model"
              facets={[
                {
                  columnId: "status",
                  label: "Status",
                  options: [
                    { value: "PRODUKSI", label: "Produksi" },
                    { value: "KANDIDAT", label: "Kandidat" },
                    { value: "ARSIP", label: "Arsip" },
                  ],
                },
              ]}
              bulkActions={[
                {
                  id: "promosi",
                  label: "Promosikan ke produksi",
                  icon: Rocket,
                  perm: "model.kelola",
                  tone: "data",
                  enabled: (r) =>
                    r.every((x) => x.status !== "PRODUKSI" && !x.terbitan),
                  confirm: {
                    title: "Promosikan model terpilih?",
                    description: (n) =>
                      `${n} model menggantikan versi produksi komoditasnya; versi lama diarsipkan dan dapat dipromosikan kembali (rollback). Model hasil pelatihan yang MAPE-nya lebih buruk dari baseline ditolak.`,
                    actionLabel: "Promosikan",
                  },
                  run: (r) =>
                    aksiModel.mutateAsync({
                      aksi: "promosi",
                      ids: r.map((x) => x.id),
                      label: "Model dipromosikan",
                    }),
                },
                {
                  id: "arsip",
                  label: "Arsipkan kandidat",
                  icon: Archive,
                  perm: "model.kelola",
                  enabled: (r) =>
                    r.every((x) => x.status === "KANDIDAT" && !x.terbitan),
                  run: (r) =>
                    aksiModel.mutateAsync({
                      aksi: "arsip",
                      ids: r.map((x) => x.id),
                      label: "Model diarsipkan",
                    }),
                },
              ]}
            />
          )}
        </IsiPas>
      )}

      {tab === "evaluasi" && <TabEvaluasi kode={segmen.komoditas ?? null} />}
    </HalamanPas>
  );
}
