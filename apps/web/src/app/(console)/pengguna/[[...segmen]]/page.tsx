import { Suspense } from "react";
import { PenggunaPage } from "@/components/pengguna/pengguna-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Pengguna & peran" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/pengguna", params);
  return (
    <Suspense>
      <PenggunaPage />
    </Suspense>
  );
}
