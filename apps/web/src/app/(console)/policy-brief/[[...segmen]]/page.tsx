import { Suspense } from "react";
import { BriefPage } from "@/components/brief/brief-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Policy brief" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/policy-brief", params);
  return (
    <Suspense>
      <BriefPage />
    </Suspense>
  );
}
