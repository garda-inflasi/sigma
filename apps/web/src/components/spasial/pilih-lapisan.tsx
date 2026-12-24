"use client";

import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { komoditasByKode } from "@/lib/data/reference";
import { KOMODITAS_PERKIRAAN } from "@/lib/peta/neraca-perkiraan";
import type { LapisanPeta } from "@/lib/peta/perubahan-harga";
import { cn } from "@/lib/utils";

const LABEL: Record<LapisanPeta, string> = {
  harga: "Perubahan harga",
  neraca: "Neraca pasokan",
};

/** Memilih data yang mewarnai peta, dan jendela harinya bila yang dipilih perubahan harga. */
export function PilihLapisan({
  lapisan,
  onLapisan,
  jendela,
  daftarJendela,
  onJendela,
  komoditas,
  onKomoditas,
  keterangan,
}: {
  lapisan: LapisanPeta;
  onLapisan: (l: LapisanPeta) => void;
  jendela: number;
  daftarJendela: number[];
  onJendela: (h: number) => void;
  /** Terisi bila lapisan neraca memakai perkiraan per komoditas. */
  komoditas?: string;
  onKomoditas: (kode: string) => void;
  keterangan: string;
}) {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
      <Grup label="Warna peta">
        {(["harga", "neraca"] as const).map((l) => (
          <Pilihan key={l} aktif={l === lapisan} onClick={() => onLapisan(l)}>
            {LABEL[l]}
          </Pilihan>
        ))}
      </Grup>
      {lapisan === "harga" && daftarJendela.length > 0 && (
        <Grup label="Jendela perubahan harga">
          {daftarJendela.map((h) => (
            <Pilihan key={h} aktif={h === jendela} onClick={() => onJendela(h)}>
              {h} hari
            </Pilihan>
          ))}
        </Grup>
      )}
      {lapisan === "neraca" && komoditas && (
        <Select value={komoditas} onValueChange={onKomoditas}>
          <SelectTrigger size="sm" aria-label="Komoditas neraca di peta" className="w-40 text-xs md:text-xs">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {KOMODITAS_PERKIRAAN.map((k) => (
              <SelectItem key={k} value={k}>
                {komoditasByKode[k].nama}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      )}
      <p className="min-w-0 flex-1 basis-60 text-xs text-muted-foreground">
        {keterangan}
      </p>
    </div>
  );
}

function Grup({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div
      role="group"
      aria-label={label}
      className="inline-flex shrink-0 rounded-md border border-border bg-secondary/60 p-0.5"
    >
      {children}
    </div>
  );
}

function Pilihan({
  aktif,
  onClick,
  children,
}: {
  aktif: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      aria-pressed={aktif}
      onClick={onClick}
      className={cn(
        "h-7 rounded px-2.5 text-xs font-medium whitespace-nowrap transition-colors focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none",
        aktif
          ? "bg-card text-foreground shadow-ambient-xs"
          : "text-muted-foreground hover:text-foreground",
      )}
    >
      {children}
    </button>
  );
}
