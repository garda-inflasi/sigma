"use client";

import { CloudLightning, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { EmptyState } from "@/components/garda/empty-state";
import { IsiPas, KOLOM_PAS, PanelPas } from "@/components/garda/halaman-pas";
import { PanelGalat } from "@/components/garda/panel-galat";
import { ListSkeleton } from "@/components/garda/shimmer";
import { SpringButton } from "@/components/garda/spring-button";
import { useHariIniWib } from "@/lib/hooks/use-waktu";
import { StatusBadge } from "@/components/garda/status-badge";
import { Button } from "@/components/ui/button";
import {
  FASE_BENCANA,
  type Bencana,
  type Fase,
  type KodeNama,
} from "@/lib/api/kalender";
import { aksiFase } from "@/lib/kalender/aksi";
import { beririsan, letakBatang } from "@/lib/kalender/kisi";
import {
  LABEL_KEPARAHAN,
  META_FASE,
  hurufAwal,
  teksCakupan,
  teksRentang,
} from "@/lib/kalender/tampilan";
import { tanggalBisnis } from "@/lib/ml/label";
import {
  useBencana,
  useHakKalender,
  useHapusFase,
} from "@/lib/query/kalender-hooks";
import { cn } from "@/lib/utils";
import { StatusKalenderBadge, TautanRegulasi } from "./bagian";
import { FaseDialog, type SasaranFase } from "./fase-dialog";
import { KonfirmasiDialog } from "./konfirmasi-dialog";
import { DaftarGangguan } from "./peristiwa-detail-sheet";

const rentangFase = (f: Fase) => ({
  tanggal_mulai: f.mulai,
  tanggal_selesai: f.selesai,
});

export function TabBencana({
  onBuka,
  onTambah,
}: {
  onBuka: (id: string) => void;
  onTambah: () => void;
}) {
  const { kelola } = useHakKalender();
  const { data, error, isLoading, refetch } = useBencana();
  const [pilih, setPilih] = useState<string | null>(null);
  const urut = useMemo(
    () =>
      [...(data ?? [])].sort((a, b) =>
        b.tanggal_mulai.localeCompare(a.tanggal_mulai),
      ),
    [data],
  );
  const aktif = urut.find((b) => b.id === pilih) ?? urut[0];
  const tombol = kelola && (
    <SpringButton size="sm" onClick={onTambah}>
      <Plus /> Tambah bencana
    </SpringButton>
  );

  if (error && !data)
    return (
      <PanelGalat
        judul="Data bencana gagal dimuat"
        error={error}
        onCoba={() => void refetch()}
      />
    );
  if (isLoading || !data)
    return (
      <PanelPas>
        <ListSkeleton />
      </PanelPas>
    );
  if (!aktif)
    return (
      <PanelPas>
        <EmptyState
          icon={CloudLightning}
          title="Belum ada bencana tercatat"
          description="Bencana beserta fase tanggap darurat dan pemulihannya tampil di sini."
          action={tombol}
        />
      </PanelPas>
    );

  return (
    <IsiPas kolom="lg:grid-cols-[18rem_minmax(0,1fr)]">
      <PanelPas judul="Bencana" aksi={tombol} className={KOLOM_PAS}>
        <ul aria-label="Daftar bencana" className="flex flex-col gap-1.5">
          {urut.map((b) => (
            <li key={b.id}>
              <button
                type="button"
                aria-pressed={b.id === aktif.id}
                onClick={() => setPilih(b.id)}
                className={cn(
                  "flex w-full flex-col items-start gap-1 rounded-lg border border-border p-2.5 text-left outline-none hover:bg-secondary focus-visible:ring-2 focus-visible:ring-ring",
                  b.id === aktif.id && "border-ring bg-accent",
                )}
              >
                <span className="text-[13px] font-medium">{b.nama}</span>
                <span className="num text-xs text-muted-foreground">
                  {teksRentang(b.tanggal_mulai, b.tanggal_selesai)}
                </span>
                <StatusKalenderBadge status={b.status} />
              </button>
            </li>
          ))}
        </ul>
      </PanelPas>
      <Linimasa key={aktif.id} b={aktif} onBuka={onBuka} />
    </IsiPas>
  );
}

function Linimasa({
  b,
  onBuka,
}: {
  b: Bencana;
  onBuka: (id: string) => void;
}) {
  const { kelola } = useHakKalender();
  const [dialog, setDialog] = useState<SasaranFase | null>(null);
  const [hapus, setHapus] = useState<Fase | null>(null);
  const kirimHapus = useHapusFase();
  const hariIni = useHariIniWib();

  const { baris, dari, sampai } = useMemo(() => {
    const per = new Map<string, { kab: KodeNama; fase: Fase[] }>();
    // Kabupaten terdampak tanpa fase tetap tampil: itu berarti belum dicatat.
    for (const k of b.kabupaten) per.set(k.kode, { kab: k, fase: [] });
    for (const f of b.fase) {
      const x = per.get(f.kabupaten.kode) ?? { kab: f.kabupaten, fase: [] };
      x.fase.push(f);
      per.set(f.kabupaten.kode, x);
    }
    const tepi = [
      b.tanggal_mulai,
      b.tanggal_selesai ?? hariIni,
      ...b.fase.flatMap((f) => [f.mulai, f.selesai ?? hariIni]),
    ].sort();
    return {
      baris: [...per.values()]
        .map((x) => ({
          ...x,
          fase: x.fase.sort((p, q) => p.mulai.localeCompare(q.mulai)),
        }))
        .sort((p, q) => p.kab.kode.localeCompare(q.kab.kode)),
      dari: tepi[0],
      sampai: tepi.at(-1)!,
    };
  }, [b, hariIni]);
  const letakHariIni = letakBatang(
    { tanggal_mulai: hariIni, tanggal_selesai: hariIni },
    dari,
    sampai,
  );

  return (
    <PanelPas
      judul={b.nama}
      deskripsi={`${b.bencana ? `${hurufAwal(b.bencana.jenis)}, ${LABEL_KEPARAHAN[b.bencana.keparahan].toLowerCase()} · ` : ""}${teksCakupan(b)}`}
      aksi={
        <>
          <Button variant="outline" size="sm" onClick={() => onBuka(b.id)}>
            Detail
          </Button>
          {kelola && b.status !== "DIARSIPKAN" && (
            <SpringButton
              size="sm"
              onClick={() => setDialog({ aksi: "tambah", bencana: b })}
            >
              <Plus /> Tambah fase
            </SpringButton>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <ul
          aria-label="Legenda fase"
          className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted-foreground"
        >
          {FASE_BENCANA.map((f) => (
            <li key={f} className="flex items-center gap-1.5">
              <span
                aria-hidden
                className={cn("size-2 rounded-full", META_FASE[f].isi)}
              />
              {META_FASE[f].label}
            </li>
          ))}
        </ul>

        {baris.length === 0 ? (
          <EmptyState
            title="Belum ada fase"
            description="Tambahkan fase per kabupaten/kota begitu statusnya diumumkan."
            className="py-6"
          />
        ) : (
          <section aria-label="Linimasa fase per kabupaten/kota">
            <div
              aria-hidden
              className="num flex justify-between text-[11px] text-muted-foreground sm:pl-40"
            >
              <span>{tanggalBisnis(dari)}</span>
              <span>{tanggalBisnis(sampai)}</span>
            </div>
            <ul className="mt-1 flex flex-col divide-y divide-border">
              {baris.map(({ kab, fase }) => {
                const kini = fase.find((f) =>
                  beririsan(rentangFase(f), hariIni, hariIni),
                );
                return (
                  <li key={kab.kode}>
                    <details className="group">
                      <summary className="flex min-h-11 cursor-pointer flex-col gap-1.5 rounded py-2 outline-none hover:bg-secondary/60 focus-visible:ring-2 focus-visible:ring-ring sm:flex-row sm:items-center sm:gap-3">
                        <span className="text-[13px] sm:w-37 sm:shrink-0">
                          <span className="font-medium">{kab.nama}</span>
                          <span className="block text-xs text-muted-foreground">
                            {kini
                              ? META_FASE[kini.fase].label
                              : fase.length === 0
                                ? "Fase belum dicatat"
                                : "Tidak ada fase berjalan"}
                          </span>
                        </span>
                        <span
                          aria-hidden
                          className="relative block h-4 min-w-0 flex-1 rounded bg-secondary"
                        >
                          {fase.map((f) => {
                            const l = letakBatang(rentangFase(f), dari, sampai);
                            return (
                              l && (
                                <span
                                  key={f.id}
                                  title={`${META_FASE[f.fase].label}, ${teksRentang(f.mulai, f.selesai)}`}
                                  className={cn(
                                    "absolute inset-y-0 rounded-sm border-r-2 border-card",
                                    META_FASE[f.fase].isi,
                                  )}
                                  style={{
                                    left: `${l.kiri}%`,
                                    width: `${l.lebar}%`,
                                  }}
                                />
                              )
                            );
                          })}
                          {letakHariIni && (
                            <span
                              title="Hari ini"
                              className="absolute -inset-y-1 w-px bg-foreground"
                              style={{ left: `${letakHariIni.kiri}%` }}
                            />
                          )}
                        </span>
                      </summary>
                      <ol className="flex flex-col gap-2 pb-3 sm:pl-40">
                        {fase.map((f) => {
                          const a = aksiFase(f, b, kelola, hariIni);
                          return (
                            <li
                              key={f.id}
                              className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[13px]"
                            >
                              <StatusBadge tone={META_FASE[f.fase].tone}>
                                {META_FASE[f.fase].label}
                              </StatusBadge>
                              <span className="num">
                                {teksRentang(f.mulai, f.selesai)}
                              </span>
                              {f.perpanjangan_dari && (
                                <span className="text-xs text-muted-foreground">
                                  perpanjangan
                                </span>
                              )}
                              <span className="w-full text-xs text-muted-foreground">
                                Diumumkan {tanggalBisnis(f.diketahui_pada)} ·{" "}
                                {f.regulasi ? (
                                  <TautanRegulasi r={f.regulasi} />
                                ) : (
                                  "belum ada dasar hukum"
                                )}
                                {f.catatan && ` · ${f.catatan}`}
                              </span>
                              <span className="flex flex-wrap gap-1.5 empty:hidden">
                                {a.perpanjang && (
                                  <Button
                                    variant="outline"
                                    size="sm"
                                    onClick={() =>
                                      setDialog({ aksi: "perpanjang", fase: f })
                                    }
                                  >
                                    Perpanjang
                                  </Button>
                                )}
                                {a.tutup && (
                                  <Button
                                    variant="outline"
                                    size="sm"
                                    onClick={() =>
                                      setDialog({ aksi: "tutup", fase: f })
                                    }
                                  >
                                    Tutup fase
                                  </Button>
                                )}
                                {a.lengkapi && (
                                  <Button
                                    variant="ghost"
                                    size="sm"
                                    onClick={() =>
                                      setDialog({ aksi: "lengkapi", fase: f })
                                    }
                                  >
                                    Lengkapi
                                  </Button>
                                )}
                                {a.hapus && (
                                  <Button
                                    variant="ghost"
                                    size="sm"
                                    onClick={() => setHapus(f)}
                                  >
                                    Hapus
                                  </Button>
                                )}
                              </span>
                            </li>
                          );
                        })}
                        {fase.length === 0 && (
                          <li className="text-[13px] text-muted-foreground">
                            Belum ada fase untuk kabupaten/kota ini.
                          </li>
                        )}
                      </ol>
                    </details>
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        <DaftarGangguan items={b.gangguan_jalan} />
      </div>
      <FaseDialog sasaran={dialog} onClose={() => setDialog(null)} />
      <KonfirmasiDialog
        open={!!hapus}
        onClose={() => setHapus(null)}
        judul="Hapus fase ini?"
        isi={
          hapus
            ? `${META_FASE[hapus.fase].label} di ${hapus.kabupaten.nama}, ${teksRentang(hapus.mulai, hapus.selesai)}.`
            : ""
        }
        sibuk={kirimHapus.isPending}
        onYa={() =>
          hapus &&
          kirimHapus.mutate(
            { id: hapus.id, versi: hapus.versi },
            { onSuccess: () => setHapus(null) },
          )
        }
      />
    </PanelPas>
  );
}
