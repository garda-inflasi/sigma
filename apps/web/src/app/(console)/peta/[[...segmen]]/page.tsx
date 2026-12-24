import { Suspense } from "react";
import { PetaPage } from "@/components/spasial/peta-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Peta surplus–defisit" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/peta", params);
  return (
    <Suspense>
      <PetaPage />
    </Suspense>
  );
}
