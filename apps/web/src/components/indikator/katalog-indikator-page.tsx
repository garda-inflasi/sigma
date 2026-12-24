"use client";

import { CalendarClock, ListTree, Loader2, RefreshCw } from "lucide-react";
import { useCallback } from "react";
import { HalamanPas } from "@/components/garda/halaman-pas";
import { PageHeader } from "@/components/garda/page-header";
import { SpringLink } from "@/components/garda/spring-button";
import { ViewTabs } from "@/components/garda/view-tabs";
import { labelSumber } from "@/lib/api/indikator";
import { useSegmenHalaman, useTabHalaman } from "@/lib/hooks/use-tab-halaman";
import { TAB_HALAMAN } from "@/lib/rute/halaman";
import { waktuWib } from "@/lib/ml/label";
import {
  useCrawlerBerjalan,
  useDaftarIndikator,
  useJadwalData,
} from "@/lib/query/indikator-hooks";
import { IndikatorDetailSheet } from "./indikator-detail-sheet";
import { TabIndikator } from "./tab-indikator";
import { TabJadwal } from "./tab-jadwal";

const TAB = TAB_HALAMAN["/data/indikator"];
type TabKatalog = (typeof TAB)[number];

/**
 * Katalog indikator (`/data/indikator`, izin `sumber.lihat`): master data tiap indikator yang ditarik crawler, dan
 * jadwal & validitas seluruh dataset. `/jadwal` membuka tab jadwal; `/<sumber:kunci>` membuka detail.
 */
export function KatalogIndikatorPage() {
  const [segmen, ubahSegmen] = useSegmenHalaman();
  const [tab, setTab] = useTabHalaman<TabKatalog>(TAB, "indikator");
  const id = segmen.id ?? null;
  const crawler = useCrawlerBerjalan();
  const daftar = useDaftarIndikator();
  const jadwal = useJadwalData();

  const ubahId = useCallback(
    (id: string | null) => ubahSegmen({ id: id ?? undefined }),
    [ubahSegmen],
  );

  const dihitung = (tab === "jadwal" ? jadwal.data : daftar.data)
    ?.dihitung_pada;

  return (
    <HalamanPas>
      <PageHeader
        title="Katalog indikator"
        description={
          dihitung
            ? `Master data indikator, jadwal rilis, dan validitas data. Dihitung ${waktuWib(dihitung)}.`
            : "Master data indikator, jadwal rilis, dan validitas data."
        }
        tabs={
          <ViewTabs
            layoutId="tab-katalog-indikator"
            label="Tampilan katalog indikator"
            value={tab}
            onChange={setTab}
            tabs={[
              {
                value: "indikator",
                label: "Indikator",
                icon: <ListTree />,
                count: daftar.data?.items.length,
              },
              {
                value: "jadwal",
                label: "Jadwal & validitas",
                icon: <CalendarClock />,
                count: jadwal.data?.items.length,
              },
            ]}
          />
        }
        actions={
          <SpringLink href="/crawler" variant="soft" size="sm">
            <RefreshCw /> Pipeline & Crawler
          </SpringLink>
        }
      />

      {crawler.berjalan && (
        <p
          role="status"
          className="flex shrink-0 items-center gap-2 rounded-md border border-dashed border-data-500/40 bg-data-50 px-3 py-1.5 text-xs text-data-800 dark:bg-data-950/40 dark:text-data-200"
        >
          <Loader2 className="size-3.5 animate-spin" aria-hidden />
          Crawler sedang berjalan
          {crawler.sumber.length > 0
            ? ` (${crawler.sumber.map(labelSumber).join(", ")})`
            : ""}
          ; status jadwal diperbarui otomatis setelah selesai.
        </p>
      )}

      {tab === "indikator" ? (
        <TabIndikator onBuka={ubahId} onWajibTarik={() => setTab("jadwal")} />
      ) : (
        <TabJadwal crawler={crawler} />
      )}

      <IndikatorDetailSheet
        id={id}
        onClose={() => ubahId(null)}
        crawler={crawler}
      />
    </HalamanPas>
  );
}
