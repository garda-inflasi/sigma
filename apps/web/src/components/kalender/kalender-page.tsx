"use client";

import {
  BrainCircuit,
  CalendarDays,
  ClipboardCheck,
  CloudLightning,
  ListOrdered,
  Scale,
  ShieldAlert,
} from "lucide-react";
import { usePathname, useRouter, useSearchParams } from "next/navigation";
import { useCallback, useState } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import { HalamanPas } from "@/components/garda/halaman-pas";
import { PageHeader } from "@/components/garda/page-header";
import { ViewTabs } from "@/components/garda/view-tabs";
import { useCan } from "@/lib/auth/session-context";
import { useTabHalaman } from "@/lib/hooks/use-tab-halaman";
import { useDaftarKalender } from "@/lib/query/kalender-hooks";
import { KelengkapanPeringatan } from "./kelengkapan-peringatan";
import { PeristiwaDetailSheet } from "./peristiwa-detail-sheet";
import { PeristiwaDialog, type SasaranPeristiwa } from "./peristiwa-dialog";
import { SalinTahunDialog } from "./salin-tahun-dialog";
import { TabBencana } from "./tab-bencana";
import { TabDaftar } from "./tab-daftar";
import { TabDampak } from "./tab-dampak";
import { TabKalender } from "./tab-kalender";
import { FILTER_ANTREAN, TabPersetujuan } from "./tab-persetujuan";
import { TabRegulasi } from "./tab-regulasi";

const TAB = [
  "kalender",
  "daftar",
  "bencana",
  "regulasi",
  "persetujuan",
  "dampak",
] as const;

/** Halaman `/data/kalender` (izin `kalender.lihat`). `?tab=` memilih tab, `?id=` membuka detail peristiwa. */
export function KalenderPage() {
  const boleh = useCan("kalender.lihat");
  if (!boleh)
    return (
      <HalamanPas>
        <PageHeader title="Kalender Aceh" />
        <EmptyState
          icon={ShieldAlert}
          title="Tidak ada akses"
          description="Kalender Aceh memerlukan izin “Melihat Kalender Aceh” (kalender.lihat)."
        />
      </HalamanPas>
    );
  return <Isi />;
}

function Isi() {
  const params = useSearchParams();
  const pathname = usePathname();
  const router = useRouter();
  const [tab, setTab] = useTabHalaman(TAB, "kalender");
  const [form, setForm] = useState<SasaranPeristiwa | null>(null);
  const [salin, setSalin] = useState<number | null>(null);
  const antrean = useDaftarKalender(FILTER_ANTREAN);

  const ubahId = useCallback(
    (id: string | null) => {
      const q = new URLSearchParams(params.toString());
      if (id) q.set("id", id);
      else q.delete("id");
      const s = q.toString();
      router.replace(s ? `${pathname}?${s}` : pathname, { scroll: false });
    },
    [params, pathname, router],
  );

  return (
    <HalamanPas>
      <PageHeader
        title="Kalender Aceh"
        description="Hari libur, tradisi, bencana, dan pemulihan yang dibaca model harga."
        tabs={
          <ViewTabs
            layoutId="tab-kalender-aceh"
            label="Tampilan Kalender Aceh"
            value={tab}
            onChange={setTab}
            tabs={[
              { value: "kalender", label: "Kalender", icon: <CalendarDays /> },
              { value: "daftar", label: "Daftar", icon: <ListOrdered /> },
              {
                value: "bencana",
                label: "Bencana & pemulihan",
                icon: <CloudLightning />,
              },
              { value: "regulasi", label: "Dasar hukum", icon: <Scale /> },
              {
                value: "persetujuan",
                label: "Persetujuan",
                icon: <ClipboardCheck />,
                count: antrean.data?.total || undefined,
              },
              {
                value: "dampak",
                label: "Dampak ke model",
                icon: <BrainCircuit />,
              },
            ]}
          />
        }
      />
      <KelengkapanPeringatan onSalin={setSalin} />

      {tab === "kalender" && <TabKalender onBuka={ubahId} />}
      {tab === "daftar" && (
        <TabDaftar
          onBuka={ubahId}
          onTambah={() => setForm({ jenis: "baru" })}
          onSalin={setSalin}
        />
      )}
      {tab === "bencana" && (
        <TabBencana
          onBuka={ubahId}
          onTambah={() => setForm({ jenis: "baru", kategori: "BENCANA" })}
        />
      )}
      {tab === "regulasi" && <TabRegulasi onBuka={ubahId} />}
      {tab === "persetujuan" && <TabPersetujuan onBuka={ubahId} />}
      {tab === "dampak" && <TabDampak />}

      <PeristiwaDetailSheet
        id={params.get("id") || null}
        onClose={() => ubahId(null)}
        onBuka={ubahId}
        onUbah={(p) => setForm({ jenis: "ubah", peristiwa: p })}
      />
      <PeristiwaDialog
        sasaran={form}
        onClose={() => setForm(null)}
        onTersimpan={(p) => {
          setForm(null);
          ubahId(p.id);
        }}
      />
      <SalinTahunDialog dari={salin} onClose={() => setSalin(null)} />
    </HalamanPas>
  );
}
