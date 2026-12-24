"use client";

import { Gauge, Hourglass, RefreshCw } from "lucide-react";
import type { ReactNode } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import {
  PanelPas,
  RingkasanKeputusan,
  type ItemRingkas,
} from "@/components/garda/halaman-pas";
import { Istilah } from "@/components/garda/istilah";
import { PanelGalat } from "@/components/garda/panel-galat";
import { Shimmer } from "@/components/garda/shimmer";
import { SpringButton } from "@/components/garda/spring-button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  cariUkuran,
  kesimpulan,
  putusan,
  type BarisUkuran,
  type EvaluasiModel,
  type RealisasiTersedia,
  type UjiMundurTersedia,
} from "@/lib/api/evaluasi-model";
import {
  formatAngka,
  formatPersen,
  formatRupiah,
  formatTanggal,
} from "@/lib/format";
import { GLOSARIUM } from "@/lib/glosarium";
import { useCan } from "@/lib/auth/session-context";
import {
  useEvaluasiModel,
  useHitungUlangEvaluasi,
  useStatusEvaluasi,
} from "@/lib/query/hooks";
import { cn } from "@/lib/utils";

const SEMUA = "semua";
const HORIZON = [7, 14, 30] as const;

const LABEL_PUTUSAN = {
  "lebih-baik": "Lebih baik",
  "lebih-buruk": "Lebih buruk",
  "belum-terbukti": "Belum terbukti berbeda",
} as const;
const WARNA_PUTUSAN = {
  "lebih-baik": "text-surplus-ink",
  "lebih-buruk": "text-defisit-ink",
  "belum-terbukti": "text-muted-foreground",
} as const;

const persen = (n: number | null) => (n === null ? "–" : formatPersen(n));
const persen2 = (n: number | null) =>
  n === null ? "–" : formatPersen(n, { digits: 2 });
const rupiah = (n: number | null) => (n === null ? "–" : formatRupiah(n));
const kisaran = (r: [number, number], signed = false) =>
  `${formatPersen(r[0], { digits: 2, signed })} s.d. ${formatPersen(r[1], { digits: 2, signed })}`;
const periode = (dari: string, sampai: string) =>
  `${formatTanggal(dari)} s.d. ${formatTanggal(sampai)}`;
const namaHorizon = (h: number) => (h === 0 ? "Gabungan" : `${h} hari`);
const arahBias = (b: number) =>
  Math.abs(b) < 0.05
    ? "Hampir tidak condong"
    : b > 0
      ? "Cenderung terlalu tinggi"
      : "Cenderung terlalu rendah";

/** Saringan komoditas tab Evaluasi: hanya komoditas yang punya titik uji. */
export function PilihKomoditasEvaluasi({
  kode,
  onChange,
}: {
  kode: string | null;
  onChange: (kode: string | null) => void;
}) {
  const { data } = useEvaluasiModel(kode);
  const daftar = data?.komoditas_tersedia ?? [];
  const lain = kode !== null && !daftar.some((k) => k.kode === kode);
  return (
    <Select
      value={kode ?? SEMUA}
      onValueChange={(v) => onChange(v === SEMUA ? null : v)}
    >
      <SelectTrigger
        aria-label="Komoditas yang dievaluasi"
        className="w-full text-[13px] sm:w-56 md:text-[13px]"
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={SEMUA}>Semua komoditas</SelectItem>
        {lain && <SelectItem value={kode}>{kode}</SelectItem>}
        {daftar.map((k) => (
          <SelectItem key={k.kode} value={k.kode}>
            {k.nama}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

/** Memulai perhitungan ulang; hanya untuk pengelola model atau sumber data. */
export function TombolHitungUlang() {
  const model = useCan("model.kelola");
  const sumber = useCan("sumber.kelola");
  const { data: status } = useStatusEvaluasi();
  const hitung = useHitungUlangEvaluasi();
  if (!model && !sumber) return null;
  const berjalan = status?.berjalan ?? false;
  return (
    <SpringButton
      disabled={berjalan || hitung.isPending || status?.terjangkau === false}
      title={
        status?.terjangkau === false
          ? "Layanan ML tidak terjangkau."
          : undefined
      }
      onClick={() => hitung.mutate()}
    >
      <RefreshCw
        aria-hidden
        className={cn("size-4", berjalan && "motion-safe:animate-spin")}
      />
      {berjalan ? "Sedang dihitung" : "Hitung ulang"}
    </SpringButton>
  );
}

const jam = (j: string) => j.replace(":", ".");

/** Kapan angka dihitung, jadwal berikutnya, dan perhitungan yang sedang berjalan atau gagal. */
function KeadaanPerhitungan({ u }: { u: EvaluasiModel["uji_mundur"] }) {
  const { data: s } = useStatusEvaluasi();
  const bagian = [
    u.tersedia &&
      `Dihitung ${formatTanggal(u.dibuat_pada, "d MMM yyyy, HH.mm")}.`,
    s?.jam_wib?.length &&
      `Otomatis setiap hari pukul ${s.jam_wib.map(jam).join(" dan ")} WIB.`,
    s?.berjalan &&
      `Perhitungan baru sedang berjalan${s.mulai ? ` sejak pukul ${formatTanggal(s.mulai, "HH.mm")}` : ""}${
        u.tersedia
          ? `; yang terakhir perlu ${formatAngka(Math.max(1, Math.round(u.durasi_ms / 60_000)))} menit`
          : ""
      }.`,
    s &&
      !s.berjalan &&
      s.gagal &&
      `Perhitungan terakhir gagal${u.tersedia ? ", jadi angka di bawah masih hasil sebelumnya" : ""}.`,
  ].filter(Boolean);
  if (!bagian.length) return null;
  return (
    <p role="status" className="shrink-0 text-xs text-muted-foreground">
      {bagian.join(" ")}
    </p>
  );
}

function Tabel({
  label,
  kepala,
  children,
}: {
  label: string;
  kepala: ReactNode[];
  children: ReactNode;
}) {
  return (
    <div
      role="region"
      aria-label={label}
      tabIndex={0}
      className="scrollbar-thin overflow-x-auto outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <table aria-label={label} className="w-full text-[13px]">
        <thead className="text-xs text-muted-foreground">
          <tr className="border-b border-border">
            {kepala.map((k, i) => (
              <th
                key={i}
                scope="col"
                className={cn(
                  "px-2.5 py-2 font-medium whitespace-nowrap",
                  i === 0 ? "sticky left-0 bg-card text-left" : "text-right",
                )}
              >
                {k}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  );
}

function Baris({ judul, sel }: { judul: ReactNode; sel: ReactNode[] }) {
  return (
    <tr className="border-b border-border/60 last:border-0">
      <th
        scope="row"
        className="sticky left-0 bg-card px-2.5 py-2 text-left font-medium whitespace-nowrap"
      >
        {judul}
      </th>
      {sel.map((s, i) => (
        <td key={i} className="num px-2.5 py-2 text-right whitespace-nowrap">
          {s}
        </td>
      ))}
    </tr>
  );
}

function Putusan({ baris }: { baris: BarisUkuran }) {
  const p = putusan(baris);
  return <span className={WARNA_PUTUSAN[p]}>{LABEL_PUTUSAN[p]}</span>;
}

/** Baris yang ditampilkan: tiap jarak, gabungannya, lalu hari besar. */
function barisTampil(ukuran: BarisUkuran[]) {
  return [
    ...HORIZON.map((h) => cariUkuran(ukuran, h)),
    cariUkuran(ukuran, 0),
    cariUkuran(ukuran, 0, "HARI_BESAR"),
  ].filter((b): b is BarisUkuran => b !== undefined);
}
const judulBaris = (b: BarisUkuran) =>
  b.lingkup_hari === "HARI_BESAR" ? (
    <Istilah arti="Hanya hari menjelang dan saat hari besar, gabungan 7, 14, dan 30 hari.">
      Hari besar
    </Istilah>
  ) : (
    namaHorizon(b.horizon_hari)
  );

/** Model dan harga terakhir berdampingan, lalu mutu rentangnya. Dipakai uji mundur dan realisasi. */
function DuaTabel({ nama, ukuran }: { nama: string; ukuran: BarisUkuran[] }) {
  const baris = barisTampil(ukuran);
  const adaRupiah = baris.some((b) => b.ukuran.model.mae_rp !== null);
  return (
    <div className="space-y-4">
      <Tabel
        label={`${nama}: kesalahan per jarak prediksi`}
        kepala={[
          "Jarak prediksi",
          <Istilah key="m" kunci="mape">
            MAPE model
          </Istilah>,
          <Istilah key="ik" kunci="ik95">
            Interval kepercayaan 95%
          </Istilah>,
          "MAPE harga terakhir",
          ...(adaRupiah
            ? [
                <Istilah key="mae" kunci="mae">
                  MAE model
                </Istilah>,
                "MAE harga terakhir",
              ]
            : []),
          <Istilah key="r" kunci="rasioHargaTerakhir">
            Rasio
          </Istilah>,
          "Dibanding harga terakhir",
        ]}
      >
        {baris.map((b) => {
          const { model, harga_terakhir: acuan, ik95, rasio } = b.ukuran;
          return (
            <Baris
              key={`${b.lingkup_hari}-${b.horizon_hari}`}
              judul={judulBaris(b)}
              sel={[
                persen2(model.mape),
                ik95 ? (
                  kisaran(ik95.mape)
                ) : (
                  <Istilah
                    key="ik"
                    arti={`Belum bisa dihitung: ${b.ukuran.ik95_alasan ?? "data belum cukup"}.`}
                  >
                    Belum ada
                  </Istilah>
                ),
                persen2(acuan.mape),
                ...(adaRupiah
                  ? [rupiah(model.mae_rp), rupiah(acuan.mae_rp)]
                  : []),
                rasio === null ? "–" : formatAngka(rasio, 3),
                <Putusan key="p" baris={b} />,
              ]}
            />
          );
        })}
      </Tabel>
      <Tabel
        label={`${nama}: mutu rentang prediksi 80%`}
        kepala={[
          "Rentang prediksi 80%",
          "Target",
          <Istilah key="c" kunci="cakupanRentang">
            Cakupan nyata
          </Istilah>,
          <Istilah key="l" kunci="lebarRentang">
            Lebar rata-rata
          </Istilah>,
          <Istilah key="b" kunci="bias">
            Bias
          </Istilah>,
          "Titik uji",
        ]}
      >
        {baris.map((b) => (
          <Baris
            key={`${b.lingkup_hari}-${b.horizon_hari}`}
            judul={judulBaris(b)}
            sel={[
              "80%",
              persen(b.ukuran.model.cakupan_80_pct),
              persen(b.ukuran.model.lebar_rentang_pct),
              formatPersen(b.ukuran.model.bias_pct, {
                digits: 2,
                signed: true,
              }),
              formatAngka(b.n_titik),
            ]}
          />
        ))}
      </Tabel>
    </div>
  );
}

function itemRingkas(b: BarisUkuran): ItemRingkas[] {
  const { model, harga_terakhir: acuan, rasio, dasar_rasio } = b.ukuran;
  return [
    {
      label: "MAPE",
      nilai: persen(model.mape),
      keterangan: `Harga terakhir ${persen(acuan.mape)}`,
      arti: GLOSARIUM.mape,
    },
    ...(model.mae_rp === null
      ? []
      : [
          {
            label: "MAE",
            nilai: rupiah(model.mae_rp),
            keterangan: `Harga terakhir ${rupiah(acuan.mae_rp)}`,
            arti: GLOSARIUM.mae,
          },
        ]),
    {
      label: "Rasio kesalahan",
      nilai: rasio === null ? "–" : formatAngka(rasio, 3),
      keterangan: "Di bawah 1 lebih baik",
      arti: `${GLOSARIUM.rasioHargaTerakhir} Dihitung dari ${dasar_rasio}.`,
    },
    {
      label: "Cakupan rentang 80%",
      nilai: persen(model.cakupan_80_pct),
      keterangan: `Lebar rata-rata ${persen(model.lebar_rentang_pct)}`,
      arti: GLOSARIUM.cakupanRentang,
    },
    {
      label: "Bias",
      nilai: formatPersen(model.bias_pct, { signed: true }),
      keterangan: arahBias(model.bias_pct),
      arti: GLOSARIUM.bias,
    },
  ];
}

/** Panel tab ini mengikuti tinggi isinya; yang bergulir adalah seluruh tab. */
const PANEL = "shrink-0 lg:max-h-none";

function Realisasi({ r }: { r: EvaluasiModel["realisasi"] }) {
  const judul = "Realisasi";
  if (!r.tersedia)
    return (
      <PanelPas
        judul={judul}
        deskripsi="Prediksi terbit dibanding harga nyata"
        className={PANEL}
      >
        <EmptyState
          icon={Hourglass}
          title="Belum ada realisasi"
          description={
            <>
              {r.alasan}
              {r.jatuh_tempo_pertama &&
                ` Tanggal target pertama: ${formatTanggal(r.jatuh_tempo_pertama)}.`}
            </>
          }
          className="py-6"
        />
      </PanelPas>
    );
  return (
    <PanelPas
      judul={judul}
      deskripsi={`${periode(r.target_dari, r.target_sampai)} · ${formatAngka(r.jumlah_titik)} prediksi · ${formatAngka(r.jumlah_seri)} deret harga`}
      className={PANEL}
    >
      <CatatanRealisasi r={r} />
      <DuaTabel nama={judul} ukuran={r.ukuran} />
    </PanelPas>
  );
}

function CatatanRealisasi({ r }: { r: RealisasiTersedia }) {
  return (
    <p className="mb-3 text-[13px] text-muted-foreground">
      {r.data_sedikit && (
        <strong className="font-medium text-foreground">
          Data masih sedikit, jadi angkanya mudah berubah.{" "}
        </strong>
      )}
      <Istilah kunci="realisasi">Realisasi</Istilah> memakai prediksi terakhir
      yang terbit sebelum hari targetnya.
      {r.tanpa_harga_pembanding > 0 &&
        ` ${formatAngka(r.tanpa_harga_pembanding)} prediksi belum dihitung karena harga nyatanya belum ada.`}
    </p>
  );
}

function DataUji({ u }: { u: UjiMundurTersedia }) {
  const isi: [string, ReactNode][] = [
    [
      "Data latih",
      <>
        Harga resmi sejak {formatTanggal(u.data_mulai)}. Tiap prediksi hanya
        belajar dari harga sebelum tanggal pembuatannya
        {u.konfigurasi.window_days
          ? `; model lintas daerah memakai paling jauh ${formatAngka(u.konfigurasi.window_days)} hari terakhir`
          : ""}
        .
      </>,
    ],
    [
      "Data validasi",
      "Bagian akhir data latih, dipakai untuk memilih model dan mengatur lebar rentang.",
    ],
    [
      "Data uji",
      <>
        {periode(u.uji_mulai, u.uji_selesai)}: {formatAngka(u.jumlah_titik)}{" "}
        titik dari {formatAngka(u.jumlah_seri)} deret harga (komoditas per
        kabupaten/kota).
      </>,
    ],
    [
      "Harga pembanding",
      <>
        Hanya harga yang benar-benar tercatat.
        {u.rincian.dikeluarkan &&
          ` ${formatAngka(u.rincian.dikeluarkan.target_terusan)} titik dikeluarkan karena harganya hanya diteruskan dari hari sebelumnya.`}
      </>,
    ],
  ];
  return (
    <PanelPas judul="Data latih dan data uji" className={PANEL}>
      <dl className="grid gap-x-6 gap-y-3 text-[13px] sm:grid-cols-2">
        {isi.map(([k, v]) => (
          <div key={k}>
            <dt className="font-medium">{k}</dt>
            <dd className="mt-0.5 text-muted-foreground">{v}</dd>
          </div>
        ))}
      </dl>
    </PanelPas>
  );
}

function RincianTeknis({ u }: { u: UjiMundurTersedia }) {
  const { bootstrap, audit_kebocoran: audit } = u.rincian;
  const adaRupiah = u.ukuran.some((b) => b.ukuran.model.rmse_rp !== null);
  return (
    <details className="glass shrink-0 rounded-lg px-3.5 py-2.5 text-[13px]">
      <summary className="cursor-pointer rounded font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">
        Rincian teknis
      </summary>
      <div className="mt-3 space-y-3">
        <Tabel
          label="Rincian teknis uji mundur"
          kepala={[
            "Jarak prediksi",
            ...(adaRupiah
              ? [
                  <Istilah key="r" kunci="rmse">
                    RMSE model
                  </Istilah>,
                  "RMSE harga terakhir",
                ]
              : []),
            <Istilah key="p" kunci="pinball">
              Pinball P10
            </Istilah>,
            "Pinball P90",
            <Istilah
              key="s"
              arti="Interval kepercayaan 95% untuk MAPE model dikurangi MAPE harga terakhir, dalam poin persentase. Bila melewati 0, keduanya belum terbukti berbeda."
            >
              Selisih MAPE (interval 95%)
            </Istilah>,
            "Minggu uji",
          ]}
        >
          {u.ukuran.map((b) => (
            <Baris
              key={`${b.lingkup_hari}-${b.horizon_hari}`}
              judul={`${namaHorizon(b.horizon_hari)}${b.lingkup_hari === "HARI_BESAR" ? ", hari besar" : ""}`}
              sel={[
                ...(adaRupiah
                  ? [
                      rupiah(b.ukuran.model.rmse_rp),
                      rupiah(b.ukuran.harga_terakhir.rmse_rp),
                    ]
                  : []),
                persen2(b.ukuran.model.pinball_p10_pct),
                persen2(b.ukuran.model.pinball_p90_pct),
                b.ukuran.ik95
                  ? kisaran(b.ukuran.ik95.selisih_mape, true)
                  : "Belum ada",
                formatAngka(b.n_minggu),
              ]}
            />
          ))}
        </Tabel>
        <ul className="list-disc space-y-1 pl-4 text-muted-foreground">
          {bootstrap && (
            <li>
              Interval kepercayaan 95%: block bootstrap per{" "}
              {bootstrap.blok_minggu} minggu, {formatAngka(bootstrap.ulangan)}{" "}
              ulangan, semua deret diambil bersama, seed {bootstrap.seed}.
            </li>
          )}
          {audit &&
            audit.mape_replay !== null &&
            audit.mape_data_terpotong !== null && (
              <li>
                Pemeriksaan kebocoran data pada {formatAngka(audit.n_dinilai)}{" "}
                titik: MAPE {persen2(audit.mape_replay)} saat diputar ulang dan{" "}
                {persen2(audit.mape_data_terpotong)} saat data masa depan
                benar-benar dibuang.
              </li>
            )}
          <li>
            Gabungan memberi bobot sama untuk 7, 14, dan 30 hari. Model dilatih
            ulang tiap minggu uji.
          </li>
          <li>
            Dihitung {formatTanggal(u.dibuat_pada, "d MMM yyyy, HH.mm")}, versi
            evaluasi {u.versi_kode}.
          </li>
        </ul>
      </div>
    </details>
  );
}

const KETERBATASAN = [
  "Pengaturan model dipilih dengan melihat sebagian masa uji yang sama, jadi hasil uji mundur bisa sedikit terlalu bagus. Realisasi adalah bukti yang lebih bersih.",
  "Titik uji saling tumpang tindih: prediksi dari hari yang berdekatan menilai kejadian harga yang sama.",
  "Hasil di masa lalu bukan jaminan untuk masa depan, terutama saat ada guncangan harga yang belum pernah terjadi.",
];

export function TabEvaluasi({ kode }: { kode: string | null }) {
  const { data, isPending, isError, error, refetch } = useEvaluasiModel(kode);

  if (isPending)
    return (
      <div role="status" aria-label="Memuat evaluasi" className="space-y-3">
        <Shimmer className="h-12 w-full" />
        <Shimmer className="h-20 w-full" />
        <Shimmer className="h-64 w-full" />
      </div>
    );
  if (isError)
    return (
      <PanelGalat
        judul="Evaluasi gagal dimuat"
        error={error}
        onCoba={() => void refetch()}
      />
    );

  const u = data.uji_mundur;
  const utama = u.tersedia ? cariUkuran(u.ukuran, 0) : undefined;
  return (
    <div
      data-lenis-prevent
      className="scrollbar-thin flex min-w-0 flex-col gap-3 lg:min-h-0 lg:flex-1 lg:overflow-y-auto"
    >
      {utama && (
        <>
          <p className="glass shrink-0 rounded-lg px-3.5 py-3 text-md font-medium">
            {kesimpulan(utama)}
          </p>
          <RingkasanKeputusan
            label="Ringkasan evaluasi"
            items={itemRingkas(utama)}
          />
        </>
      )}
      <KeadaanPerhitungan u={u} />
      {u.tersedia ? (
        <PanelPas
          judul="Uji mundur"
          deskripsi={`${periode(u.uji_mulai, u.uji_selesai)} · ${formatAngka(u.ukuran.filter((b) => b.lingkup_hari === "SEMUA" && b.horizon_hari !== 0).reduce((n, b) => n + b.n_titik, 0))} titik uji`}
          className={PANEL}
        >
          <p className="mb-3 text-[13px] text-muted-foreground">
            <Istilah kunci="ujiMundur">Uji mundur</Istilah> menilai model dan
            harga terakhir pada titik yang sama. Rentang prediksi 80% adalah
            kisaran harga; interval kepercayaan 95% adalah kepastian angka MAPE.
          </p>
          <DuaTabel nama="Uji mundur" ukuran={u.ukuran} />
        </PanelPas>
      ) : (
        <PanelPas judul="Uji mundur" className={PANEL}>
          <EmptyState
            icon={Gauge}
            title="Belum ada hasil uji mundur"
            description={u.alasan}
            className="py-6"
          />
        </PanelPas>
      )}
      <Realisasi r={data.realisasi} />
      {u.tersedia && (
        <>
          <DataUji u={u} />
          <RincianTeknis u={u} />
        </>
      )}
      <PanelPas judul="Keterbatasan" className={PANEL}>
        <ul className="list-disc space-y-1 pl-4 text-[13px] text-muted-foreground">
          {KETERBATASAN.map((k) => (
            <li key={k}>{k}</li>
          ))}
        </ul>
      </PanelPas>
    </div>
  );
}
