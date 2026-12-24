import { Suspense } from "react";
import { AuditPage } from "@/components/audit/audit-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Audit trail" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/audit", params);
  return (
    <Suspense>
      <AuditPage />
    </Suspense>
  );
}
