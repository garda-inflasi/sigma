import type { NextRequest } from "next/server";
import { teruskanAdmin } from "@/lib/bff/admin-api";

type Konteks = { params: Promise<{ jalur: string[] }> };

const tangani = async (request: NextRequest, { params }: Konteks) =>
  teruskanAdmin(request, (await params).jalur);

export { tangani as GET, tangani as POST, tangani as PUT, tangani as DELETE };
