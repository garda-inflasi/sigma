import { assetLinks, jawabAsosiasi } from "@/lib/keamanan/asosiasi-app";

/** Dibaca saat diminta, supaya cukup mengganti env tanpa membangun ulang citra. */
export const dynamic = "force-dynamic";

export const GET = () => jawabAsosiasi(assetLinks(process.env));
