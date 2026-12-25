import { redirect } from "next/navigation";
import { LapanganDitutup } from "@/components/lapangan/lapangan-ditutup";
import { FieldShell } from "@/components/lapangan/field-shell";
import { getSession } from "@/lib/auth/session";

export const metadata = { title: "Lapangan" };

export default async function LapanganLayout({ children }: { children: React.ReactNode }) {
  const user = await getSession();
  if (!user) redirect("/masuk?lanjut=/lapangan/input");
  // Input lapangan pindah ke aplikasi mobile. `LAPANGAN_WEB=aktif` membuka lagi versi web (dipakai stack demo dan e2e).
  if (process.env.LAPANGAN_WEB !== "aktif") return <LapanganDitutup user={user} />;
  return <FieldShell>{children}</FieldShell>;
}
