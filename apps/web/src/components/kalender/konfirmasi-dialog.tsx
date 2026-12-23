"use client";

import { SpringButton } from "@/components/garda/spring-button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

/** Konfirmasi hapus. Galat tampil lewat toast mutasi; dialog tetap terbuka sampai berhasil atau dibatalkan. */
export function KonfirmasiDialog({
  open,
  onClose,
  judul,
  isi,
  sibuk,
  onYa,
}: {
  open: boolean;
  onClose: () => void;
  judul: string;
  isi: string;
  sibuk: boolean;
  onYa: () => void;
}) {
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{judul}</DialogTitle>
          <DialogDescription>{isi}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <SpringButton variant="soft" onClick={onClose} disabled={sibuk}>
            Batal
          </SpringButton>
          <SpringButton variant="danger" onClick={onYa} disabled={sibuk}>
            {sibuk ? "Menghapus…" : "Hapus"}
          </SpringButton>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
