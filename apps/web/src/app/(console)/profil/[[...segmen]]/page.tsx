import { Suspense } from "react";
import { ProfilPage } from "@/components/profil/profil-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Profil Saya" };

/**
 * Profil terpadu: data diri, ganti kata sandi, verifikasi dua langkah, dan sesi aktif dalam satu halaman
 * konsol. Tanpa izin khusus; cukup sesi yang sah. Tab dipilih lewat path (`/profil/<tab>`) (lihat lib/profil/tab.ts).
 */
export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/profil", params);
  return (
    <Suspense>
      <ProfilPage />
    </Suspense>
  );
}
