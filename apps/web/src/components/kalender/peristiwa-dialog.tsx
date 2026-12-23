"use client";

import { useState } from "react";
import { FormDialog, idGalatField } from "@/components/form/form-bff";
import { FormAlert, FormField } from "@/components/form/form-field";
import { SpringButton } from "@/components/garda/spring-button";
import { Checkbox } from "@/components/ui/checkbox";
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
  JENIS_BENCANA,
  KATEGORI_KALENDER,
  KEPARAHAN,
  pesanGalatKalender,
  type Kategori,
  type Peristiwa,
} from "@/lib/api/kalender";
import { KOMODITAS } from "@/lib/data/reference";
import { skemaDariValidasi } from "@/lib/form/skema";
import { useFormBff } from "@/lib/form/use-form-bff";
import {
  WAJIB_REGULASI,
  badanBerubah,
  badanPeristiwa,
  isianAwal,
  kodeSeri,
  liburMenurutKategori,
  validasiPeristiwa,
  type IsianPeristiwa,
} from "@/lib/kalender/isian";
import {
  LABEL_KEPARAHAN,
  hurufAwal,
  metaKategori,
} from "@/lib/kalender/tampilan";
import { hariIniWib } from "@/lib/ml/forecast";
import { useSimpanPeristiwa } from "@/lib/query/kalender-hooks";
import { OPSI_KABUPATEN, PilihBanyak, PilihRegulasi, PilihSatu } from "./bagian";

const skema = skemaDariValidasi<IsianPeristiwa>((i) =>
  validasiPeristiwa(i),
);
const OPSI_KOMODITAS = KOMODITAS.map((k) => ({ value: k.kode, label: k.nama }));

/** Sasaran formulir: peristiwa yang diubah, atau kategori awal untuk peristiwa baru. */
export type SasaranPeristiwa =
  | { jenis: "ubah"; peristiwa: Peristiwa }
  | { jenis: "baru"; kategori?: Kategori };

export function PeristiwaDialog({
  sasaran,
  onClose,
  onTersimpan,
}: {
  sasaran: SasaranPeristiwa | null;
  onClose: () => void;
  onTersimpan: (p: Peristiwa) => void;
}) {
  return (
    <Dialog open={!!sasaran} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        {sasaran && (
          <Formulir
            sasaran={sasaran}
            onClose={onClose}
            onTersimpan={onTersimpan}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function Formulir({
  sasaran,
  onClose,
  onTersimpan,
}: {
  sasaran: SasaranPeristiwa;
  onClose: () => void;
  onTersimpan: (p: Peristiwa) => void;
}) {
  // Isi dan versi dibekukan saat formulir dibuka: muat ulang di latar tidak boleh menyamarkan suntingan orang lain.
  const [asal] = useState(() =>
    sasaran.jenis === "ubah" ? sasaran.peristiwa : null,
  );
  const [awal] = useState(() =>
    isianAwal(
      asal,
      hariIniWib(),
      sasaran.jenis === "baru" ? sasaran.kategori : undefined,
    ),
  );
  const [isian, setIsian] = useState(awal);
  const simpan = useSimpanPeristiwa();
  const form = useFormBff<IsianPeristiwa, Peristiwa>({
    skema,
    kirim: (n) => {
      if (!asal)
        return simpan.mutateAsync({ asal: null, badan: badanPeristiwa(n) });
      const badan = badanBerubah(awal, n);
      if (Object.keys(badan).length === 0)
        throw new Error("Belum ada yang diubah.");
      return simpan.mutateAsync({ asal, badan });
    },
    sukses: (p) => onTersimpan(p),
    petaGalat: (err) => ({ pesan: pesanGalatKalender(err) }),
  });
  const g = form.galatField;
  const set = <K extends keyof IsianPeristiwa>(k: K, v: IsianPeristiwa[K]) =>
    setIsian((s) => ({ ...s, [k]: v }));
  const aria = (k: keyof IsianPeristiwa) => ({
    "aria-invalid": !!g[k],
    "aria-describedby": g[k] ? idGalatField(k) : undefined,
  });
  const revisi = asal?.status === "DISETUJUI";
  const bencana = isian.kategori === "BENCANA";
  const liburTetap = liburMenurutKategori(isian.kategori);

  return (
    <FormDialog onKirim={form.kirimDari(() => isian)} sibuk={form.pending}>
      <DialogHeader>
        <DialogTitle>
          {!asal
            ? "Tambah peristiwa"
            : revisi
              ? `Buat revisi: ${asal.nama}`
              : `Ubah: ${asal.nama}`}
        </DialogTitle>
        <DialogDescription>
          {revisi
            ? "Peristiwa ini sudah disetujui, jadi isinya tidak ditimpa. Perubahan Anda disimpan sebagai revisi berstatus draf. Isi lama tetap berlaku sampai revisi disetujui."
            : "Disimpan sebagai draf. Ajukan setelah lengkap; model baru memakainya setelah disetujui."}
        </DialogDescription>
      </DialogHeader>
      <DialogBody>
        <div className="grid gap-4 sm:grid-cols-2">
          <FormField
            id="nama"
            label="Nama peristiwa"
            wajib
            galat={g.nama}
            className="sm:col-span-2"
          >
            <Input
              id="nama"
              value={isian.nama}
              maxLength={160}
              aria-required
              onChange={(e) => set("nama", e.target.value)}
              {...aria("nama")}
            />
          </FormField>
          <FormField
            id="kategori"
            label="Kategori"
            wajib
            bantuan={
              asal?.kategori === "BENCANA"
                ? "Kategori bencana tidak dapat diganti."
                : undefined
            }
          >
            <PilihSatu
              id="kategori"
              disabled={asal?.kategori === "BENCANA"}
              value={isian.kategori}
              onChange={(v) => set("kategori", v)}
              options={KATEGORI_KALENDER.map((k) => ({
                value: k,
                label: metaKategori(k).label,
              }))}
            />
          </FormField>
          <FormField
            id="seri_kode"
            label="Kode seri"
            galat={g.seri_kode}
            bantuan="Sama untuk peristiwa yang berulang tiap tahun, mis. MEUGANG_RAMADAN. Kosongkan untuk dibuat dari nama."
          >
            <Input
              id="seri_kode"
              value={isian.seri_kode}
              maxLength={48}
              placeholder={kodeSeri(isian.nama)}
              onChange={(e) => set("seri_kode", e.target.value.toUpperCase())}
              {...aria("seri_kode")}
            />
          </FormField>
          <FormField
            id="tanggal_mulai"
            label="Tanggal mulai"
            wajib
            galat={g.tanggal_mulai}
          >
            <DateField
              id="tanggal_mulai"
              value={isian.tanggal_mulai}
              onValueChange={(v) =>
                setIsian((s) => ({
                  ...s,
                  tanggal_mulai: v,
                  // Kebanyakan peristiwa sehari: tanggal selesai mengikuti selama belum dibedakan.
                  tanggal_selesai:
                    s.kategori !== "BENCANA" &&
                    (!s.tanggal_selesai || s.tanggal_selesai === s.tanggal_mulai)
                      ? v
                      : s.tanggal_selesai,
                }))
              }
              {...aria("tanggal_mulai")}
            />
          </FormField>
          <FormField
            id="tanggal_selesai"
            label="Tanggal selesai"
            wajib={!bencana}
            opsional={bencana}
            galat={g.tanggal_selesai}
            bantuan={
              bencana ? "Kosongkan bila masih berlangsung." : undefined
            }
          >
            <DateField
              id="tanggal_selesai"
              value={isian.tanggal_selesai}
              onValueChange={(v) => set("tanggal_selesai", v)}
              {...aria("tanggal_selesai")}
            />
          </FormField>
          <FormField
            id="diketahui_pada"
            label="Diketahui publik sejak"
            wajib
            galat={g.diketahui_pada}
            bantuan="Tanggal pengumuman. Model tidak memakai informasi ini untuk hari sebelumnya."
          >
            <DateField
              id="diketahui_pada"
              value={isian.diketahui_pada}
              onValueChange={(v) => set("diketahui_pada", v)}
              {...aria("diketahui_pada")}
            />
          </FormField>
          <FormField id="kepastian" label="Kepastian tanggal">
            <PilihSatu
              id="kepastian"
              value={isian.kepastian}
              onChange={(v) => set("kepastian", v)}
              options={[
                { value: "PERKIRAAN", label: "Perkiraan" },
                { value: "DITETAPKAN", label: "Sudah ditetapkan resmi" },
              ]}
            />
          </FormField>
          <FormField id="tanggal_hijriah" label="Tanggal Hijriah" opsional>
            <Input
              id="tanggal_hijriah"
              value={isian.tanggal_hijriah}
              maxLength={48}
              onChange={(e) => set("tanggal_hijriah", e.target.value)}
            />
          </FormField>
          <FormField id="cakupan" label="Wilayah">
            <PilihSatu
              id="cakupan"
              value={isian.cakupan}
              onChange={(v) => set("cakupan", v)}
              options={[
                { value: "PROVINSI", label: "Seluruh Aceh" },
                { value: "KABUPATEN", label: "Kabupaten/kota tertentu" },
              ]}
            />
          </FormField>
          <label className="flex min-h-9 cursor-pointer items-center gap-2 text-sm sm:col-span-2">
            <Checkbox
              checked={liburTetap ?? isian.hari_libur}
              disabled={liburTetap !== null}
              onCheckedChange={(v) => set("hari_libur", v === true)}
            />
            Hari libur resmi
          </label>
        </div>

        {isian.cakupan === "KABUPATEN" && (
          <PilihBanyak
            legenda="Kabupaten/kota"
            options={OPSI_KABUPATEN}
            value={isian.kabupaten}
            onChange={(v) => set("kabupaten", v)}
            galat={g.kabupaten}
          />
        )}

        {bencana && (
          <div className="grid gap-4 rounded-lg border border-border p-3 sm:grid-cols-2">
            <FormField id="jenis" label="Jenis bencana">
              <PilihSatu
                id="jenis"
                value={isian.jenis}
                onChange={(v) => set("jenis", v)}
                options={JENIS_BENCANA.map((j) => ({
                  value: j as string,
                  label: hurufAwal(j),
                }))}
              />
            </FormField>
            <FormField id="keparahan" label="Keparahan">
              <PilihSatu
                id="keparahan"
                value={isian.keparahan}
                onChange={(v) => set("keparahan", v)}
                options={KEPARAHAN.map((k) => ({
                  value: k,
                  label: LABEL_KEPARAHAN[k],
                }))}
              />
            </FormField>
            <FormField
              id="dampak_pasokan"
              label="Dampak pada pasokan"
              opsional
              className="sm:col-span-2"
            >
              <Textarea
                id="dampak_pasokan"
                value={isian.dampak_pasokan}
                onChange={(e) => set("dampak_pasokan", e.target.value)}
              />
            </FormField>
            <FormField
              id="sumber_data"
              label="Sumber data"
              opsional
              className="sm:col-span-2"
            >
              <Input
                id="sumber_data"
                value={isian.sumber_data}
                onChange={(e) => set("sumber_data", e.target.value)}
              />
            </FormField>
          </div>
        )}

        <PilihBanyak
          legenda="Komoditas terdampak (opsional)"
          options={OPSI_KOMODITAS}
          tambahan={asal?.komoditas}
          value={isian.komoditas}
          onChange={(v) => set("komoditas", v)}
        />

        <FormField
          id="regulasi_id"
          label="Dasar hukum"
          bantuan={
            WAJIB_REGULASI.includes(isian.kategori)
              ? "Wajib ada sebelum diajukan untuk kategori ini. Tambahkan dulu di tab Dasar hukum bila belum tersedia."
              : undefined
          }
        >
          <PilihRegulasi
            id="regulasi_id"
            value={isian.regulasi_id}
            onChange={(v) => set("regulasi_id", v)}
          />
        </FormField>
        <FormField
          id="url_sumber"
          label="Tautan sumber"
          opsional
          galat={g.url_sumber}
        >
          <Input
            id="url_sumber"
            type="url"
            value={isian.url_sumber}
            placeholder="https://"
            onChange={(e) => set("url_sumber", e.target.value)}
            {...aria("url_sumber")}
          />
        </FormField>
        <FormField id="deskripsi" label="Deskripsi" opsional>
          <Textarea
            id="deskripsi"
            value={isian.deskripsi}
            onChange={(e) => set("deskripsi", e.target.value)}
          />
        </FormField>
        <FormField
          id="catatan"
          label="Catatan"
          opsional
          bantuan="Mis. bagian yang masih perlu diperiksa."
        >
          <Textarea
            id="catatan"
            value={isian.catatan}
            onChange={(e) => set("catatan", e.target.value)}
          />
        </FormField>
      </DialogBody>
      <FormAlert>
        {form.galat?.pesan ??
          (Object.keys(g).length > 0
            ? "Periksa isian yang ditandai."
            : undefined)}
      </FormAlert>
      <DialogFooter>
        <SpringButton variant="soft" onClick={onClose} disabled={form.pending}>
          Batal
        </SpringButton>
        <SpringButton type="submit" disabled={form.pending}>
          {form.pending
            ? "Menyimpan…"
            : revisi
              ? "Simpan revisi"
              : "Simpan draf"}
        </SpringButton>
      </DialogFooter>
    </FormDialog>
  );
}
