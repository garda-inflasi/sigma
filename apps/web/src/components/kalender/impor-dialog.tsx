"use client";

import { Download, Loader2 } from "lucide-react";
import { useState, type ChangeEvent } from "react";
import { FormAlert, FormField } from "@/components/form/form-field";
import { SpringButton } from "@/components/garda/spring-button";
import { Button } from "@/components/ui/button";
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
import type {
  HasilImporKalender,
  PermintaanImporKalender,
} from "@/lib/api/kalender";
import {
  MAKS_BARIS_IMPOR,
  MAKS_BYTE_BERKAS,
  MAKS_BYTE_PERMINTAAN,
  bacaBerkasImpor,
  templatCsv,
  ukuranJson,
} from "@/lib/impor-data/berkas";
import { KOLOM_IMPOR } from "@/lib/kalender/isian";
import { useImporKalender } from "@/lib/query/kalender-hooks";
import { DaftarRingkas, GalatForm } from "./bagian";

/** Templat hanya berisi header: baris contoh mudah ikut terimpor sebagai peristiwa sungguhan. */
function unduhTemplat() {
  const kolom = [...KOLOM_IMPOR.wajib, ...KOLOM_IMPOR.opsional];
  const isi = templatCsv(kolom, {}).split("\r\n")[0] + "\r\n";
  const url = URL.createObjectURL(
    new Blob([isi], { type: "text/csv;charset=utf-8" }),
  );
  Object.assign(document.createElement("a"), {
    href: url,
    download: "templat-kalender-aceh.csv",
  }).click();
  URL.revokeObjectURL(url);
}

export function ImporDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        {open && <Isi onClose={onClose} />}
      </DialogContent>
    </Dialog>
  );
}

function Isi({ onClose }: { onClose: () => void }) {
  const periksa = useImporKalender();
  const simpan = useImporKalender();
  const [membaca, setMembaca] = useState(false);
  const [galatBerkas, setGalatBerkas] = useState<string | null>(null);
  const [diabaikan, setDiabaikan] = useState<string[]>([]);
  const [siap, setSiap] = useState<{
    permintaan: PermintaanImporKalender;
    hasil: HasilImporKalender;
    /** Satu kunci idempoten per berkas yang lolos: klik ulang tidak mengimpor dua kali. */
    kunci: string;
  } | null>(null);
  const sibuk = membaca || periksa.isPending || simpan.isPending;

  async function pilih(e: ChangeEvent<HTMLInputElement>) {
    const f = e.target.files?.[0];
    e.target.value = "";
    if (!f) return;
    setSiap(null);
    setGalatBerkas(null);
    setDiabaikan([]);
    periksa.reset();
    simpan.reset();
    setMembaca(true);
    const baca = await bacaBerkasImpor(f, KOLOM_IMPOR);
    setMembaca(false);
    if (!baca.ok) return setGalatBerkas(baca.pesan);
    const permintaan = { nama_berkas: baca.namaBerkas, baris: baca.baris };
    if (ukuranJson(permintaan) > MAKS_BYTE_PERMINTAAN)
      return setGalatBerkas("Isi berkas terlalu besar. Pecah menjadi beberapa berkas.");
    setDiabaikan(baca.kolomDiabaikan);
    periksa.mutate(
      { permintaan },
      {
        onSuccess: (hasil) =>
          setSiap({ permintaan, hasil, kunci: crypto.randomUUID() }),
      },
    );
  }

  const hasil = siap?.hasil;
  const boleh = !!hasil?.valid && hasil.jumlah_baris > 0 && !sibuk;

  return (
    <>
      <DialogHeader>
        <DialogTitle>Impor peristiwa</DialogTitle>
        <DialogDescription>
          Unggah CSV atau XLSX. Berkas diperiksa dulu; peristiwa yang diimpor
          masuk sebagai draf.
        </DialogDescription>
      </DialogHeader>
      <DialogBody>
        <FormField
          id="berkas-kalender"
          label="Berkas CSV atau XLSX"
          bantuan={`Maksimal ${MAKS_BARIS_IMPOR.toLocaleString("id-ID")} baris, ${MAKS_BYTE_BERKAS / 1024 / 1024} MB. Tanggal YYYY-MM-DD. Beberapa kabupaten atau komoditas dipisah titik koma.`}
        >
          <Input
            id="berkas-kalender"
            type="file"
            accept=".csv,.xlsx,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            disabled={sibuk}
            onChange={pilih}
          />
        </FormField>
        <Button
          variant="outline"
          size="sm"
          className="self-start"
          onClick={unduhTemplat}
        >
          <Download /> Unduh templat CSV
        </Button>
        {sibuk && (
          <p
            role="status"
            className="flex items-center gap-2 text-sm text-muted-foreground"
          >
            <Loader2 className="size-4 animate-spin" aria-hidden />
            {simpan.isPending ? "Mengimpor…" : "Memeriksa berkas…"}
          </p>
        )}
        <FormAlert>{galatBerkas}</FormAlert>
        <GalatForm error={periksa.error ?? simpan.error} />
        {diabaikan.length > 0 && (
          <p className="text-xs text-muted-foreground">
            Kolom tidak dikenal, tidak dikirim: {diabaikan.join(", ")}
          </p>
        )}
        {hasil && hasil.galat.length > 0 && (
          <div className="min-w-0">
            <h3 className="mb-1.5 text-[13px] font-medium text-defisit-ink dark:text-defisit">
              {hasil.galat.length} galat: perbaiki berkas lalu pilih ulang
            </h3>
            <div className="scrollbar-thin max-h-60 overflow-auto rounded-lg border border-border">
              <table aria-label="Galat impor" className="w-full text-xs">
                <thead className="bg-secondary text-left">
                  <tr>
                    <th scope="col" className="px-3 py-1.5">
                      Baris
                    </th>
                    <th scope="col" className="px-3 py-1.5">
                      Kolom
                    </th>
                    <th scope="col" className="px-3 py-1.5">
                      Pesan
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {hasil.galat.map((g, i) => (
                    <tr key={i} className="border-t border-border align-top">
                      <td className="num px-3 py-1.5">{g.baris}</td>
                      <td className="px-3 py-1.5">{g.kolom ?? "(baris)"}</td>
                      <td className="px-3 py-1.5">{g.pesan}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
        {hasil && hasil.pratinjau.length > 0 && (
          <section>
            <h3 className="mb-1.5 text-[13px] font-medium">
              Pratinjau {hasil.pratinjau.length} dari {hasil.jumlah_baris} baris
            </h3>
            <DaftarRingkas items={hasil.pratinjau} label="Pratinjau impor" />
          </section>
        )}
      </DialogBody>
      <DialogFooter>
        <SpringButton
          variant="soft"
          onClick={onClose}
          disabled={simpan.isPending}
        >
          Batal
        </SpringButton>
        <SpringButton
          disabled={!boleh}
          onClick={() =>
            siap &&
            simpan.mutate(
              { permintaan: siap.permintaan, kunci: siap.kunci },
              // Komit memvalidasi ulang: bila isi basis data berubah, galatnya ditampilkan, bukan dianggap berhasil.
              {
                onSuccess: (h) =>
                  h.valid ? onClose() : setSiap({ ...siap, hasil: h }),
              },
            )
          }
        >
          {simpan.isPending
            ? "Mengimpor…"
            : `Impor ${hasil?.jumlah_baris ?? 0} baris`}
        </SpringButton>
      </DialogFooter>
    </>
  );
}
