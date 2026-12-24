import { Suspense } from "react";
import { KatalogIndikatorPage } from "@/components/indikator/katalog-indikator-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Katalog indikator" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/data/indikator", params);
  return (
    <Suspense>
      <KatalogIndikatorPage />
    </Suspense>
  );
}
