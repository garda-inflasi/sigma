import { Suspense } from "react";
import { KatalogIndikatorPage } from "@/components/indikator/katalog-indikator-page";

export const metadata = { title: "Katalog indikator" };

export default function Page() {
  return (
    <Suspense>
      <KatalogIndikatorPage />
    </Suspense>
  );
}
