import { Suspense } from "react";
import { ImporDataPage } from "@/components/impor-data/impor-data-page";

export const metadata = { title: "Impor data resmi" };

export default function Page() {
  return (
    <Suspense>
      <ImporDataPage />
    </Suspense>
  );
}
