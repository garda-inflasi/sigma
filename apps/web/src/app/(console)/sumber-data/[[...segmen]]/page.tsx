import { Suspense } from "react";
import { SumberPage } from "@/components/sumber/sumber-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Sumber data & API" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/sumber-data", params);
  return (
    <Suspense>
      <SumberPage />
    </Suspense>
  );
}
