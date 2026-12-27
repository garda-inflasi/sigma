import {
  appleAppSiteAssociation,
  jawabAsosiasi,
} from "@/lib/keamanan/asosiasi-app";

export const dynamic = "force-dynamic";

export const GET = () => jawabAsosiasi(appleAppSiteAssociation(process.env));
