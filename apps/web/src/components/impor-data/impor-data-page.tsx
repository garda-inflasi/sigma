"use client";

import { useMenitIni } from "@/lib/hooks/use-waktu";
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  ExternalLink,
  FileUp,
  Loader2,
  RotateCcw,
  ShieldAlert,
  Upload,
} from "lucide-react";
import Link from "next/link";
import { useRef, useState, type ChangeEvent } from "react";
import { FormAlert, FormField } from "@/components/form/form-field";
import { EmptyState } from "@/components/garda/empty-state";
import {
  HalamanPas,
  IsiPas,
  KOLOM_PAS,
  PanelPas,
  RingkasanKeputusan,
  type ItemRingkas,
} from "@/components/garda/halaman-pas";
import { PageHeader } from "@/components/garda/page-header";
import { SpringButton } from "@/components/garda/spring-button";
import { StatusBadge } from "@/components/garda/status-badge";
import { ViewTabs } from "@/components/garda/view-tabs";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { labelSumberAngka, tanggalLokal } from "@/lib/api/eksekutif";
import {
  JENIS_IMPOR,
  KETERANGAN_KOLOM,
  SPESIFIKASI_IMPOR,
  kolomJenis,
  type HasilImporData,
  type HasilValidasiImpor,
  type NilaiPratinjau,
  type PermintaanImpor,
  type RingkasanJenisImpor,
  type SpesifikasiImpor,
  type SumberImpor,
} from "@/lib/api/impor-data";
import { useCan } from "@/lib/auth/session-context";
import { formatAngka, formatRelatif, formatTanggal } from "@/lib/format";
import { useTabHalaman } from "@/lib/hooks/use-tab-halaman";
import {
  MAKS_BARIS_IMPOR,
  MAKS_BYTE_BERKAS,
  MAKS_BYTE_PERMINTAAN,
  bacaBerkasImpor,
  templatCsv,
  ukuranJson,
  type BarisBerkas,
} from "@/lib/impor-data/berkas";
import {
  useImporData,
  useRingkasanImpor,
  useValidasiImpor,
} from "@/lib/query/impor-data-hooks";
import { cn } from "@/lib/utils";

const n = (v: number) => formatAngka(v);
const pesanGalat = (err: unknown, cadangan: string) =>
  err instanceof Error && err.message ? err.message : cadangan;

/** Kolom tanggal penanda "periode terbaru" per jenis. */
const labelPeriode = (s: SpesifikasiImpor) =>
  s.jenis === "ruang-fiskal" ? "Posisi terbaru" : "Periode terbaru";

function teksPeriode(s: SpesifikasiImpor, tanggal: string | null): string {
  if (!tanggal) return "Belum ada";
  return formatTanggal(
    tanggalLokal(tanggal),
    s.jenis === "ruang-fiskal" ? "d MMM yyyy" : "MMMM yyyy",
  );
}

/** Status satu jenis dari `GET /v1/impor-data/ringkasan`. */
export function itemStatusImpor(
  spek: SpesifikasiImpor,
  status: RingkasanJenisImpor | undefined,
): ItemRingkas[] {
  if (!status) {
    return [
      { label: "Baris resmi", nilai: "–" },
      { label: "Baris DEMO", nilai: "–" },
      { label: labelPeriode(spek), nilai: "–" },
      { label: "Impor terakhir", nilai: "–" },
    ];
  }
  const resmi = status.jumlah_baris > 0;
  return [
    {
      label: "Baris resmi",
      nilai: n(status.jumlah_baris),
      keterangan: resmi
        ? status.sumber.map(labelSumberAngka).join(", ") ||
          "Sumber tidak dicatat"
        : "Belum ada angka resmi",
      tone: resmi ? "normal" : "netral",
      arti: `Baris non-DEMO di tabel ${spek.tabel}.`,
    },
    {
      label: "Baris DEMO",
      nilai: n(status.jumlah_demo),
      keterangan:
        status.jumlah_demo > 0
          ? "Tertimpa bila kuncinya sama dengan baris impor"
          : "Tidak ada data contoh",
      tone: status.jumlah_demo > 0 ? "waspada" : "netral",
      arti: "Baris contoh (sumber DEMO). Dashboard melabelinya sebagai data demo.",
    },
    {
      label: labelPeriode(spek),
      nilai: teksPeriode(spek, status.periode_terbaru),
      tone: status.periode_terbaru ? "data" : "netral",
    },
    {
      label: "Impor terakhir",
      nilai: status.diimpor_terakhir
        ? formatRelatif(status.diimpor_terakhir)
        : resmi
          ? "Tidak dicatat"
          : "Belum pernah",
      keterangan: status.diimpor_terakhir
        ? formatTanggal(status.diimpor_terakhir, "d MMM yyyy, HH.mm")
        : undefined,
    },
  ];
}

function unduhTemplat(spek: SpesifikasiImpor) {
  const blob = new Blob([templatCsv(kolomJenis(spek), spek.contoh)], {
    type: "text/csv;charset=utf-8",
  });
  const url = URL.createObjectURL(blob);
  const a = Object.assign(document.createElement("a"), {
    href: url,
    download: `templat-impor-${spek.jenis}.csv`,
  });
  a.click();
  URL.revokeObjectURL(url);
}

const KELAS_TH =
  "h-8 bg-secondary px-3 text-left text-[11px] font-medium tracking-wide whitespace-nowrap text-muted-foreground uppercase";
const KELAS_TD = "border-t border-border px-3 py-1.5";

/** Panel kiri: tabel tujuan, kolom, sumber yang boleh, tempat angka tampil, dan templat. */
function PanelFormat({ spek }: { spek: SpesifikasiImpor }) {
  return (
    <PanelPas judul="Format berkas" deskripsi={spek.ringkas}>
      <div className="flex flex-col gap-4 text-[13px]">
        <p>
          Mengisi tabel{" "}
          <code className="num rounded bg-secondary px-1.5 py-0.5 text-xs">
            {spek.tabel}
          </code>
          .
        </p>

        <section aria-labelledby={`kolom-${spek.jenis}`}>
          <h3
            id={`kolom-${spek.jenis}`}
            className="text-xs font-medium text-muted-foreground"
          >
            Kolom (baris 1 berkas)
          </h3>
          <ul className="mt-1.5 flex flex-col gap-1.5">
            {kolomJenis(spek).map((k) => (
              <li key={k} className="min-w-0">
                <div className="flex flex-wrap items-center gap-1.5">
                  <code className="num text-xs font-semibold text-foreground">
                    {k}
                  </code>
                  <span
                    className={cn(
                      "rounded px-1 text-[10px] font-medium uppercase",
                      spek.wajib.includes(k)
                        ? "bg-navy-800/10 text-navy-800 dark:bg-white/10 dark:text-white"
                        : "bg-secondary text-muted-foreground",
                    )}
                  >
                    {spek.wajib.includes(k) ? "wajib" : "opsional"}
                  </span>
                </div>
                {KETERANGAN_KOLOM[k] && (
                  <p className="text-xs text-muted-foreground">
                    {KETERANGAN_KOLOM[k]}
                  </p>
                )}
              </li>
            ))}
          </ul>
        </section>

        <section>
          <h3 className="text-xs font-medium text-muted-foreground">
            Sumber yang boleh
          </h3>
          <p className="mt-1">
            {spek.sumber.map(labelSumberAngka).join(" · ")}
          </p>
        </section>

        <section>
          <h3 className="text-xs font-medium text-muted-foreground">
            Angkanya tampil di
          </h3>
          <ul className="mt-1 flex flex-col gap-1">
            {spek.tampilDi.map((t) => (
              <li key={t.href + t.label}>
                <Link
                  href={t.href}
                  className="inline-flex items-start gap-1.5 text-data-700 underline-offset-4 hover:underline dark:text-data-300"
                >
                  <ExternalLink
                    className="mt-0.5 size-3.5 shrink-0"
                    aria-hidden
                  />
                  <span>{t.label}</span>
                </Link>
              </li>
            ))}
          </ul>
        </section>

        <div className="flex flex-col gap-2">
          <Button
            variant="outline"
            size="sm"
            className="self-start"
            onClick={() => unduhTemplat(spek)}
          >
            <Download /> Unduh templat CSV
          </Button>
          <p className="text-xs leading-relaxed text-muted-foreground">
            CSV UTF-8 berpemisah koma atau titik koma, atau XLSX (lembar
            pertama). Maksimal {n(MAKS_BARIS_IMPOR)} baris. Angka boleh
            berdesimal koma, tanpa pemisah ribuan. Bila menyimpan CSV dari
            Excel, format kolom tanggal sebagai Teks agar tetap YYYY-MM-DD; XLSX
            membaca sel tanggal dengan benar.
          </p>
        </div>
      </div>
    </PanelPas>
  );
}

function TabelGalat({ hasil }: { hasil: HasilValidasiImpor }) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <h3 className="text-[13px] font-medium text-defisit-ink dark:text-defisit">
        {n(hasil.galat.length)} galat
        {hasil.galat.length >= 200 ? " (200 pertama)" : ""}: perbaiki berkas
        lalu pilih ulang
      </h3>
      <div className="scrollbar-thin max-h-72 min-w-0 overflow-auto rounded-lg border border-border">
        <table
          aria-label="Galat validasi"
          className="w-full border-separate border-spacing-0 text-xs"
        >
          <thead className="sticky top-0 z-10">
            <tr>
              <th scope="col" className={cn(KELAS_TH, "w-16")}>
                Baris
              </th>
              <th scope="col" className={cn(KELAS_TH, "w-40")}>
                Kolom
              </th>
              <th scope="col" className={KELAS_TH}>
                Pesan
              </th>
            </tr>
          </thead>
          <tbody>
            {hasil.galat.map((g, i) => (
              <tr
                key={`${g.baris}-${g.kolom ?? ""}-${i}`}
                className="bg-defisit/5 align-top"
              >
                <td className={cn(KELAS_TD, "num")}>{g.baris}</td>
                <td className={cn(KELAS_TD, "num")}>
                  {g.kolom ?? (
                    <span className="text-muted-foreground">(baris)</span>
                  )}
                </td>
                <td className={cn(KELAS_TD, "break-words")}>{g.pesan}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

const teksSel = (v: NilaiPratinjau | undefined) =>
  v === null || v === undefined || v === ""
    ? "—"
    : typeof v === "number"
      ? v.toLocaleString("id-ID", { maximumFractionDigits: 6 })
      : String(v);

function TabelPratinjau({
  spek,
  hasil,
}: {
  spek: SpesifikasiImpor;
  hasil: HasilValidasiImpor;
}) {
  if (hasil.pratinjau.length === 0) return null;
  const kolom = kolomJenis(spek).filter((k) =>
    hasil.pratinjau.some((b) => k in b),
  );
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <h3 className="text-[13px] font-medium">
        Pratinjau {n(hasil.pratinjau.length)} baris pertama setelah dinormalkan
      </h3>
      <div className="scrollbar-thin max-h-80 min-w-0 overflow-auto rounded-lg border border-border">
        <table
          aria-label="Pratinjau data"
          className="w-full border-separate border-spacing-0 text-xs"
        >
          <thead className="sticky top-0 z-10">
            <tr>
              {kolom.map((k) => (
                <th key={k} scope="col" className={KELAS_TH}>
                  {k}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {hasil.pratinjau.map((b, i) => (
              <tr key={i}>
                {kolom.map((k) => (
                  <td key={k} className={cn(KELAS_TD, "num whitespace-nowrap")}>
                    {teksSel(b[k])}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

interface BerkasTerbaca {
  nama: string;
  baris: BarisBerkas[];
  kolomDiabaikan: string[];
}

/**
 * Panel kanan: pilih sumber → pilih berkas → baca di browser → POST validasi → galat atau pratinjau → POST impor.
 * Di-`key` per jenis oleh halaman, jadi berganti tab memulai dari awal.
 */
function PanelUnggah({ spek }: { spek: SpesifikasiImpor }) {
  const validasi = useValidasiImpor();
  const impor = useImporData();
  const inputRef = useRef<HTMLInputElement>(null);
  const [sumber, setSumber] = useState<SumberImpor>(spek.sumber[0]);
  const [membaca, setMembaca] = useState(false);
  const [berkas, setBerkas] = useState<BerkasTerbaca | null>(null);
  const [hasil, setHasil] = useState<HasilValidasiImpor | null>(null);
  const [galat, setGalat] = useState<string | null>(null);
  const [kunci, setKunci] = useState<string | null>(null);
  const [selesai, setSelesai] = useState<HasilImporData | null>(null);
  const idInput = `berkas-${spek.jenis}`;
  const idSumber = `sumber-${spek.jenis}`;

  const sibuk = membaca || validasi.isPending || impor.isPending;
  const permintaan = (b: BerkasTerbaca, s: SumberImpor): PermintaanImpor => ({
    sumber: s,
    nama_berkas: b.nama,
    baris: b.baris,
  });

  const ulang = () => {
    setBerkas(null);
    setHasil(null);
    setGalat(null);
    setKunci(null);
    setSelesai(null);
    validasi.reset();
    impor.reset();
  };

  async function periksa(b: BerkasTerbaca, s: SumberImpor) {
    setHasil(null);
    setGalat(null);
    setKunci(null);
    const p = permintaan(b, s);
    if (ukuranJson(p) > MAKS_BYTE_PERMINTAAN) {
      setGalat(
        `Isi berkas melebihi batas ${MAKS_BYTE_PERMINTAAN / 1024 / 1024} MB per impor. Pecah menjadi beberapa berkas.`,
      );
      return;
    }
    try {
      const h = await validasi.mutateAsync({
        jenis: spek.jenis,
        permintaan: p,
      });
      setHasil(h);
      // Satu kunci idempoten per muatan yang lolos validasi: klik ulang atau jaringan putus tidak mengimpor dua kali.
      setKunci(h.valid ? crypto.randomUUID() : null);
    } catch (err) {
      setGalat(
        pesanGalat(
          err,
          "Berkas tidak dapat divalidasi. Coba lagi beberapa saat.",
        ),
      );
    }
  }

  async function pilihBerkas(e: ChangeEvent<HTMLInputElement>) {
    const f = e.target.files?.[0];
    e.target.value = ""; // memilih berkas yang sama lagi tetap memicu onChange
    if (!f) return;
    ulang();
    setMembaca(true);
    const baca = await bacaBerkasImpor(f, spek);
    setMembaca(false);
    if (!baca.ok) {
      setGalat(baca.pesan);
      return;
    }
    const b = {
      nama: baca.namaBerkas,
      baris: baca.baris,
      kolomDiabaikan: baca.kolomDiabaikan,
    };
    setBerkas(b);
    await periksa(b, sumber);
  }

  function ubahSumber(v: string) {
    const s = v as SumberImpor;
    setSumber(s);
    // Validasi berlaku per sumber: berkas yang sudah dibaca diperiksa ulang dengan sumber baru.
    if (berkas && !selesai) void periksa(berkas, s);
  }

  async function komit() {
    if (!berkas || !hasil?.valid || !kunci) return;
    setGalat(null);
    try {
      const h = await impor.mutateAsync({
        jenis: spek.jenis,
        permintaan: permintaan(berkas, sumber),
        idempotencyKey: kunci,
      });
      setSelesai(h);
      setBerkas(null);
      setHasil(null);
      setKunci(null);
    } catch (err) {
      setGalat(pesanGalat(err, "Impor gagal. Coba lagi beberapa saat."));
    }
  }

  const bolehImpor = Boolean(
    hasil?.valid && hasil.jumlah_baris > 0 && kunci && !sibuk,
  );

  return (
    <PanelPas
      judul="Unggah & periksa"
      deskripsi="Berkas dibaca di browser lalu diperiksa server. Tidak ada yang ditulis sebelum Anda menekan Impor."
    >
      <div className="flex min-w-0 flex-col gap-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <FormField
            id={idSumber}
            label="Sumber angka"
            bantuan="Berlaku untuk seluruh baris berkas."
          >
            <Select
              value={sumber}
              onValueChange={ubahSumber}
              disabled={sibuk || !!selesai}
            >
              <SelectTrigger id={idSumber} aria-label="Sumber angka">
                <SelectValue placeholder="Pilih sumber…" />
              </SelectTrigger>
              <SelectContent>
                {spek.sumber.map((s) => (
                  <SelectItem key={s} value={s} textValue={labelSumberAngka(s)}>
                    {labelSumberAngka(s)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </FormField>
          <FormField
            id={idInput}
            label="Berkas CSV atau XLSX"
            bantuan={`Maksimal ${n(MAKS_BARIS_IMPOR)} baris, ${MAKS_BYTE_BERKAS / 1024 / 1024} MB.`}
          >
            <Input
              ref={inputRef}
              id={idInput}
              type="file"
              accept=".csv,.xlsx,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
              disabled={sibuk || !!selesai}
              onChange={pilihBerkas}
            />
          </FormField>
        </div>

        {sibuk && (
          <p
            role="status"
            className="flex items-center gap-2 text-sm text-muted-foreground"
          >
            <Loader2 className="size-4 animate-spin" aria-hidden />
            {membaca
              ? "Membaca berkas…"
              : impor.isPending
                ? "Mengimpor…"
                : "Memeriksa berkas di server…"}
          </p>
        )}

        {galat && (
          <FormAlert className="flex items-start gap-2">
            <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
            <span className="min-w-0">{galat}</span>
          </FormAlert>
        )}

        {selesai && (
          <div className="flex flex-col items-start gap-3 rounded-lg border border-normal/30 bg-normal/5 p-3">
            <p role="status" className="flex items-start gap-2 text-sm">
              <CheckCircle2
                className="mt-0.5 size-4 shrink-0 text-normal"
                aria-hidden
              />
              <span>
                {n(selesai.jumlah_baris)} baris diimpor ke{" "}
                <code className="num">{spek.tabel}</code>: {n(selesai.ditambah)}{" "}
                ditambah, {n(selesai.diperbarui)} diperbarui. Dashboard memuat
                angka baru.
              </span>
            </p>
            <Button variant="outline" size="sm" onClick={ulang}>
              <FileUp /> Impor berkas lain
            </Button>
          </div>
        )}

        {berkas && hasil && (
          <div className="flex min-w-0 flex-col gap-3">
            <div className="flex flex-wrap items-center gap-2 text-sm">
              <span className="font-medium break-all">{berkas.nama}</span>
              <span className="text-muted-foreground">
                · {n(hasil.jumlah_baris)} baris diperiksa
              </span>
              {hasil.valid ? (
                <StatusBadge tone="normal">Valid</StatusBadge>
              ) : (
                <StatusBadge tone="defisit">Tidak valid</StatusBadge>
              )}
            </div>
            <dl className="grid grid-cols-2 gap-2 sm:max-w-md">
              <div className="rounded-lg bg-secondary px-3 py-2">
                <dt className="text-xs text-muted-foreground">Akan ditambah</dt>
                <dd className="num text-lg font-semibold">
                  {n(hasil.akan_ditambah)}
                </dd>
              </div>
              <div className="rounded-lg bg-secondary px-3 py-2">
                <dt className="text-xs text-muted-foreground">
                  Akan diperbarui
                </dt>
                <dd className="num text-lg font-semibold">
                  {n(hasil.akan_diperbarui)}
                </dd>
              </div>
            </dl>
            {berkas.kolomDiabaikan.length > 0 && (
              <p className="text-xs text-muted-foreground">
                Kolom tidak dikenal, tidak dikirim:{" "}
                <span className="num">{berkas.kolomDiabaikan.join(", ")}</span>
              </p>
            )}
            {hasil.galat.length > 0 && <TabelGalat hasil={hasil} />}
            <TabelPratinjau spek={spek} hasil={hasil} />
          </div>
        )}

        {(berkas || galat) && !selesai && (
          <div className="flex flex-wrap items-center gap-2 border-t border-border pt-3">
            <Button
              variant="outline"
              disabled={sibuk}
              onClick={() => {
                ulang();
                inputRef.current?.click();
              }}
            >
              <RotateCcw /> Pilih berkas lain
            </Button>
            {berkas && (
              <SpringButton
                variant="primary"
                size="md"
                onClick={komit}
                disabled={!bolehImpor}
              >
                <Upload />
                {impor.isPending
                  ? "Mengimpor…"
                  : `Impor ${n(hasil?.jumlah_baris ?? berkas.baris.length)} baris`}
              </SpringButton>
            )}
          </div>
        )}
      </div>
    </PanelPas>
  );
}

/** Halaman `/data/impor`: satu tab per jenis data resmi; dijaga izin `sumber.kelola` di edge, sidebar, dan API. */
export function ImporDataPage() {
  useMenitIni();
  const boleh = useCan("sumber.kelola");
  const [jenis, setJenis] = useTabHalaman(JENIS_IMPOR, "inflasi");
  const ringkasan = useRingkasanImpor(boleh);
  const spek = SPESIFIKASI_IMPOR[jenis];
  const status = ringkasan.data?.find((r) => r.jenis === jenis);

  if (!boleh) {
    return (
      <HalamanPas>
        <PageHeader title="Impor data resmi" />
        <EmptyState
          icon={ShieldAlert}
          title="Tidak ada akses"
          description="Impor data resmi memerlukan izin “Mengelola sumber data dan ingesti” (sumber.kelola)."
        />
      </HalamanPas>
    );
  }

  return (
    <HalamanPas>
      <PageHeader
        title="Impor data resmi"
        description="Angka resmi tanpa crawler (BPS, BI, BAPANAS, Dinas Pangan, DJPb, BPKA) diunggah sebagai CSV atau XLSX, diperiksa, lalu diimpor."
        tabs={
          <ViewTabs
            layoutId="tab-impor-data"
            label="Jenis data resmi"
            value={jenis}
            onChange={setJenis}
            tabs={JENIS_IMPOR.map((j) => ({
              value: j,
              label: SPESIFIKASI_IMPOR[j].label,
              count: ringkasan.data?.find((r) => r.jenis === j)?.jumlah_baris,
            }))}
          />
        }
      />

      {ringkasan.isError && (
        <p
          role="alert"
          className="shrink-0 text-xs text-defisit-ink dark:text-defisit"
        >
          Status impor tidak dapat dimuat:{" "}
          {pesanGalat(ringkasan.error, "coba muat ulang halaman")}.
        </p>
      )}

      <RingkasanKeputusan
        label={`Status ${spek.label.toLowerCase()}`}
        items={itemStatusImpor(spek, status)}
      />

      <IsiPas kolom="lg:grid-cols-12">
        <div className={cn(KOLOM_PAS, "lg:col-span-4")}>
          <PanelFormat spek={spek} />
        </div>
        <div className={cn(KOLOM_PAS, "lg:col-span-8")}>
          <PanelUnggah key={jenis} spek={spek} />
        </div>
      </IsiPas>
    </HalamanPas>
  );
}
