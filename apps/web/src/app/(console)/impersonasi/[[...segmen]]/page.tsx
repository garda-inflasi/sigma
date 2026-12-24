import { Suspense } from "react";
import { ImpersonasiPage } from "@/components/impersonasi/impersonasi-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Impersonasi" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/impersonasi", params);
  return (
    <Suspense>
      <ImpersonasiPage />
    </Suspense>
  );
}
