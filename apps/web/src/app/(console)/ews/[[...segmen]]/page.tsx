import { Suspense } from "react";
import { EwsPage } from "@/components/ews/ews-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Peringatan dini" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/ews", params);
  return (
    <Suspense>
      <EwsPage />
    </Suspense>
  );
}
