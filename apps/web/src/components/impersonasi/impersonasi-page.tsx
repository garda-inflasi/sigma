"use client";

import { ShieldX } from "lucide-react";
import { useTabHalaman } from "@/lib/hooks/use-tab-halaman";
import { TAB_HALAMAN } from "@/lib/rute/halaman";
import { EmptyState } from "@/components/garda/empty-state";
import { HalamanPas } from "@/components/garda/halaman-pas";
import { PageHeader } from "@/components/garda/page-header";
import { ViewTabs } from "@/components/garda/view-tabs";
import { useCan } from "@/lib/auth/session-context";
import { TabCepat } from "./tab-cepat";
import { TabKebijakan } from "./tab-kebijakan";
import { TabRiwayat } from "./tab-riwayat";

const TAB = TAB_HALAMAN["/impersonasi"];
type TabImpersonasi = (typeof TAB)[number];

/**
 * Halaman admin impersonasi (khusus superadmin): kebijakan, impersonate cepat, dan riwayat. Penjagaan berlapis:
 * edge (`ROUTE_ACCESS`), pemeriksaan izin sesi di sini, dan API Go (peran ADMIN_SISTEM + izin `impersonasi.kelola`,
 * 403 untuk selain itu; panel galat tab menampilkannya).
 */
export function ImpersonasiPage() {
  const boleh = useCan("impersonasi.kelola");
  const [tab, setTab] = useTabHalaman<TabImpersonasi>(TAB, "kebijakan");

  if (!boleh) {
    return (
      <EmptyState
        icon={ShieldX}
        title="Di luar kewenangan peran Anda"
        description="Pengaturan impersonasi hanya untuk Administrator Sistem (superadmin)."
      />
    );
  }

  return (
    <HalamanPas>
      <PageHeader
        title="Impersonasi"
        description="Bekerja sementara sebagai akun lain untuk pengecekan. Semua aksi tercatat atas nama akun asli."
        tabs={
          <ViewTabs
            layoutId="tab-impersonasi"
            label="Bagian impersonasi"
            value={tab}
            onChange={setTab}
            tabs={[
              { value: "kebijakan", label: "Kebijakan" },
              { value: "cepat", label: "Impersonate cepat" },
              { value: "riwayat", label: "Riwayat" },
            ]}
          />
        }
      />
      {tab === "kebijakan" && <TabKebijakan />}
      {tab === "cepat" && <TabCepat />}
      {tab === "riwayat" && <TabRiwayat />}
    </HalamanPas>
  );
}
