"use client";

import { Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import { FormField } from "@/components/form/form-field";
import { SpringButton } from "@/components/garda/spring-button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { useSalinTahun } from "@/lib/query/kalender-hooks";
import { DaftarRingkas, GalatForm, PilihSatu, opsiTahun } from "./bagian";

/** Menyalin peristiwa berulang menjadi draf tahun berikutnya; selalu dipratinjau dulu. */
export function SalinTahunDialog({
  dari,
  onClose,
}: {
  /** Tahun asal awal; null = tertutup. */
  dari: number | null;
  onClose: () => void;
}) {
  return (
    <Dialog open={dari !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        {dari !== null && <Isi awal={dari} onClose={onClose} />}
      </DialogContent>
    </Dialog>
  );
}

function Isi({ awal, onClose }: { awal: number; onClose: () => void }) {
  const [dari, setDari] = useState(awal);
  const { mutate: periksa, ...pratinjau } = useSalinTahun();
  const simpan = useSalinTahun();
  useEffect(() => periksa({ dari, pratinjau: true }), [dari, periksa]);
  const hasil = pratinjau.data?.tahun === dari + 1 ? pratinjau.data : undefined;
  const jumlah = hasil?.dibuat.length ?? 0;

  return (
    <>
      <DialogHeader>
        <DialogTitle>Salin ke tahun berikutnya</DialogTitle>
        <DialogDescription>
          Tanggal Masehi tetap disalin apa adanya; tanggal Hijriah dihitung
          sebagai perkiraan. Libur daerah, cuti bersama, dan bencana tidak
          disalin karena ditetapkan tiap tahun. Hasilnya draf yang masih perlu
          diajukan.
        </DialogDescription>
      </DialogHeader>
      <DialogBody>
        <FormField id="dari-tahun" label="Salin dari tahun">
          <PilihSatu
            id="dari-tahun"
            value={String(dari)}
            onChange={(v) => setDari(Number(v))}
            options={opsiTahun()}
            disabled={simpan.isPending}
          />
        </FormField>
        {pratinjau.isPending && (
          <p
            role="status"
            className="flex items-center gap-2 text-sm text-muted-foreground"
          >
            <Loader2 className="size-4 animate-spin" aria-hidden /> Menyusun
            pratinjau…
          </p>
        )}
        <GalatForm error={pratinjau.error ?? simpan.error} />
        {hasil && (
          <>
            <section>
              <h3 className="mb-1.5 text-[13px] font-medium">
                {jumlah} draf akan dibuat untuk {hasil.tahun}
              </h3>
              <DaftarRingkas
                items={hasil.dibuat}
                label="Draf yang akan dibuat"
              />
            </section>
            {hasil.dilewati.length > 0 && (
              <section>
                <h3 className="mb-1.5 text-[13px] font-medium">
                  {hasil.dilewati.length} dilewati
                </h3>
                <ul className="flex flex-col gap-1 text-[13px] text-muted-foreground">
                  {hasil.dilewati.map((d) => (
                    <li key={d.kode}>
                      <span className="text-foreground">{d.nama}</span>:{" "}
                      {d.alasan}
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </>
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
          disabled={jumlah === 0 || simpan.isPending}
          onClick={() =>
            simpan.mutate({ dari, pratinjau: false }, { onSuccess: onClose })
          }
        >
          {simpan.isPending ? "Menyalin…" : `Buat ${jumlah} draf`}
        </SpringButton>
      </DialogFooter>
    </>
  );
}
