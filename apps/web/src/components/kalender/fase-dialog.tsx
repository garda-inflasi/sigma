"use client";

import { useState } from "react";
import { FormDialog, idGalatField } from "@/components/form/form-bff";
import { FormAlert, FormField } from "@/components/form/form-field";
import { SpringButton } from "@/components/garda/spring-button";
import { DateField } from "@/components/ui/date-field";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Textarea } from "@/components/ui/textarea";
import {
  FASE_BENCANA,
  pesanGalatKalender,
  type Bencana,
  type Fase,
  type NamaFase,
} from "@/lib/api/kalender";
import { skemaDariValidasi } from "@/lib/form/skema";
import { useFormBff } from "@/lib/form/use-form-bff";
import { tambahHari } from "@/lib/kalender/kisi";
import { META_FASE, teksRentang } from "@/lib/kalender/tampilan";
import { hariIniWib } from "@/lib/ml/forecast";
import {
  usePerpanjangFase,
  useTambahFase,
  useUbahFase,
} from "@/lib/query/kalender-hooks";
import { OPSI_KABUPATEN, PilihBanyak, PilihRegulasi, PilihSatu } from "./bagian";

export type SasaranFase =
  | { aksi: "tambah"; bencana: Bencana }
  | { aksi: "perpanjang" | "tutup" | "lengkapi"; fase: Fase };

interface Isian {
  kabupaten: string[];
  fase: NamaFase;
  mulai: string;
  selesai: string;
  diketahui_pada: string;
  regulasi_id: string;
  catatan: string;
}

const TEKS = {
  tambah: {
    judul: "Tambah fase",
    tombol: "Tambah fase",
    isi: "Fase dicatat per kabupaten/kota dan tidak boleh bertumpuk tanggalnya.",
  },
  perpanjang: {
    judul: "Perpanjang fase",
    tombol: "Perpanjang",
    isi: "Perpanjangan dicatat sebagai baris baru. Tanggal lama tidak diubah, jadi riwayat keputusannya tetap utuh.",
  },
  tutup: {
    judul: "Tutup fase",
    tombol: "Tutup fase",
    isi: "Isi tanggal terakhir fase ini berlaku.",
  },
  lengkapi: {
    judul: "Lengkapi fase",
    tombol: "Simpan",
    isi: "Lengkapi dasar hukum atau catatan. Untuk menambah waktu, pakai Perpanjang.",
  },
} as const;

const validasi = (s: SasaranFase) =>
  skemaDariValidasi<Isian>((i) => {
    const batas =
      s.aksi === "perpanjang"
        ? tambahHari(s.fase.selesai ?? s.fase.mulai, 1)
        : i.mulai;
    return {
      kabupaten:
        s.aksi === "tambah" && i.kabupaten.length === 0
          ? "Pilih paling sedikit satu kabupaten/kota."
          : undefined,
      mulai: i.mulai ? undefined : "Tanggal mulai wajib diisi.",
      selesai: !i.selesai
        ? s.aksi === "perpanjang" || s.aksi === "tutup"
          ? "Tanggal selesai wajib diisi."
          : undefined
        : s.aksi !== "lengkapi" && batas && i.selesai < batas
          ? s.aksi === "perpanjang"
            ? "Harus sesudah tanggal selesai yang lama."
            : "Tidak boleh sebelum tanggal mulai."
          : s.aksi === "tutup" && s.fase.selesai && i.selesai > s.fase.selesai
            ? "Tidak boleh melewati tanggal selesai sekarang. Untuk menambah waktu, pakai Perpanjang."
            : undefined,
      // API mempertahankan nilai lama bila dikosongkan; jangan sampai tampak tersimpan.
      regulasi_id:
        (s.aksi === "tutup" || s.aksi === "lengkapi") &&
        s.fase.regulasi &&
        !i.regulasi_id
          ? "Dasar hukum fase hanya dapat diganti, tidak dapat dikosongkan."
          : undefined,
      diketahui_pada: !i.diketahui_pada
        ? "Isi kapan keputusan ini diumumkan."
        : i.diketahui_pada > hariIniWib()
          ? "Tidak boleh di masa depan: isi tanggal diumumkan."
          : undefined,
    };
  });

export function FaseDialog({
  sasaran,
  onClose,
}: {
  sasaran: SasaranFase | null;
  onClose: () => void;
}) {
  return (
    <Dialog open={!!sasaran} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        {sasaran && <Formulir awal={sasaran} onClose={onClose} />}
      </DialogContent>
    </Dialog>
  );
}

function Formulir({
  awal,
  onClose,
}: {
  awal: SasaranFase;
  onClose: () => void;
}) {
  const [sasaran] = useState(awal);
  const tambah = sasaran.aksi === "tambah";
  const fase = sasaran.aksi === "tambah" ? null : sasaran.fase;
  const perpanjang = sasaran.aksi === "perpanjang";
  const [isian, setIsian] = useState<Isian>(() => ({
    kabupaten:
      sasaran.aksi === "tambah"
        ? sasaran.bencana.kabupaten.map((k) => k.kode)
        : [],
    fase: fase?.fase ?? "TANGGAP_DARURAT",
    mulai:
      fase?.mulai ??
      (sasaran.aksi === "tambah" ? sasaran.bencana.tanggal_mulai : ""),
    selesai: sasaran.aksi === "lengkapi" ? (fase?.selesai ?? "") : "",
    diketahui_pada: hariIniWib(),
    // Keputusan perpanjangan punya nomor sendiri; jangan mewarisi yang lama diam-diam.
    regulasi_id: perpanjang ? "" : (fase?.regulasi?.id ?? ""),
    catatan: perpanjang ? "" : (fase?.catatan ?? ""),
  }));
  const [skema] = useState(() => validasi(awal));
  const kirimTambah = useTambahFase();
  const kirimUbah = useUbahFase();
  const kirimPerpanjang = usePerpanjangFase();
  const form = useFormBff<Isian>({
    skema,
    kirim: (n): Promise<unknown> => {
      const umum = {
        regulasi_id: n.regulasi_id || null,
        catatan: n.catatan.trim(),
      };
      if (sasaran.aksi === "tambah")
        return kirimTambah.mutateAsync({
          bencanaId: sasaran.bencana.id,
          badan: { ...n, ...umum, selesai: n.selesai || null },
        });
      if (sasaran.aksi === "perpanjang")
        return kirimPerpanjang.mutateAsync({
          id: sasaran.fase.id,
          badan: {
            ...umum,
            selesai: n.selesai,
            diketahui_pada: n.diketahui_pada,
          },
        });
      return kirimUbah.mutateAsync({
        id: sasaran.fase.id,
        badan: {
          ...umum,
          versi: sasaran.fase.versi,
          ...(sasaran.aksi === "tutup" ? { selesai: n.selesai } : {}),
        },
      });
    },
    sukses: () => onClose(),
    petaGalat: (err) => ({ pesan: pesanGalatKalender(err) }),
  });
  const g = form.galatField;
  const set = <K extends keyof Isian>(k: K, v: Isian[K]) =>
    setIsian((s) => ({ ...s, [k]: v }));
  const tanggal = (k: "mulai" | "selesai" | "diketahui_pada") => ({
    id: k,
    value: isian[k],
    onValueChange: (v: string) => set(k, v),
    "aria-invalid": !!g[k],
    "aria-describedby": g[k] ? idGalatField(k) : undefined,
  });
  const teks = TEKS[sasaran.aksi];

  return (
    <FormDialog onKirim={form.kirimDari(() => isian)} sibuk={form.pending}>
      <DialogHeader>
        <DialogTitle>{teks.judul}</DialogTitle>
        <DialogDescription>{teks.isi}</DialogDescription>
      </DialogHeader>
      <DialogBody>
        {fase && (
          <p className="rounded-lg bg-secondary px-3 py-2 text-[13px]">
            <span className="font-medium">{fase.kabupaten.nama}</span>:{" "}
            {META_FASE[fase.fase].label},{" "}
            <span className="num">{teksRentang(fase.mulai, fase.selesai)}</span>
          </p>
        )}
        {sasaran.aksi === "tambah" && (
          <PilihBanyak
            legenda="Kabupaten/kota"
            options={OPSI_KABUPATEN}
            value={isian.kabupaten}
            onChange={(v) => set("kabupaten", v)}
            galat={g.kabupaten}
          />
        )}
        <div className="grid gap-4 sm:grid-cols-2">
          {tambah && (
            <>
              <FormField id="fase" label="Fase">
                <PilihSatu
                  id="fase"
                  value={isian.fase}
                  onChange={(v) => set("fase", v)}
                  options={FASE_BENCANA.map((f) => ({
                    value: f,
                    label: META_FASE[f].label,
                  }))}
                />
              </FormField>
              <FormField id="mulai" label="Mulai" wajib galat={g.mulai}>
                <DateField {...tanggal("mulai")} />
              </FormField>
            </>
          )}
          {sasaran.aksi !== "lengkapi" && (
            <FormField
              id="selesai"
              label={perpanjang ? "Diperpanjang sampai" : "Selesai"}
              wajib={!tambah}
              opsional={tambah}
              galat={g.selesai}
              bantuan={tambah ? "Kosongkan bila belum ditentukan." : undefined}
            >
              <DateField {...tanggal("selesai")} />
            </FormField>
          )}
          {(tambah || perpanjang) && (
            <FormField
              id="diketahui_pada"
              label="Diumumkan pada"
              wajib
              galat={g.diketahui_pada}
              bantuan="Model baru mengetahui keputusan ini sejak tanggal tersebut."
            >
              <DateField {...tanggal("diketahui_pada")} />
            </FormField>
          )}
        </div>
        <FormField
          id="regulasi_id"
          label="Dasar hukum"
          galat={g.regulasi_id}
        >
          <PilihRegulasi
            id="regulasi_id"
            value={isian.regulasi_id}
            onChange={(v) => set("regulasi_id", v)}
          />
        </FormField>
        <FormField id="catatan" label="Catatan" opsional>
          <Textarea
            id="catatan"
            value={isian.catatan}
            onChange={(e) => set("catatan", e.target.value)}
          />
        </FormField>
      </DialogBody>
      <FormAlert>{form.galat?.pesan}</FormAlert>
      <DialogFooter>
        <SpringButton variant="soft" onClick={onClose} disabled={form.pending}>
          Batal
        </SpringButton>
        <SpringButton type="submit" disabled={form.pending}>
          {form.pending ? "Menyimpan…" : teks.tombol}
        </SpringButton>
      </DialogFooter>
    </FormDialog>
  );
}
