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
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import {
  JENIS_REGULASI,
  STATUS_REGULASI,
  pesanGalatKalender,
  type Regulasi,
} from "@/lib/api/kalender";
import { skemaDariValidasi } from "@/lib/form/skema";
import { useFormBff } from "@/lib/form/use-form-bff";
import {
  META_STATUS_REGULASI,
  labelJenisRegulasi,
  namaRegulasi,
  urlAman,
} from "@/lib/kalender/tampilan";
import { useRegulasi, useSimpanRegulasi } from "@/lib/query/kalender-hooks";
import { PilihSatu, tahunIni } from "./bagian";

const awalRegulasi = (r: Regulasi | null) => ({
  jenis: r?.jenis ?? ("KEPGUB" as Regulasi["jenis"]),
  nomor: r?.nomor ?? "",
  tahun: String(r?.tahun ?? tahunIni()),
  tentang: r?.tentang ?? "",
  tanggal_penetapan: r?.tanggal_penetapan ?? "",
  tanggal_berlaku: r?.tanggal_berlaku ?? "",
  url_sumber: r?.url_sumber ?? "",
  status: r?.status ?? ("BERLAKU" as Regulasi["status"]),
  pengganti_id: r?.pengganti_id ?? "",
  catatan: r?.catatan ?? "",
});
type Isian = ReturnType<typeof awalRegulasi>;

const skema = skemaDariValidasi<Isian>((i) => {
  const tahun = Number(i.tahun);
  return {
    nomor: i.nomor.trim() ? undefined : "Nomor wajib diisi.",
    tentang: i.tentang.trim() ? undefined : "Isi tentang apa peraturan ini.",
    tahun:
      /^\d{4}$/.test(i.tahun) && tahun >= 1945 && tahun <= 2100
        ? undefined
        : "Tahun 4 angka, 1945 sampai 2100.",
    url_sumber:
      i.url_sumber.trim() && !urlAman(i.url_sumber)
        ? "Tautan harus diawali http:// atau https://."
        : undefined,
  };
});

export function RegulasiDialog({
  sasaran,
  onClose,
}: {
  sasaran: "baru" | Regulasi | null;
  onClose: () => void;
}) {
  return (
    <Dialog open={!!sasaran} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        {sasaran && (
          <Formulir
            regulasi={sasaran === "baru" ? null : sasaran}
            onClose={onClose}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function Formulir({
  regulasi,
  onClose,
}: {
  regulasi: Regulasi | null;
  onClose: () => void;
}) {
  const [asal] = useState(regulasi);
  const [isian, setIsian] = useState(() => awalRegulasi(regulasi));
  const { data: semua } = useRegulasi();
  const simpan = useSimpanRegulasi();
  const form = useFormBff<Isian>({
    skema,
    kirim: (n) =>
      simpan.mutateAsync({
        asal,
        badan: {
          jenis: n.jenis,
          nomor: n.nomor.trim(),
          tahun: Number(n.tahun),
          tentang: n.tentang.trim(),
          tanggal_penetapan: n.tanggal_penetapan || null,
          tanggal_berlaku: n.tanggal_berlaku || null,
          url_sumber: n.url_sumber.trim() || null,
          status: n.status,
          pengganti_id: n.pengganti_id || null,
          catatan: n.catatan.trim(),
        },
      }),
    sukses: () => onClose(),
    petaGalat: (err) => ({ pesan: pesanGalatKalender(err) }),
  });
  const g = form.galatField;
  const set = <K extends keyof Isian>(k: K, v: Isian[K]) =>
    setIsian((s) => ({ ...s, [k]: v }));
  const teks = (k: "nomor" | "tahun" | "url_sumber") => ({
    id: k,
    value: isian[k],
    onChange: (e: { target: { value: string } }) => set(k, e.target.value),
    "aria-invalid": !!g[k],
    "aria-describedby": g[k] ? idGalatField(k) : undefined,
  });

  return (
    <FormDialog onKirim={form.kirimDari(() => isian)} sibuk={form.pending}>
      <DialogHeader>
        <DialogTitle>
          {asal ? "Ubah dasar hukum" : "Tambah dasar hukum"}
        </DialogTitle>
        <DialogDescription>
          Salin nomor dan judul dari dokumen aslinya. Bila hanya dari
          pemberitaan, tulis di catatan.
        </DialogDescription>
      </DialogHeader>
      <DialogBody>
        <div className="grid gap-4 sm:grid-cols-2">
          <FormField id="jenis" label="Jenis">
            <PilihSatu
              id="jenis"
              value={isian.jenis}
              onChange={(v) => set("jenis", v)}
              options={JENIS_REGULASI.map((j) => ({
                value: j,
                label: labelJenisRegulasi(j),
              }))}
            />
          </FormField>
          <FormField id="tahun" label="Tahun" wajib galat={g.tahun}>
            <Input inputMode="numeric" maxLength={4} {...teks("tahun")} />
          </FormField>
          <FormField
            id="nomor"
            label="Nomor"
            wajib
            galat={g.nomor}
            className="sm:col-span-2"
          >
            <Input maxLength={120} {...teks("nomor")} />
          </FormField>
          <FormField
            id="tentang"
            label="Tentang"
            wajib
            galat={g.tentang}
            className="sm:col-span-2"
          >
            <Textarea
              id="tentang"
              value={isian.tentang}
              onChange={(e) => set("tentang", e.target.value)}
              aria-invalid={!!g.tentang}
              aria-describedby={g.tentang ? idGalatField("tentang") : undefined}
            />
          </FormField>
          <FormField id="tanggal_penetapan" label="Tanggal penetapan" opsional>
            <DateField
              id="tanggal_penetapan"
              value={isian.tanggal_penetapan}
              onValueChange={(v) => set("tanggal_penetapan", v)}
            />
          </FormField>
          <FormField id="tanggal_berlaku" label="Tanggal berlaku" opsional>
            <DateField
              id="tanggal_berlaku"
              value={isian.tanggal_berlaku}
              onValueChange={(v) => set("tanggal_berlaku", v)}
            />
          </FormField>
          <FormField id="status" label="Status">
            <PilihSatu
              id="status"
              value={isian.status}
              onChange={(v) => set("status", v)}
              options={STATUS_REGULASI.map((s) => ({
                value: s,
                label: META_STATUS_REGULASI[s].label,
              }))}
            />
          </FormField>
          <FormField id="pengganti_id" label="Diubah/diganti oleh">
            <PilihSatu
              id="pengganti_id"
              value={isian.pengganti_id || "__tanpa"}
              onChange={(v) => set("pengganti_id", v === "__tanpa" ? "" : v)}
              options={[
                { value: "__tanpa", label: "Tidak ada" },
                ...(semua ?? [])
                  .filter((r) => r.id !== asal?.id)
                  .map((r) => ({ value: r.id, label: namaRegulasi(r) })),
              ]}
            />
          </FormField>
        </div>
        <FormField
          id="url_sumber"
          label="Tautan sumber"
          opsional
          galat={g.url_sumber}
        >
          <Input type="url" placeholder="https://" {...teks("url_sumber")} />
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
          {form.pending ? "Menyimpan…" : "Simpan"}
        </SpringButton>
      </DialogFooter>
    </FormDialog>
  );
}
