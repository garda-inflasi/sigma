"use client";

import {
  Archive,
  CheckCircle2,
  Pencil,
  Send,
  Trash2,
  XCircle,
} from "lucide-react";
import { useState } from "react";
import { SpringButton } from "@/components/garda/spring-button";
import { AlasanDialog } from "@/components/master/alasan-dialog";
import type { Peristiwa } from "@/lib/api/kalender";
import { aksiPeristiwa } from "@/lib/kalender/aksi";
import { WAJIB_REGULASI } from "@/lib/kalender/isian";
import {
  useAjukan,
  useHakKalender,
  useHapusPeristiwa,
  useSetujui,
  useTolak,
} from "@/lib/query/kalender-hooks";

/** Setujui/Tolak. `siap` false = peninjau belum melihat perbandingan lengkap, jadi belum boleh menyetujui. */
export function TombolKeputusan({
  p,
  siap = true,
}: {
  p: Peristiwa;
  siap?: boolean;
}) {
  const { pengajuSendiri, putuskan } = aksiPeristiwa(p, useHakKalender());
  const setujui = useSetujui();
  const tolak = useTolak();
  const [dialog, setDialog] = useState(false);
  if (!putuskan) return null;
  const tanpaHukum = WAJIB_REGULASI.includes(p.kategori) && !p.regulasi;
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-2">
        <SpringButton
          variant="data"
          size="sm"
          disabled={
            pengajuSendiri || tanpaHukum || !siap || setujui.isPending
          }
          onClick={() => setujui.mutate({ id: p.id, versi: p.versi })}
        >
          <CheckCircle2 /> {setujui.isPending ? "Menyetujui…" : "Setujui"}
        </SpringButton>
        <SpringButton
          variant="outline"
          size="sm"
          disabled={pengajuSendiri || setujui.isPending}
          onClick={() => setDialog(true)}
        >
          <XCircle /> Tolak
        </SpringButton>
      </div>
      {pengajuSendiri ? (
        <p className="text-xs text-muted-foreground">
          Anda yang mengajukan usulan ini. Keputusan harus dari orang lain yang
          berhak menyetujui.
        </p>
      ) : (
        tanpaHukum && (
          <p className="text-xs text-muted-foreground">
            Belum bisa disetujui: kategori ini wajib punya dasar hukum. Tolak
            dengan alasan agar dilengkapi pengaju.
          </p>
        )
      )}
      <AlasanDialog
        open={dialog}
        onOpenChange={setDialog}
        judul={`Tolak ${p.nama}?`}
        deskripsi="Kalender tetap seperti sekarang. Alasan penolakan tampil bagi pengaju dan tercatat di riwayat."
        label="Alasan penolakan"
        tombol="Tolak usulan"
        wajib
        onKirim={(alasan) =>
          tolak.mutateAsync({ id: p.id, versi: p.versi, alasan })
        }
      />
    </div>
  );
}

/** Semua aksi satu peristiwa menurut izin dan status, untuk kaki panel detail. */
export function AksiPeristiwaPanel({
  p,
  siap,
  onUbah,
  onBuka,
  onTerhapus,
}: {
  p: Peristiwa;
  siap?: boolean;
  onUbah: (p: Peristiwa) => void;
  onBuka: (id: string) => void;
  onTerhapus: () => void;
}) {
  const hak = useHakKalender();
  const aksi = aksiPeristiwa(p, hak);
  const ajukan = useAjukan();
  const hapus = useHapusPeristiwa();
  const [dialog, setDialog] = useState(false);
  const arsip = aksi.hapus === "arsip";
  const tanpaHukum = WAJIB_REGULASI.includes(p.kategori) && !p.regulasi;
  return (
    <div className="flex w-full flex-col gap-2">
      <TombolKeputusan p={p} siap={siap} />
      <div className="flex flex-wrap gap-2 empty:hidden">
        {aksi.ajukan && (
          <SpringButton
            size="sm"
            disabled={ajukan.isPending || tanpaHukum}
            onClick={() => ajukan.mutate({ id: p.id, versi: p.versi })}
          >
            <Send /> {ajukan.isPending ? "Mengajukan…" : "Ajukan"}
          </SpringButton>
        )}
        {aksi.ubah && (
          <SpringButton variant="outline" size="sm" onClick={() => onUbah(p)}>
            <Pencil /> {aksi.ubah === "revisi" ? "Buat revisi" : "Ubah"}
          </SpringButton>
        )}
        {p.revisi_terbuka_id && (
          <SpringButton
            variant="outline"
            size="sm"
            onClick={() => onBuka(p.revisi_terbuka_id!)}
          >
            Buka revisi yang sedang berjalan
          </SpringButton>
        )}
        {aksi.hapus && (
          <SpringButton
            variant="ghost"
            size="sm"
            onClick={() => setDialog(true)}
          >
            {arsip ? <Archive /> : <Trash2 />} {arsip ? "Arsipkan" : "Hapus"}
          </SpringButton>
        )}
      </div>
      {aksi.ajukan && tanpaHukum && (
        <p className="text-xs text-muted-foreground">
          Lengkapi dasar hukum dulu: kategori ini wajib memilikinya sebelum
          diajukan.
        </p>
      )}
      {p.status === "DITOLAK" && aksi.ubah && (
        <p className="text-xs text-muted-foreground">
          Perbaiki dulu lewat Ubah; setelah disimpan statusnya kembali draf dan
          bisa diajukan lagi.
        </p>
      )}
      <AlasanDialog
        open={dialog}
        onOpenChange={setDialog}
        judul={`${arsip ? "Arsipkan" : "Hapus"} ${p.nama}?`}
        deskripsi={
          arsip
            ? "Peristiwa tidak lagi dipakai siklus model berikutnya, tetapi tetap tersimpan karena siklus lama merujuknya."
            : "Draf ini dihapus. Peristiwa yang pernah disetujui diarsipkan, bukan dihapus."
        }
        label={arsip ? "Alasan pengarsipan" : "Alasan (opsional)"}
        tombol={arsip ? "Arsipkan" : "Hapus"}
        wajib={arsip}
        onKirim={async (alasan) => {
          const h = await hapus.mutateAsync({
            id: p.id,
            versi: p.versi,
            alasan: alasan || undefined,
          });
          if (h.hasil === "DIHAPUS") onTerhapus();
        }}
      />
    </div>
  );
}
