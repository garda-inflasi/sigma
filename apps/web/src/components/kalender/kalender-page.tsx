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
import { useCallback, useState } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import { HalamanPas } from "@/components/garda/halaman-pas";
import { PageHeader } from "@/components/garda/page-header";
import { ViewTabs } from "@/components/garda/view-tabs";
import { useCan } from "@/lib/auth/session-context";
import { useSegmenHalaman, useTabHalaman } from "@/lib/hooks/use-tab-halaman";
import { TAB_HALAMAN } from "@/lib/rute/halaman";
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

const TAB = TAB_HALAMAN["/data/kalender"];

/** Halaman `/data/kalender` (izin `kalender.lihat`). `/<tab>` memilih tab, `/<id>` membuka detail peristiwa. */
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
  const [segmen, ubahSegmen] = useSegmenHalaman();
  const [tab, setTab] = useTabHalaman(TAB, "kalender");
  const [form, setForm] = useState<SasaranPeristiwa | null>(null);
  const [salin, setSalin] = useState<number | null>(null);
  const antrean = useDaftarKalender(FILTER_ANTREAN);

  const ubahId = useCallback(
    (id: string | null) => ubahSegmen({ id: id ?? undefined }),
    [ubahSegmen],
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
        id={segmen.id ?? null}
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
