import { Suspense } from "react";
import { ImporDataPage } from "@/components/impor-data/impor-data-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Impor data resmi" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/data/impor", params);
  return (
    <Suspense>
      <ImporDataPage />
    </Suspense>
  );
}
