"use client";

import Link from "next/link";
import {
  ActivityTimeline,
  InspectorRingkasan,
  MetaGrid,
  MetaItem,
} from "@/components/garda/inspector";
import {
  CatatanSheet,
  MemuatSheet,
  SeksiBernama,
} from "@/components/master/detail-baris";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import {
  pesanGalatKalender,
  type Gangguan,
  type Peristiwa,
  type PeristiwaDetail,
} from "@/lib/api/kalender";
import { useCan } from "@/lib/auth/session-context";
import {
  aksiPeristiwa,
  bedaPeristiwa,
  bidangAuditBerubah,
} from "@/lib/kalender/aksi";
import {
  LABEL_ASAL,
  LABEL_KEPARAHAN,
  META_FASE,
  META_STATUS_REGULASI,
  hurufAwal,
  teksCakupan,
  teksRentang,
} from "@/lib/kalender/tampilan";
import { tanggalBisnis, waktuWib } from "@/lib/ml/label";
import {
  useDetailKalender,
  useHakKalender,
  useRiwayatKalender,
} from "@/lib/query/kalender-hooks";
import {
  LabelKategori,
  LencanaPerkiraan,
  StatusKalenderBadge,
  TautanLuar,
  TautanRegulasi,
} from "./bagian";
import { BedaTabel } from "./beda-tabel";
import { AksiPeristiwaPanel } from "./peristiwa-aksi";

/** Panel detail peristiwa (`?id=`). */
export function PeristiwaDetailSheet({
  id,
  onClose,
  onBuka,
  onUbah,
}: {
  id: string | null;
  onClose: () => void;
  onBuka: (id: string) => void;
  onUbah: (p: Peristiwa) => void;
}) {
  const { data, error, isLoading, isFetching } = useDetailKalender(id);
  const hak = useHakKalender();
  const d = id ? data : undefined;
  const aksi = d && aksiPeristiwa(d, hak);
  const adaAksi =
    aksi &&
    (aksi.ajukan ||
      aksi.ubah ||
      aksi.hapus ||
      aksi.putuskan ||
      d.revisi_terbuka_id);
  return (
    <Sheet open={!!id} onOpenChange={(o) => !o && onClose()}>
      <SheetContent className="sm:max-w-xl">
        <SheetHeader>
          <SheetTitle>{d?.nama ?? "Detail peristiwa"}</SheetTitle>
          <SheetDescription className="font-mono">
            {d?.kode ?? "Kalender Aceh"}
          </SheetDescription>
        </SheetHeader>
        <SheetBody>
          {isLoading && <MemuatSheet />}
          {error && !isFetching && (
            <div className="px-5 py-4">
              <CatatanSheet galat>{pesanGalatKalender(error)}</CatatanSheet>
            </div>
          )}
          {d && <Isi d={d} onBuka={onBuka} />}
        </SheetBody>
        {d && adaAksi && (
          <SheetFooter>
            <AksiPeristiwaPanel
              key={d.id}
              p={d}
              onUbah={onUbah}
              onBuka={onBuka}
              onTerhapus={onClose}
            />
          </SheetFooter>
        )}
      </SheetContent>
    </Sheet>
  );
}

function Isi({
  d,
  onBuka,
}: {
  d: PeristiwaDetail;
  onBuka: (id: string) => void;
}) {
  return (
    <>
      <InspectorRingkasan
        className="border-b-0"
        status={
          <>
            <StatusKalenderBadge status={d.status} />
            {d.kepastian === "PERKIRAAN" && <LencanaPerkiraan />}
            <LabelKategori kategori={d.kategori} />
          </>
        }
        nilai={teksRentang(d.tanggal_mulai, d.tanggal_selesai)}
        keterangan={
          (d.hari_libur ? "Hari libur resmi" : "Bukan hari libur") +
          (d.tanggal_hijriah ? ` · ${d.tanggal_hijriah}` : "")
        }
      />

      {d.menggantikan_id && (
        <SeksiBernama label="Revisi" title="Perubahan dari isi sebelumnya">
          {d.sebelumnya ? (
            <BedaTabel baris={bedaPeristiwa(d.sebelumnya, d)} baru={false} />
          ) : (
            <CatatanSheet>Isi sebelumnya tidak tersedia.</CatatanSheet>
          )}
          <button
            type="button"
            onClick={() => onBuka(d.menggantikan_id!)}
            className="text-[13px] text-data-700 underline-offset-4 hover:underline dark:text-data-300"
          >
            Buka peristiwa yang direvisi
          </button>
        </SeksiBernama>
      )}

      {d.alasan && (
        <SeksiBernama label="Alasan keputusan" title="Alasan keputusan">
          <p className="text-[13px]">{d.alasan}</p>
        </SeksiBernama>
      )}

      <SeksiBernama label="Dasar hukum" title="Dasar hukum">
        {d.regulasi ? (
          <div className="space-y-1 text-[13px]">
            <p className="font-medium">
              <TautanRegulasi r={d.regulasi} />
            </p>
            <p>{d.regulasi.tentang}</p>
            {d.regulasi.status !== "BERLAKU" && (
              <p className="text-xs text-waspada-ink dark:text-amber-300">
                Status peraturan:{" "}
                {META_STATUS_REGULASI[
                  d.regulasi.status as keyof typeof META_STATUS_REGULASI
                ]?.label ?? d.regulasi.status}
              </p>
            )}
          </div>
        ) : (
          <CatatanSheet>Belum ada dasar hukum.</CatatanSheet>
        )}
      </SeksiBernama>

      <SeksiBernama label="Wilayah dan komoditas" title="Wilayah & komoditas">
        <MetaGrid>
          <MetaItem label="Wilayah" wide>
            {teksCakupan(d, Infinity)}
          </MetaItem>
          <MetaItem label="Komoditas terdampak" wide>
            {d.komoditas.length > 0
              ? d.komoditas.map((k) => k.nama).join(", ")
              : "Tidak ditentukan"}
          </MetaItem>
        </MetaGrid>
      </SeksiBernama>

      {d.bencana && (
        <SeksiBernama label="Bencana" title="Bencana">
          <MetaGrid>
            <MetaItem label="Jenis">{hurufAwal(d.bencana.jenis)}</MetaItem>
            <MetaItem label="Keparahan">
              {LABEL_KEPARAHAN[d.bencana.keparahan]}
            </MetaItem>
            <MetaItem label="Dampak pada pasokan" wide>
              {d.bencana.dampak_pasokan || "Belum dicatat"}
            </MetaItem>
            <MetaItem label="Sumber data" wide>
              {d.bencana.sumber_data || "Belum dicatat"}
            </MetaItem>
          </MetaGrid>
          <p className="text-[13px]">
            {d.fase.length > 0
              ? `${d.fase.length} fase tercatat, terbaru: ${ringkasFase(d)}.`
              : "Belum ada fase tercatat."}
          </p>
          <DaftarGangguan items={d.gangguan_jalan} />
        </SeksiBernama>
      )}

      <SeksiBernama label="Rincian" title="Rincian">
        <MetaGrid>
          <MetaItem label="Kode seri">
            <span className="font-mono text-xs">{d.seri_kode}</span>
          </MetaItem>
          <MetaItem label="Diketahui publik sejak">
            {tanggalBisnis(d.diketahui_pada)}
          </MetaItem>
          <MetaItem label="Asal data">{LABEL_ASAL[d.asal] ?? d.asal}</MetaItem>
          <MetaItem label="Versi">
            <span className="num">{d.versi}</span>
          </MetaItem>
          {d.diajukan_oleh && (
            <MetaItem label="Diajukan oleh">
              {d.diajukan_oleh.nama}
              <span className="block text-xs font-normal text-muted-foreground">
                {waktuWib(d.diajukan_pada)}
              </span>
            </MetaItem>
          )}
          {d.diputuskan_oleh && (
            <MetaItem label="Diputuskan oleh">
              {d.diputuskan_oleh.nama}
              <span className="block text-xs font-normal text-muted-foreground">
                {waktuWib(d.diputuskan_pada)}
              </span>
            </MetaItem>
          )}
          {d.deskripsi && (
            <MetaItem label="Deskripsi" wide>
              <span className="font-normal">{d.deskripsi}</span>
            </MetaItem>
          )}
          {d.catatan && (
            <MetaItem label="Catatan" wide>
              <span className="font-normal">{d.catatan}</span>
            </MetaItem>
          )}
          {d.url_sumber && (
            <MetaItem label="Sumber" wide>
              <TautanLuar url={d.url_sumber}>{d.url_sumber}</TautanLuar>
            </MetaItem>
          )}
        </MetaGrid>
      </SeksiBernama>

      <SeksiBernama label="Pemakaian model" title="Dipakai model">
        <p className="text-[13px]">
          {d.siklus_ml.jumlah === 0 || !d.siklus_ml.terakhir ? (
            "Belum dipakai siklus model mana pun."
          ) : (
            <>
              Dipakai {d.siklus_ml.jumlah.toLocaleString("id-ID")} siklus.
              Terakhir{" "}
              <span className="num">{d.siklus_ml.terakhir.cycle_id}</span>,{" "}
              {waktuWib(d.siklus_ml.terakhir.pada)}.
            </>
          )}
        </p>
      </SeksiBernama>

      <SeksiBernama label="Riwayat perubahan" title="Riwayat perubahan">
        <Riwayat id={d.id} />
      </SeksiBernama>
    </>
  );
}

function ringkasFase(d: PeristiwaDetail): string {
  const f = [...d.fase].sort((a, b) => b.mulai.localeCompare(a.mulai))[0];
  return `${META_FASE[f.fase].label} di ${f.kabupaten.nama}, ${teksRentang(f.mulai, f.selesai)}`;
}

/** Gangguan jalan akibat bencana, dengan tautan ke peta bagi yang boleh membukanya. */
export function DaftarGangguan({ items }: { items: readonly Gangguan[] }) {
  const bolehPeta = useCan("spasial.lihat");
  return (
    <div className="space-y-1 text-[13px]">
      <h4 className="text-xs font-medium text-muted-foreground">
        Gangguan jalan terkait
      </h4>
      {items.length === 0 ? (
        <p className="text-muted-foreground">Belum ada yang dihubungkan.</p>
      ) : (
        <ul className="space-y-1">
          {items.map((g) => (
            <li key={g.id}>
              <span className="font-medium">{g.judul}</span>{" "}
              <span className="text-xs text-muted-foreground">
                {hurufAwal(g.jenis)} · {hurufAwal(g.tingkat)} ·{" "}
                {g.aktif ? "masih aktif" : "sudah selesai"} · sejak{" "}
                {tanggalBisnis(g.mulai)}
              </span>
            </li>
          ))}
        </ul>
      )}
      {bolehPeta && (
        <Link
          href="/peta"
          className="text-data-700 underline-offset-4 hover:underline dark:text-data-300"
        >
          Buka gangguan jalan di peta
        </Link>
      )}
    </div>
  );
}

function Riwayat({ id }: { id: string }) {
  const { data, error, isLoading } = useRiwayatKalender(id);
  if (error)
    return (
      <p role="alert" className="text-[13px] text-destructive">
        Riwayat gagal dimuat: {pesanGalatKalender(error)}
      </p>
    );
  if (isLoading || !data)
    return (
      <p role="status" className="text-[13px] text-muted-foreground">
        Memuat riwayat…
      </p>
    );
  return (
    <ActivityTimeline
      label="Riwayat perubahan"
      empty="Belum ada perubahan tercatat."
      entries={data.map((r, i) => {
        const bidang = bidangAuditBerubah(r.sebelum, r.sesudah);
        return {
          id: `${r.waktu}-${i}`,
          title: hurufAwal(r.aksi.replaceAll(".", " ")),
          meta: `${r.aktor_nama ?? "Sistem"} · ${waktuWib(r.waktu)}${
            bidang.length > 0 ? ` · ${bidang.join(", ")}` : ""
          }`,
          note: r.alasan || undefined,
        };
      })}
    />
  );
}
