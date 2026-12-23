import { Suspense } from "react";
import { KalenderPage } from "@/components/kalender/kalender-page";

export const metadata = { title: "Kalender Aceh" };

export default function Page() {
  return (
    <Suspense>
      <KalenderPage />
    </Suspense>
  );
}
