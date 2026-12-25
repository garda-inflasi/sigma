"use client";

import { Smartphone } from "lucide-react";
import dynamic from "next/dynamic";
import { BrandMark } from "@/components/layout/brand-mark";
import type { SessionUser } from "@/lib/auth/resolve";
import { can } from "@/lib/rbac/permissions";
import { SpringLink } from "@/components/garda/spring-button";

const ProfileMenu = dynamic(() => import("./profile-menu"), { ssr: false });

/** Pengganti seluruh halaman `/lapangan/*` selama input harga menunggu aplikasi mobile. */
export function LapanganDitutup({ user }: { user: SessionUser }) {
  return (
    <div className="mx-auto flex min-h-dvh max-w-md flex-col px-4">
      <header className="flex h-16 items-center justify-between">
        <BrandMark className="size-8" />
        <ProfileMenu user={user} />
      </header>
      <main id="konten" className="grid flex-1 place-items-center pb-16">
        <div className="glass w-full rounded-lg p-6 text-center sm:p-8">
          <span className="mx-auto grid size-14 place-items-center rounded-lg bg-secondary text-muted-foreground">
            <Smartphone className="size-6" aria-hidden />
          </span>
          <h1 className="mt-5 text-display-sm font-semibold">
            Input lapangan pindah ke aplikasi mobile
          </h1>
          <p className="mt-2 text-sm text-muted-foreground">
            Aplikasinya sedang disiapkan. Pencatatan harga dan tugas survei
            ditutup di web sampai aplikasi tersedia.
          </p>
          {can(user, "dashboard.operasional") && (
            <SpringLink href="/operasional" className="mt-6">
              Buka dashboard operasional
            </SpringLink>
          )}
        </div>
      </main>
    </div>
  );
}
