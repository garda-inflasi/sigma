"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Fingerprint, Loader2, Plus } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import { toast } from "sonner";
import { DialogSandi } from "@/components/akun/dialog-sandi";
import { FormAlert } from "@/components/form/form-field";
import { PanelPas } from "@/components/garda/halaman-pas";
import { Shimmer } from "@/components/garda/shimmer";
import { SpringButton } from "@/components/garda/spring-button";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { WaktuRelatif } from "@/components/waktu/waktu-relatif";
import { passkeyKlien, type Passkey } from "@/lib/api/passkey";
import { passkeyDidukung, tandaiPasskey } from "@/lib/auth/passkey";
import { formatTanggal } from "@/lib/format";
import { qk } from "@/lib/query/keys";

const pesan = (err: unknown) =>
  err instanceof Error ? err.message : "Coba lagi beberapa saat.";

function BarisPasskey({
  passkey,
  onHapus,
}: {
  passkey: Passkey;
  onHapus: () => void;
}) {
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-border bg-card px-3.5 py-3">
      <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-data-100 text-data-700 dark:bg-data-500/20 dark:text-data-300">
        <Fingerprint className="size-4" aria-hidden />
      </span>
      <div className="min-w-0 flex-1 basis-40 space-y-0.5">
        <p className="text-[13px] font-medium break-words text-foreground">
          {passkey.nama}
        </p>
        <p className="text-xs text-muted-foreground">
          Didaftarkan{" "}
          <time dateTime={passkey.dibuatPada}>
            {formatTanggal(passkey.dibuatPada, "d MMM yyyy, HH:mm")}
          </time>
          {" · "}
          {passkey.terakhirDipakai ? (
            <>
              Terakhir dipakai <WaktuRelatif waktu={passkey.terakhirDipakai} />
            </>
          ) : (
            "Belum pernah dipakai"
          )}
        </p>
      </div>
      <Button
        variant="outline"
        size="sm"
        onClick={onHapus}
        aria-label={`Hapus passkey ${passkey.nama}`}
        className="shrink-0 max-sm:h-11"
      >
        Hapus
      </Button>
    </li>
  );
}

/** Tab "Passkey": mendaftarkan sidik jari perangkat ini untuk masuk, dan mencabut perangkat yang terdaftar. */
export function TabPasskey() {
  const qc = useQueryClient();
  const { data, isPending, isError, error, refetch } = useQuery({
    queryKey: qk.passkey(),
    queryFn: passkeyKlien.daftar,
    staleTime: 0,
  });
  const [didukung, setDidukung] = useState<boolean | null>(null);
  const [dialog, setDialog] = useState(false);
  const [sandi, setSandi] = useState("");
  const [dihapus, setDihapus] = useState<Passkey | null>(null);

  useEffect(() => {
    let aktif = true;
    void passkeyDidukung().then((ya) => {
      if (aktif) setDidukung(ya);
    });
    return () => {
      aktif = false;
    };
  }, []);

  const segarkan = () => qc.invalidateQueries({ queryKey: qk.passkey() });
  const daftarkan = useMutation({
    mutationFn: passkeyKlien.daftarkan,
    onSuccess: () => {
      tandaiPasskey(true);
      tutup();
      void segarkan();
      toast.success("Passkey aktif", {
        description: "Lain kali Anda bisa masuk dengan sidik jari.",
      });
    },
  });
  const hapus = useMutation({
    mutationFn: (p: Passkey) => passkeyKlien.hapus(p.id),
    onSuccess: () => {
      if (data?.length === 1) tandaiPasskey(false);
      toast.success("Passkey dihapus");
    },
    onError: (err) =>
      toast.error("Gagal menghapus passkey", { description: pesan(err) }),
    onSettled: () => {
      setDihapus(null);
      void segarkan();
    },
  });

  function tutup() {
    setDialog(false);
    setSandi("");
    daftarkan.reset();
  }
  function kirim(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (sandi && !daftarkan.isPending) daftarkan.mutate(sandi);
  }

  return (
    <PanelPas
      judul="Masuk dengan sidik jari"
      deskripsi={
        <span className="whitespace-normal">
          Daftarkan perangkat ini supaya Anda bisa masuk dengan sidik jari,
          wajah, atau PIN perangkat, tanpa kata sandi dan kode verifikasi.
        </span>
      }
      className="rounded-xl lg:max-h-full"
    >
      <div className="max-w-2xl space-y-4">
        {isPending ? (
          <div role="status" aria-label="Memuat" className="space-y-2">
            <Shimmer className="h-16 w-full rounded-xl" />
          </div>
        ) : isError ? (
          <FormAlert className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
            <p className="min-w-0 font-medium">{pesan(error)}</p>
            <Button variant="outline" size="sm" onClick={() => void refetch()}>
              Coba lagi
            </Button>
          </FormAlert>
        ) : data.length === 0 ? (
          <p className="rounded-xl border border-dashed border-border px-4 py-6 text-center text-sm text-muted-foreground">
            Belum ada perangkat yang terdaftar.
          </p>
        ) : (
          <ul aria-label="Perangkat terdaftar" className="space-y-2">
            {data.map((p) => (
              <BarisPasskey
                key={p.id}
                passkey={p}
                onHapus={() => setDihapus(p)}
              />
            ))}
          </ul>
        )}

        {didukung === false ? (
          <p className="text-sm text-muted-foreground">
            Peramban atau perangkat ini tidak punya sensor sidik jari atau kunci
            layar yang bisa dipakai. Buka halaman ini di perangkat lain.
          </p>
        ) : (
          <SpringButton
            variant="primary"
            size="md"
            onClick={() => setDialog(true)}
            disabled={didukung === null || isPending}
            className="max-sm:h-11 max-sm:w-full"
          >
            <Plus aria-hidden /> Daftarkan perangkat ini
          </SpringButton>
        )}
        <p className="text-xs leading-relaxed text-muted-foreground">
          Sidik jari tidak pernah dikirim ke server; yang disimpan hanya kunci
          publik. Hapus perangkat yang hilang atau tidak dipakai lagi. Jangan
          daftarkan komputer bersama. Passkey ikut terhapus bila kata sandi
          diatur ulang.
        </p>
      </div>

      <DialogSandi
        open={dialog}
        onTutup={tutup}
        judul="Daftarkan perangkat ini?"
        deskripsi="Masukkan kata sandi Anda. Setelah itu perangkat meminta sidik jari, wajah, atau PIN."
        tombol="Lanjut ke sidik jari"
        sandi={sandi}
        onSandi={setSandi}
        onKirim={kirim}
        sibuk={daftarkan.isPending}
        galat={daftarkan.isError ? pesan(daftarkan.error) : null}
      />
      <AlertDialog
        open={dihapus !== null}
        onOpenChange={(v) => !v && !hapus.isPending && setDihapus(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Hapus passkey ini?</AlertDialogTitle>
            <AlertDialogDescription>
              {dihapus?.nama} tidak bisa dipakai masuk dengan sidik jari lagi.
              Sesi yang sedang berjalan tidak berakhir.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={hapus.isPending}>
              Batal
            </AlertDialogCancel>
            <AlertDialogAction
              disabled={hapus.isPending}
              onClick={(e) => {
                e.preventDefault();
                if (dihapus) hapus.mutate(dihapus);
              }}
            >
              {hapus.isPending && (
                <Loader2 className="animate-spin" aria-hidden />
              )}
              Ya, hapus
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </PanelPas>
  );
}
