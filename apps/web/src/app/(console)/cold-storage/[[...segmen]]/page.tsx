import { Suspense } from "react";
import { ColdStoragePage } from "@/components/cold-storage/cs-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Cold storage & food loss" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/cold-storage", params);
  return (
    <Suspense>
      <ColdStoragePage />
    </Suspense>
  );
}
