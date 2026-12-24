import { Suspense } from "react";
import { KalenderPage } from "@/components/kalender/kalender-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Kalender Aceh" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/data/kalender", params);
  return (
    <Suspense>
      <KalenderPage />
    </Suspense>
  );
}
