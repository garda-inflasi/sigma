import { notFound } from "next/navigation";
import { bacaSegmen } from "./halaman";

/** Dipanggil page.tsx `[[...segmen]]`: segmen path yang tidak dikenal menjawab 404, bukan diam-diam tab pertama. */
export async function periksaSegmen(
  dasar: string,
  params: Promise<{ segmen?: string[] }>,
): Promise<void> {
  if (!bacaSegmen(dasar, (await params).segmen)) notFound();
}
