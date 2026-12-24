"use client";

import { Siren } from "lucide-react";
import { Switch } from "radix-ui";
import {
  aturPeringatanTampil,
  usePeringatanTampil,
} from "@/lib/ews/tampil-peringatan";
import { cn } from "@/lib/utils";

/**
 * Sakelar spanduk dan popup peringatan di browser ini (cookie). Lonceng, halaman /ews, dan status peringatan di server
 * tidak berubah.
 */
export function SakelarPeringatan() {
  const tampil = usePeringatanTampil();
  return (
    <span
      className="inline-flex h-8 shrink-0 items-center gap-1.5"
      title={
        tampil
          ? "Spanduk dan popup peringatan tampil. Klik untuk mematikan di browser ini."
          : "Spanduk dan popup peringatan mati di browser ini. Peringatan tetap ada di lonceng dan halaman Peringatan dini."
      }
    >
      <Siren
        aria-hidden
        strokeWidth={1.75}
        className={cn(
          "hidden size-4 sm:block",
          tampil ? "text-kritis" : "text-muted-foreground",
        )}
      />
      <Switch.Root
        checked={tampil}
        onCheckedChange={aturPeringatanTampil}
        aria-label="Tampilkan spanduk dan popup peringatan"
        className="relative inline-flex h-5 w-9 shrink-0 items-center rounded-full bg-mist-400 transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 data-[state=checked]:bg-primary"
      >
        <Switch.Thumb className="block size-4 translate-x-0.5 rounded-full bg-white shadow-sm transition-transform data-[state=checked]:translate-x-[18px]" />
      </Switch.Root>
    </span>
  );
}
