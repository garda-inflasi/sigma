"use client";

import { hrefHalaman } from "@/lib/rute/halaman";
import { FileUp } from "lucide-react";
import Link from "next/link";
import type { JenisImpor } from "@/lib/api/impor-data";
import { useCan } from "@/lib/auth/session-context";
import { cn } from "@/lib/utils";

/** Alamat halaman impor data resmi, langsung ke tab jenisnya. */
export const hrefImpor = (jenis: JenisImpor) =>
  hrefHalaman("/data/impor", { tab: jenis });

/**
 * Tautan "Impor data resmi" untuk keadaan kosong yang menunggu angka resmi. Hanya tampil bagi pemegang izin
 * `sumber.kelola`; peran lain tidak melihat apa pun (halamannya pun tertutup bagi mereka).
 */
export function TautanImpor({
  jenis,
  children = "Impor data resmi",
  className,
}: {
  jenis: JenisImpor;
  children?: React.ReactNode;
  className?: string;
}) {
  const boleh = useCan("sumber.kelola");
  if (!boleh) return null;
  return (
    <Link
      href={hrefImpor(jenis)}
      className={cn(
        "inline-flex items-center gap-1.5 text-[13px] font-medium text-data-700 underline-offset-4 hover:underline dark:text-data-300",
        className,
      )}
    >
      <FileUp className="size-3.5" aria-hidden />
      {children}
    </Link>
  );
}
