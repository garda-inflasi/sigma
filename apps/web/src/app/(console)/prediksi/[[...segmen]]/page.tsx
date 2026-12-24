import { Suspense } from "react";
import { PrediksiPage } from "@/components/prediksi/prediksi-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Prediksi & XAI" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/prediksi", params);
  return (
    <Suspense>
      <PrediksiPage />
    </Suspense>
  );
}
