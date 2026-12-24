import { Suspense } from "react";
import { AlurPage } from "@/components/alur/alur-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Alur sistem & data" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/alur-sistem", params);
  return (
    <Suspense>
      <AlurPage />
    </Suspense>
  );
}
