"use client";

import { Fingerprint, Loader2 } from "lucide-react";
import { useRouter } from "next/navigation";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { KotakGalatAuth, useSekarang } from "@/components/auth/galat-auth";
import { SpringButton } from "@/components/garda/spring-button";
import { passkeyKlien } from "@/lib/api/passkey";
import {
  GalatPasskey,
  passkeyDidukung,
  passkeyPernahDipakai,
  tandaiPasskey,
} from "@/lib/auth/passkey";
import {
  galatAuth,
  galatLokal,
  masihMenunggu,
  masukanDariError,
  type GalatAuth,
} from "@/lib/auth/pesan-login";

/**
 * "Masuk dengan sidik jari": tampil hanya bila perangkat punya sensor atau kunci layar. Perangkat yang belum
 * didaftarkan diberi tahu cara mengaktifkannya; server menolak perangkat yang tidak terdaftar.
 */
export function MasukPasskey({ redirect }: { redirect: string }) {
  const router = useRouter();
  const [didukung, setDidukung] = useState(false);
  const [pernah, setPernah] = useState(false);
  const [sibuk, setSibuk] = useState(false);
  const [galat, setGalat] = useState<GalatAuth | null>(null);
  const sekarang = useSekarang(galat?.sampaiMs !== undefined);
  const tertahan = sekarang !== null && masihMenunggu(galat, sekarang);

  useEffect(() => {
    let aktif = true;
    void passkeyDidukung().then((ya) => {
      if (!aktif) return;
      setPernah(passkeyPernahDipakai());
      setDidukung(ya);
    });
    return () => {
      aktif = false;
    };
  }, []);

  if (!didukung) return null;

  async function masuk() {
    setSibuk(true);
    setGalat(null);
    try {
      const { tujuan } = await passkeyKlien.masuk(redirect);
      tandaiPasskey(true);
      toast.success("Berhasil masuk", {
        description: "Mengalihkan ke ruang kerja Anda…",
      });
      router.replace(tujuan);
      router.refresh();
    } catch (err) {
      setGalat(
        err instanceof GalatPasskey
          ? galatLokal(err.message)
          : galatAuth(masukanDariError(err), "passkey"),
      );
      setSibuk(false);
    }
  }

  return (
    <div className="mt-5" data-testid="masuk-passkey">
      <div className="flex items-center gap-3" role="separator">
        <span className="h-px flex-1 bg-border" />
        <span className="text-xs text-muted-foreground">atau</span>
        <span className="h-px flex-1 bg-border" />
      </div>
      <SpringButton
        variant="outline"
        size="lg"
        className="mt-5 h-11 w-full text-[15px]"
        onClick={() => void masuk()}
        disabled={sibuk || tertahan}
      >
        {sibuk ? (
          <Loader2 className="size-4 animate-spin" aria-hidden />
        ) : (
          <Fingerprint className="size-4" aria-hidden />
        )}
        {sibuk ? "Menunggu sidik jari…" : "Masuk dengan sidik jari"}
      </SpringButton>
      {galat ? (
        <div className="mt-3">
          <KotakGalatAuth galat={galat} sekarang={sekarang} />
        </div>
      ) : (
        !pernah && (
          <p className="mt-2 text-center text-xs leading-relaxed text-muted-foreground">
            Aktifkan dulu setelah masuk: Profil, tab Passkey.
          </p>
        )
      )}
    </div>
  );
}
