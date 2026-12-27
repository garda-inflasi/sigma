"use client";

import { useState } from "react";
import { FormDialog, idGalatField } from "@/components/form/form-bff";
import { FormAlert, FormField } from "@/components/form/form-field";
import { PanelGalat, pesanGalatMuat } from "@/components/garda/panel-galat";
import { Shimmer } from "@/components/garda/shimmer";
import { SpringButton } from "@/components/garda/spring-button";
import { PilihSatu } from "@/components/kalender/bagian";
import { Checkbox } from "@/components/ui/checkbox";
import { DateTimeField } from "@/components/ui/date-field";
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
import type { TugasKelola } from "@/lib/api/tugas-kelola";
import { useOptionalSession } from "@/lib/auth/session-context";
import type { MasterPasarRow } from "@/lib/data/types";
import { skemaDariValidasi } from "@/lib/form/skema";
import { useFormBff } from "@/lib/form/use-form-bff";
import { useMasterKomoditas, useMasterPasar } from "@/lib/query/hooks";
import { usePenerimaTugas, useSimpanTugas } from "@/lib/query/tugas-hooks";
import {
  bedaTugas,
  dariIsianWib,
  isianAwal,
  periksaIsian,
  type IsianTugas,
} from "@/lib/tugas/form";

type Pilihan = { value: string; label: string };

export function TugasDialog({
  sasaran,
  onClose,
}: {
  sasaran: "baru" | TugasKelola | null;
  onClose: () => void;
}) {
  return (
    <Dialog open={!!sasaran} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        {sasaran && (
          <Muat
            tugas={sasaran === "baru" ? null : sasaran}
            onClose={onClose}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

/** Form baru tampil setelah semua pilihannya ada, supaya isian lama tidak tampak kosong. */
function Muat({
  tugas,
  onClose,
}: {
  tugas: TugasKelola | null;
  onClose: () => void;
}) {
  const sesi = useOptionalSession();
  const [pasar, komoditas, penerima] = [
    useMasterPasar(),
    useMasterKomoditas(),
    usePenerimaTugas(),
  ];
  const kueri = [pasar, komoditas, penerima];
  const judul = (
    <DialogHeader>
      <DialogTitle>{tugas ? "Ubah tugas" : "Buat tugas"}</DialogTitle>
      <DialogDescription>
        {tugas
          ? "Bila sudah ada harga yang tercatat, hanya judul dan tenggat yang bisa diubah."
          : "Tiap petugas yang dipilih mendapat tugas sendiri dan diberi tahu di ponselnya."}
      </DialogDescription>
    </DialogHeader>
  );
  const gagal = kueri.find((q) => q.isError);
  if (gagal)
    return (
      <>
        {judul}
        <DialogBody>
          <PanelGalat
            judul="Pilihan tugas gagal dimuat"
            error={gagal.error}
            onCoba={() => kueri.forEach((q) => q.isError && void q.refetch())}
          />
        </DialogBody>
      </>
    );
  if (!pasar.data || !komoditas.data || !penerima.data)
    return (
      <>
        {judul}
        <DialogBody>
          <Shimmer className="h-72 rounded-lg" />
        </DialogBody>
      </>
    );
  // Tanpa kabupaten di akunnya, pengguna mengelola seluruh provinsi.
  const boleh = (p: MasterPasarRow) =>
    p.aktif && (!sesi?.kabupatenKode || p.kabupatenKode === sesi.kabupatenKode);
  return (
    <Formulir
      asal={tugas}
      onClose={onClose}
      judul={judul}
      pasar={lengkapi(
        pasar.data
          .filter(boleh)
          .map((p) => ({
            value: p.kode ?? p.id,
            label: `${p.nama} (${p.kabupaten})`,
          })),
        tugas && [{ value: tugas.pasarId, label: tugas.pasarNama }],
      )}
      komoditas={lengkapi(
        komoditas.data
          .filter((k) => k.status === "AKTIF")
          .map((k) => ({ value: k.kode, label: k.nama })),
        tugas && tugas.komoditas.map((k) => ({ value: k, label: k })),
      )}
      petugas={lengkapi(
        penerima.data.map((p) => ({ value: p.id, label: p.nama })),
        tugas && [{ value: tugas.petugasId, label: "Petugas tidak aktif" }],
      )}
    />
  );
}

/** Nilai tugas lama tetap bisa dipilih walau sudah ditutup di master data. */
function lengkapi(pilihan: Pilihan[], lama: Pilihan[] | null): Pilihan[] {
  const ada = new Set(pilihan.map((p) => p.value));
  return [...pilihan, ...(lama ?? []).filter((l) => !ada.has(l.value))];
}

function Formulir({
  asal,
  onClose,
  judul,
  pasar,
  komoditas,
  petugas,
}: {
  asal: TugasKelola | null;
  onClose: () => void;
  judul: React.ReactNode;
  pasar: Pilihan[];
  komoditas: Pilihan[];
  petugas: Pilihan[];
}) {
  const [isian, setIsian] = useState(() => isianAwal(asal));
  const [skema] = useState(() =>
    skemaDariValidasi<IsianTugas>((i) => periksaIsian(i, asal)),
  );
  const simpan = useSimpanTugas();
  const form = useFormBff<IsianTugas>({
    skema,
    kirim: (n) =>
      simpan.mutateAsync(
        asal
          ? { asal: asal.id, ubahan: bedaTugas(asal, n) }
          : {
              asal: null,
              rencana: {
                ...n,
                judul: n.judul.trim(),
                tenggat: dariIsianWib(n.tenggat) ?? "",
              },
            },
      ),
    sukses: () => onClose(),
    petaGalat: (err) => ({ pesan: pesanGalatMuat(err) }),
  });
  const g = form.galatField;
  const set = <K extends keyof IsianTugas>(k: K, v: IsianTugas[K]) =>
    setIsian((s) => ({ ...s, [k]: v }));
  const aria = (k: keyof IsianTugas) => ({
    "aria-invalid": !!g[k],
    "aria-describedby": g[k] ? idGalatField(k) : undefined,
  });

  return (
    <FormDialog onKirim={form.kirimDari(() => isian)} sibuk={form.pending}>
      {judul}
      <DialogBody>
        <div className="grid gap-4 sm:grid-cols-2">
          <FormField
            id="judul"
            label="Judul"
            wajib
            galat={g.judul}
            className="sm:col-span-2"
          >
            <Input
              id="judul"
              value={isian.judul}
              maxLength={200}
              placeholder="Survei harga pagi"
              onChange={(e) => set("judul", e.target.value)}
              {...aria("judul")}
            />
          </FormField>
          <FormField
            id="pasar_id"
            label="Pasar"
            wajib
            galat={g.pasar_id}
            className="sm:col-span-2"
          >
            <PilihSatu
              id="pasar_id"
              value={isian.pasar_id}
              onChange={(v) => set("pasar_id", v)}
              options={pasar}
              describedBy={g.pasar_id ? idGalatField("pasar_id") : undefined}
            />
          </FormField>
          <FormField id="tipe" label="Tipe harga">
            <PilihSatu
              id="tipe"
              value={isian.tipe}
              onChange={(v) => set("tipe", v)}
              options={[
                { value: "KONSUMEN", label: "Konsumen (eceran)" },
                { value: "PRODUSEN", label: "Produsen" },
              ]}
            />
          </FormField>
          <FormField id="tenggat" label="Tenggat (WIB)" wajib galat={g.tenggat}>
            <DateTimeField
              id="tenggat"
              value={isian.tenggat}
              onValueChange={(v) => set("tenggat", v)}
              {...aria("tenggat")}
            />
          </FormField>
          {asal ? (
            <FormField
              id="petugas_ids"
              label="Petugas"
              className="sm:col-span-2"
            >
              <PilihSatu
                id="petugas_ids"
                value={isian.petugas_ids[0] ?? ""}
                onChange={(v) => set("petugas_ids", [v])}
                options={petugas}
              />
            </FormField>
          ) : (
            <PilihBanyak
              id="petugas_ids"
              label="Petugas"
              pilihan={petugas}
              nilai={isian.petugas_ids}
              onUbah={(v) => set("petugas_ids", v)}
              galat={g.petugas_ids}
              kosong="Belum ada petugas aktif di wilayah Anda."
            />
          )}
          <PilihBanyak
            id="komoditas"
            label="Komoditas"
            pilihan={komoditas}
            nilai={isian.komoditas}
            onUbah={(v) => set("komoditas", v)}
            galat={g.komoditas}
            kosong="Belum ada komoditas aktif."
          />
        </div>
      </DialogBody>
      <FormAlert>{form.galat?.pesan}</FormAlert>
      <DialogFooter>
        <SpringButton variant="soft" onClick={onClose} disabled={form.pending}>
          Batal
        </SpringButton>
        <SpringButton type="submit" disabled={form.pending}>
          {form.pending ? "Menyimpan…" : asal ? "Simpan" : "Buat tugas"}
        </SpringButton>
      </DialogFooter>
    </FormDialog>
  );
}

function PilihBanyak({
  id,
  label,
  pilihan,
  nilai,
  onUbah,
  galat,
  kosong,
}: {
  id: string;
  label: string;
  pilihan: Pilihan[];
  nilai: string[];
  onUbah: (v: string[]) => void;
  galat?: string;
  kosong: string;
}) {
  const semua = pilihan.length > 0 && nilai.length === pilihan.length;
  return (
    <FormField
      id={id}
      label={`${label} (${nilai.length} dipilih)`}
      wajib
      galat={galat}
      className="sm:col-span-2"
    >
      <div
        id={id}
        role="group"
        aria-label={label}
        aria-describedby={galat ? idGalatField(id) : undefined}
        tabIndex={-1}
        className="scrollbar-thin max-h-44 overflow-y-auto rounded-md border p-2"
      >
        {pilihan.length === 0 && (
          <p className="p-1 text-[13px] text-muted-foreground">{kosong}</p>
        )}
        {pilihan.length > 1 && (
          <Butir
            label={`Pilih semua (${pilihan.length})`}
            terpilih={semua}
            onUbah={(v) => onUbah(v ? pilihan.map((p) => p.value) : [])}
          />
        )}
        <div className="grid sm:grid-cols-2">
          {pilihan.map((p) => (
            <Butir
              key={p.value}
              label={p.label}
              terpilih={nilai.includes(p.value)}
              onUbah={(v) =>
                onUbah(
                  v ? [...nilai, p.value] : nilai.filter((n) => n !== p.value),
                )
              }
            />
          ))}
        </div>
      </div>
    </FormField>
  );
}

function Butir({
  label,
  terpilih,
  onUbah,
}: {
  label: string;
  terpilih: boolean;
  onUbah: (v: boolean) => void;
}) {
  return (
    <label className="flex min-h-8 cursor-pointer items-center gap-2 rounded px-1 text-[13px] hover:bg-muted/60">
      <Checkbox
        checked={terpilih}
        onCheckedChange={(v) => onUbah(v === true)}
      />
      <span className="min-w-0 truncate">{label}</span>
    </label>
  );
}
