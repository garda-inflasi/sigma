import { Suspense } from "react";
import { KanbanBoard } from "@/components/intervensi/kanban-board";
import { periksaSegmen } from "@/lib/rute/periksa-segmen";

export const metadata = { title: "Intervensi" };

export default async function IntervensiPage({
  params,
}: {
  params: Promise<{ segmen?: string[] }>;
}) {
  await periksaSegmen("/intervensi", params);
  return (
    <Suspense>
      <KanbanBoard />
    </Suspense>
  );
}
