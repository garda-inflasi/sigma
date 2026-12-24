import { Suspense } from "react";
import { HargaPage } from "@/components/harga/harga-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Validasi harga" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/data/harga", params);
  return (
    <Suspense>
      <HargaPage />
    </Suspense>
  );
}
