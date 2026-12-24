"use client";

import { History } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { DateField } from "@/components/ui/date-field";
import {
  Dialog,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import { useTriggerCrawler } from "@/lib/query/hooks";

/** Sumber yang riwayatnya diunduh lewat halaman ini, dengan hari pertama yang diterbitkannya. */
const SUMBER_BACKFILL = [
  { kode: "DJPK", nama: "DJPK (APBD)", sejak: "2011-01-01" },
  { kode: "SP2KP", nama: "SP2KP Kemendag", sejak: "2024-01-01" },
  { kode: "PIHPS", nama: "PIHPS Bank Indonesia", sejak: "2023-01-01" },
] as const;

/** Tombol dan dialog backfill penuh (khusus superadmin; API menolak peran lain). */
export function DialogBackfill({ berjalan }: { berjalan: boolean }) {
  const [buka, setBuka] = useState(false);
  const [sumber, setSumber] = useState<string[]>([]);
  const [dari, setDari] = useState("");
  const picu = useTriggerCrawler();

  const jalankan = () =>
    picu.mutate(
      { sumber, mode: "full_backfill", ...(dari ? { from: dari } : {}) },
      { onSuccess: () => setBuka(false) },
    );

  return (
    <Dialog open={buka} onOpenChange={setBuka}>
      <DialogTrigger asChild>
        <Button
          size="sm"
          variant="outline"
          disabled={berjalan}
          title={berjalan ? "Backfill sedang berjalan" : "Unduh seluruh riwayat DJPK, SP2KP, atau PIHPS"}
        >
          <History className="size-3.5 mr-1.5" />
          {berjalan ? "Backfill berjalan…" : "Backfill riwayat"}
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Backfill riwayat</DialogTitle>
          <DialogDescription>
            Mengunduh seluruh riwayat sumber secara bertahap. Bisa berjalan berjam-jam; bila terputus, jalankan lagi
            untuk melanjutkan dari potongan terakhir.
          </DialogDescription>
        </DialogHeader>
        <DialogBody className="space-y-4">
          <fieldset className="space-y-2">
            <legend className="text-sm font-medium">Sumber</legend>
            {SUMBER_BACKFILL.map((s) => (
              <label key={s.kode} className="flex items-center gap-2 text-sm">
                <Checkbox
                  checked={sumber.includes(s.kode)}
                  onCheckedChange={(v) =>
                    setSumber((lama) =>
                      v === true ? [...lama, s.kode] : lama.filter((k) => k !== s.kode),
                    )
                  }
                />
                {s.nama}
                <span className="text-xs text-muted-foreground">sejak {s.sejak.slice(0, 4)}</span>
              </label>
            ))}
          </fieldset>
          <div className="space-y-1.5">
            <label htmlFor="backfill-dari" className="text-sm font-medium">
              Mulai tanggal
            </label>
            <DateField id="backfill-dari" value={dari} onValueChange={setDari} min="2011-01-01" />
            <p className="text-xs text-muted-foreground">Kosongkan untuk mulai dari awal riwayat tiap sumber.</p>
          </div>
        </DialogBody>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="outline">Batal</Button>
          </DialogClose>
          <Button disabled={sumber.length === 0 || picu.isPending} onClick={jalankan}>
            Mulai backfill
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
