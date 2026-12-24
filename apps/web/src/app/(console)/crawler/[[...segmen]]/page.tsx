import { Suspense } from "react";
import { CrawlerPage } from "@/components/crawler/crawler-page";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Pipeline & Crawler" };

export default async function Page({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/crawler", params);
  return (
    <Suspense>
      <CrawlerPage />
    </Suspense>
  );
}
