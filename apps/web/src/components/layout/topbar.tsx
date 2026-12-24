"use client";

import { AnimatePresence, motion } from "motion/react";
import {
  Bell,
  ChevronRight,
  KeyRound,
  LogOut,
  Menu,
  MonitorSmartphone,
  Moon,
  Radio,
  Search,
  ShieldCheck,
  Sun,
  UserRound,
  type LucideIcon,
} from "lucide-react";
import { useTheme } from "next-themes";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useState } from "react";
import { DialogAlihPeran } from "@/components/impersonasi/dialog-alih-peran";
import {
  ItemMenuImpersonasi,
  useImpersonasiTersedia,
} from "@/components/impersonasi/menu-impersonasi";
import { SakelarPeringatan } from "@/components/ews/sakelar-peringatan";
import { TombolKembaliPeran } from "@/components/impersonasi/tombol-kembali";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { inisialNama } from "@/lib/nama";
import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";
import { Kbd } from "@/components/command/command-palette";
import { PulseRing } from "@/components/motion/pulse-ring";
import { MODE_MOCK } from "@/lib/api/client";
import { keteranganSiklus } from "@/lib/api/siklus";
import { keluarDariSesi } from "@/lib/auth/logout-client";
import { useSession } from "@/lib/auth/session-context";
import { siklusMeta, toneClass } from "@/lib/design/tokens";
import { popIn } from "@/lib/motion/presets";
import { remahRoti } from "@/lib/nav";
import {
  LABEL_TAB_PROFIL,
  hrefTabProfil,
  type TabProfil,
} from "@/lib/profil/tab";
import { useSiklusAktif } from "@/lib/query/hooks";
import { can } from "@/lib/rbac/permissions";
import { ROLES } from "@/lib/rbac/roles";
import { useEwsStore } from "@/lib/stores/ews-store";
import { useUi } from "@/lib/stores/ui-store";
import { cn } from "@/lib/utils";
import { RoleSwitcher } from "./role-switcher";
import { NavList, WorkspaceSwitcher } from "./sidebar";

interface ItemMenuProfil {
  tab: TabProfil;
  label: string;
  ikon: LucideIcon;
}

/** Tautan menu akun ke tab /profil, berurutan: profil lebih dulu, lalu tiga bagian keamanan. */
const MENU_PROFIL: readonly ItemMenuProfil[] = [
  { tab: "profil", label: "Profil Saya", ikon: UserRound },
  {
    tab: "ganti-password",
    label: LABEL_TAB_PROFIL["ganti-password"],
    ikon: KeyRound,
  },
  { tab: "mfa", label: LABEL_TAB_PROFIL.mfa, ikon: ShieldCheck },
  {
    tab: "keamanan",
    label: LABEL_TAB_PROFIL.keamanan,
    ikon: MonitorSmartphone,
  },
];

/**
 * Item menu akun yang tampil. Mode demo (tanpa API) tidak punya BFF auth, jadi hanya "Profil Saya" (data sesi,
 * hanya-baca) yang tersedia; tiga bagian keamanan disembunyikan.
 */
export function itemMenuProfil(modeMock: boolean): readonly ItemMenuProfil[] {
  return modeMock ? MENU_PROFIL.filter((m) => m.tab === "profil") : MENU_PROFIL;
}

export function Topbar() {
  const pathname = usePathname();
  const user = useSession();
  const setCommandOpen = useUi((s) => s.setCommandOpen);
  const mobileOpen = useUi((s) => s.mobileNavOpen);
  const setMobileOpen = useUi((s) => s.setMobileNavOpen);
  const unread = useEwsStore((s) => s.unread);
  const bacaSemua = useEwsStore((s) => s.bacaSemua);
  const stream = useEwsStore((s) => s.status);
  const { data: siklus } = useSiklusAktif(can(user, "dashboard.operasional"));
  const { resolvedTheme, setTheme } = useTheme();
  const [dialogImpersonasi, setDialogImpersonasi] = useState(false);
  const impersonasiTersedia = useImpersonasiTersedia();
  const remah = remahRoti(pathname);
  const meta = siklus ? siklusMeta[siklus.siklus] : null;
  const bolehCommandCenter =
    can(user, "dashboard.operasional") ||
    can(user, "dashboard.eksekutif") ||
    can(user, "ews.lihat");
  const diCommandCenter = pathname.startsWith("/command-center");

  return (
    <header className="sticky top-[var(--bar-atas,0px)] z-20 shrink-0 border-b border-sidebar-border bg-sidebar tipe-chrome lg:static">
      <div className="flex h-14 items-center gap-2 px-3 sm:gap-3 sm:px-5">
        <button
          type="button"
          onClick={() => setMobileOpen(true)}
          className="grid size-8 shrink-0 place-items-center rounded-md hover:bg-secondary lg:hidden"
          aria-label="Buka navigasi"
        >
          <Menu className="size-5" strokeWidth={1.75} />
        </button>
        <div className="min-w-0 flex-1">
          <nav
            aria-label="Remah roti"
            className="flex min-w-0 items-center gap-1.5 text-[13px]"
          >
            {remah.map((r, i) => {
              const terakhir = i === remah.length - 1;
              return (
                <span
                  key={`${r}-${i}`}
                  className="flex min-w-0 items-center gap-1.5"
                >
                  {i > 0 && (
                    <ChevronRight
                      className="size-3.5 shrink-0 text-navy-300"
                      strokeWidth={1.75}
                      aria-hidden
                    />
                  )}
                  {terakhir ? (
                    <p
                      aria-current="page"
                      className="truncate font-medium text-foreground"
                    >
                      {r}
                    </p>
                  ) : (
                    <span className="hidden truncate text-muted-foreground sm:inline">
                      {r}
                    </span>
                  )}
                </span>
              );
            })}
          </nav>
        </div>

        <button
          type="button"
          onClick={() => setCommandOpen(true)}
          className="hidden h-8 w-44 shrink-0 items-center gap-2 rounded-md border border-border bg-card px-2.5 text-[13px] whitespace-nowrap text-muted-foreground shadow-ambient-xs transition-colors hover:bg-secondary md:flex lg:w-48 xl:w-60 2xl:w-64"
        >
          <Search className="size-4 shrink-0" strokeWidth={1.75} />
          <span className="flex-1 truncate text-left">
            Cari atau jalankan perintah
          </span>
          <Kbd>⌘K</Kbd>
        </button>

        {can(user, "ews.lihat") && <SakelarPeringatan />}

        {meta && (
          <Link
            href={
              can(user, "intervensi.lihat")
                ? `/intervensi?siklus=${siklus!.siklus}`
                : "#"
            }
            title={keteranganSiklus(siklus!) || undefined}
            className={cn(
              "hidden h-7 shrink-0 items-center gap-2 rounded-md px-2.5 text-xs font-medium whitespace-nowrap sm:inline-flex",
              toneClass[meta.tone].soft,
              toneClass[meta.tone].text,
            )}
          >
            <PulseRing
              tone={meta.tone}
              rings={1}
              active={siklus!.siklus === "tekanan"}
            />
            {meta.label}
          </Link>
        )}

        {MODE_MOCK && (
          <span className="hidden shrink-0 rounded-md border border-dashed border-border px-2 py-1 text-[11px] whitespace-nowrap text-muted-foreground 2xl:inline">
            Data demo
          </span>
        )}

        {bolehCommandCenter && (
          <Link
            href="/command-center"
            aria-label="Buka Command Center"
            aria-current={diCommandCenter ? "page" : undefined}
            title="Pusat Kendali Real-Time (Fullscreen tersedia)"
            className={cn(
              "inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium whitespace-nowrap shadow-ambient-xs transition-colors",
              diCommandCenter
                ? "border-navy-800 bg-navy-800 text-white dark:border-white dark:bg-white dark:text-navy-900"
                : "border-border bg-card text-foreground hover:bg-secondary",
            )}
          >
            <Radio
              className={cn(
                "size-3.5 shrink-0",
                diCommandCenter ? "text-emerald-300 dark:text-emerald-600" : "text-emerald-600",
              )}
              strokeWidth={1.85}
            />
            <span className="hidden xl:inline">Command Center</span>
            <span
              aria-hidden
              className={cn(
                "size-1.5 rounded-full animate-live",
                diCommandCenter ? "bg-emerald-300 dark:bg-emerald-600" : "bg-emerald-500",
              )}
            />
          </Link>
        )}

        <RoleSwitcher />

        {can(user, "ews.lihat") && (
          <Link
            href="/ews"
            onClick={bacaSemua}
            className="relative grid size-8 shrink-0 place-items-center rounded-md hover:bg-secondary"
            aria-label={`Peringatan dini, ${unread} belum dibaca`}
          >
            <Bell className="size-[18px]" strokeWidth={1.75} />
            <AnimatePresence>
              {unread > 0 && (
                <motion.span
                  variants={popIn}
                  initial="hidden"
                  animate="show"
                  exit="exit"
                  className="absolute top-1 right-1"
                >
                  <PulseRing tone="defisit" rings={1}>
                    <span className="num relative grid h-4 min-w-4 place-items-center rounded-full bg-defisit px-1 text-[10px] font-semibold text-white">
                      {unread}
                    </span>
                  </PulseRing>
                </motion.span>
              )}
            </AnimatePresence>
            <span
              className={cn(
                "absolute bottom-1.5 left-1.5 size-1.5 rounded-full",
                stream === "terputus"
                  ? "bg-mist-400"
                  : "animate-live bg-normal",
              )}
              title={`Aliran EWS: ${stream}`}
            />
          </Link>
        )}

        <TombolKembaliPeran />

        <DropdownMenu>
          <DropdownMenuTrigger
            className="grid size-8 shrink-0 place-items-center rounded-full bg-navy-800 text-[11px] font-semibold text-white outline-none focus-visible:ring-2 focus-visible:ring-ring/50 dark:bg-white dark:text-navy-900"
            aria-label="Menu akun"
          >
            {inisialNama(user.nama)}
          </DropdownMenuTrigger>
          <DropdownMenuContent
            align="end"
            className="tipe-chrome w-64 rounded-lg p-1.5"
          >
            <DropdownMenuLabel>
              <p className="font-medium">{user.nama}</p>
              <p className="text-xs font-normal text-muted-foreground">
                {ROLES[user.role].label}
              </p>
              <p className="text-xs font-normal text-muted-foreground">
                {user.lembaga}
              </p>
              {user.impersonation?.active && (
                <p className="mt-1 text-xs font-medium text-waspada-ink dark:text-amber-300">
                  Impersonate oleh {user.impersonation.originalUser.name}
                </p>
              )}
            </DropdownMenuLabel>
            <DropdownMenuSeparator />
            {itemMenuProfil(MODE_MOCK).map(({ tab, label, ikon: Ikon }) => (
              <DropdownMenuItem key={tab} asChild className="rounded-md">
                <Link href={hrefTabProfil(tab)}>
                  <Ikon className="size-4" /> {label}
                </Link>
              </DropdownMenuItem>
            ))}
            <DropdownMenuSeparator />
            <ItemMenuImpersonasi
              tersedia={impersonasiTersedia}
              onBuka={() => setDialogImpersonasi(true)}
            />
            <DropdownMenuItem
              onSelect={() =>
                setTheme(resolvedTheme === "dark" ? "light" : "dark")
              }
              className="rounded-md"
            >
              {resolvedTheme === "dark" ? (
                <Sun className="size-4" />
              ) : (
                <Moon className="size-4" />
              )}
              {resolvedTheme === "dark" ? "Mode terang" : "Mode gelap"}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              onSelect={() => void keluarDariSesi()}
              className="rounded-md"
            >
              <LogOut className="size-4" /> Keluar
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>

      <DialogAlihPeran
        open={dialogImpersonasi}
        onOpenChange={setDialogImpersonasi}
      />

      <Sheet open={mobileOpen} onOpenChange={setMobileOpen}>
        <SheetContent
          side="left"
          className="tipe-chrome flex w-[280px] flex-col gap-0 bg-sidebar p-0"
        >
          <SheetTitle className="sr-only">Navigasi Garda Inflasi</SheetTitle>
          <div className="border-b border-sidebar-border p-2.5">
            <WorkspaceSwitcher />
          </div>
          <NavList
            layoutId="mobile-nav-active"
            onNavigate={() => setMobileOpen(false)}
          />
        </SheetContent>
      </Sheet>
    </header>
  );
}
