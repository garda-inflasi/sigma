/**
 * Pemetaan EWS dari representasi API (snake_case) ke model UI.
 * Endpoint: GET /v1/ews, GET /v1/ews/aturan.
 */

import type { EwsAlert, JenisEws, StatusEws } from "@/lib/data/types";
import type { Severity } from "@/lib/design/tokens";
import { formatWilayah } from "./cold-storage";

export interface EwsAlertResponse {
  /** ID BIGINT sebagai string desimal ("12"). */
  id: string;
  /** Kode tampilan (ID lama, mis. EWS-0901); baris yang dibuat tanpa kode bernilai null. */
  kode?: string | null;
  severity: Severity;
  jenis: JenisEws;
  judul: string;
  pesan: string;
  komoditas_kode: string | null;
  komoditas_nama: string | null;
  kabupaten_kode: string;
  /** Nama resmi kabupaten/kota, mis. "KOTA BANDA ACEH". */
  wilayah: string;
  nilai: number;
  satuan_nilai: string;
  skor_dampak: number;
  status: StatusEws;
  sumber: string;
  dibuat_pada: string;
  diakui_oleh_id?: string | null;
  diakui_pada?: string | null;
  aturan_id?: string | null;
  /** Kode tampilan aturan pemicu (mis. ATR-LH-CBM-KRT). */
  aturan_kode?: string | null;
  dieskalasi_pada?: string | null;
  selesai_pada?: string | null;
  /** Ambang aturan yang terlewati, dalam `satuan_nilai`. */
  nilai_ambang?: number | null;
  sumber_data?: string | null;
  /** Cara alert ditutup; null selama masih aktif. */
  penutupan?: "SELESAI" | "DIABAIKAN" | null;
}

/** Satu perubahan status alert (GET /v1/ews/{id}/riwayat); oleh kosong berarti sistem. `id` string desimal. */
export interface EwsRiwayatResponse {
  id: string;
  dari: StatusEws | null;
  ke: StatusEws;
  oleh_id: string | null;
  oleh_nama: string | null;
  waktu: string;
  catatan: string;
}

export interface EwsRiwayat {
  id: string;
  dari?: StatusEws;
  ke: StatusEws;
  olehNama?: string;
  waktu: string;
  catatan: string;
}

/** Alert lengkap dari GET /v1/ews/{id}: baris daftar ditambah jejak pengakuan, eskalasi, dan penutupan. */
export interface EwsDetail extends EwsAlert {
  aturanId?: string;
  aturanKode?: string;
  diakuiPada?: string;
  dieskalasiPada?: string;
  selesaiPada?: string;
  nilaiAmbang?: number;
  sumberData?: string;
  diabaikan?: boolean;
}

export interface EwsAturanResponse {
  id: string;
  kode?: string | null;
  komoditas_kode: string | null;
  komoditas_nama: string | null;
  kabupaten_kode: string | null;
  jenis: JenisEws;
  ambang_waspada: number;
  ambang_siaga: number;
  ambang_kritis: number;
  jendela_hari: number;
  cooldown_jam: number;
  kanal: string[];
  aktif: boolean;
  keterangan: string;
  versi: number;
}

export interface EwsAturan {
  id: string;
  /** Kode tampilan (mis. ATR-LH-CBM-KRT); alias rute lama. */
  kode?: string;
  komoditasKode?: string;
  komoditasNama?: string;
  kabupatenKode?: string;
  jenis: JenisEws;
  waspada: number;
  siaga: number;
  kritis: number;
  jendelaHari: number;
  cooldownJam: number;
  kanal: string[];
  aktif: boolean;
  keterangan: string;
  /** Versi yang dibaca; dikirim kembali saat menyimpan (optimistic locking, 409 bila usang). */
  versi: number;
}

/** Nilai yang dapat diubah pada aturan ambang (PUT /v1/ews/aturan/{id}). */
export interface UbahAturanInput {
  waspada: number;
  siaga: number;
  kritis: number;
  jendelaHari: number;
  cooldownJam: number;
  kanal: string[];
  aktif: boolean;
  keterangan: string;
  versi: number;
}

/** Ringkasan satu putaran rule engine (POST /v1/ews/evaluasi). */
export interface EvaluasiEws {
  aturan: number;
  diukur: number;
  dibuat: number;
  dinaikkan: number;
  dilewati: number;
  diredam: number;
  galat: number;
}

export const KANAL_EWS = ["DASHBOARD", "PUSH", "EMAIL", "WHATSAPP"] as const;

const SATUAN: readonly EwsAlert["satuanNilai"][] = ["%", "mm", "ton", "poin"];

const JENIS: readonly JenisEws[] = [
  "LONJAKAN_HARGA",
  "KELANGKAAN_STOK",
  "ANOMALI_CUACA",
  "OVER_SUPPLY",
  "ANOMALI_DATA",
  "DEVIASI_PREDIKSI",
  "GANGGUAN_LOGISTIK",
];

/** Jenis yang belum dikenal versi web ini tampil sebagai anomali data, bukan menjatuhkan halaman. */
export const toJenisEws = (jenis: string): JenisEws => JENIS.find((j) => j === jenis) ?? "ANOMALI_DATA";

export function toEwsAlert(r: EwsAlertResponse): EwsAlert {
  return {
    id: r.id,
    kode: r.kode ?? undefined,
    severity: r.severity,
    jenis: toJenisEws(r.jenis),
    judul: r.judul,
    komoditasKode: r.komoditas_kode ?? undefined,
    komoditasNama: r.komoditas_nama ?? undefined,
    kabupatenKode: r.kabupaten_kode,
    wilayah: formatWilayah(r.wilayah),
    nilai: r.nilai,
    satuanNilai: SATUAN.find((s) => s === r.satuan_nilai) ?? "%",
    pesan: r.pesan,
    waktu: r.dibuat_pada,
    status: r.status,
    skorDampak: r.skor_dampak,
    sumber: r.sumber,
  };
}

export function toEwsDetail(r: EwsAlertResponse): EwsDetail {
  return {
    ...toEwsAlert(r),
    aturanId: r.aturan_id ?? undefined,
    aturanKode: r.aturan_kode ?? undefined,
    diakuiPada: r.diakui_pada ?? undefined,
    dieskalasiPada: r.dieskalasi_pada ?? undefined,
    selesaiPada: r.selesai_pada ?? undefined,
    nilaiAmbang: r.nilai_ambang ?? undefined,
    sumberData: r.sumber_data ?? undefined,
    diabaikan: r.penutupan === "DIABAIKAN" || undefined,
  };
}

export function toEwsRiwayat(r: EwsRiwayatResponse): EwsRiwayat {
  return { id: r.id, dari: r.dari ?? undefined, ke: r.ke, olehNama: r.oleh_nama ?? undefined, waktu: r.waktu, catatan: r.catatan };
}

export function toEwsAturan(r: EwsAturanResponse): EwsAturan {
  return {
    id: r.id,
    kode: r.kode ?? undefined,
    komoditasKode: r.komoditas_kode ?? undefined,
    komoditasNama: r.komoditas_nama ?? undefined,
    kabupatenKode: r.kabupaten_kode ?? undefined,
    jenis: toJenisEws(r.jenis),
    waspada: r.ambang_waspada,
    siaga: r.ambang_siaga,
    kritis: r.ambang_kritis,
    jendelaHari: r.jendela_hari,
    cooldownJam: r.cooldown_jam,
    kanal: r.kanal,
    aktif: r.aktif,
    keterangan: r.keterangan,
    versi: r.versi,
  };
}

/** Badan permintaan PUT /v1/ews/aturan/{id}. */
export function toUbahAturanBody(i: UbahAturanInput) {
  return {
    versi: i.versi,
    ambang_waspada: i.waspada,
    ambang_siaga: i.siaga,
    ambang_kritis: i.kritis,
    jendela_hari: i.jendelaHari,
    cooldown_jam: i.cooldownJam,
    kanal: i.kanal,
    aktif: i.aktif,
    keterangan: i.keterangan,
  };
}

/**
 * Apakah rujukan dari tautan (`/ews/<id>`) menunjuk alert ini? Tautan baru memakai ID desimal; tautan lama
 * dari email atau push yang sudah terkirim memakai kode (EWS-0901), yang tetap berlaku sebagai alias.
 */
export function cocokRujukanAlert(a: Pick<EwsAlert, "id" | "kode">, rujukan: string | null | undefined): boolean {
  if (!rujukan) return false;
  return a.id === rujukan || a.kode === rujukan;
}

/** Galat bila ambang tidak positif dan menaik (waspada < siaga < kritis); null bila sah. */
export function validasiAmbang(i: Pick<UbahAturanInput, "waspada" | "siaga" | "kritis">): string | null {
  if (![i.waspada, i.siaga, i.kritis].every(Number.isFinite) || i.waspada <= 0) return "Ambang harus berupa angka positif.";
  if (!(i.waspada < i.siaga && i.siaga < i.kritis)) return "Urutan ambang harus waspada < siaga < kritis.";
  return null;
}

/** Satuan ambang per jenis alert: cuaca dalam mm, gangguan jalan dalam poin, selebihnya dalam %. */
export function satuanAmbang(jenis: JenisEws): string {
  if (jenis === "ANOMALI_CUACA") return "mm";
  return jenis === "GANGGUAN_LOGISTIK" ? "poin" : "%";
}

/** Kanal notifikasi yang dapat diatur pengguna (dikirim lewat outbox). */
export type KanalNotifikasi = "EMAIL" | "PUSH";

export interface PreferensiResponse {
  kanal: KanalNotifikasi;
  severity_min: Severity;
  aktif: boolean;
  /** false: server belum mengonfigurasi pengiriman nyata untuk kanal ini (notifikasi hanya dicatat). */
  tersedia: boolean;
}

export interface PreferensiNotifikasiResponse {
  preferensi: PreferensiResponse[];
  vapid_public_key: string;
}

export interface PreferensiNotifikasi {
  kanal: KanalNotifikasi;
  severityMin: Severity;
  aktif: boolean;
  tersedia: boolean;
}

export interface PreferensiView {
  preferensi: PreferensiNotifikasi[];
  /** Kunci publik VAPID untuk berlangganan Web Push; kosong bila push tidak dikonfigurasi. */
  vapidPublicKey: string;
}

export function toPreferensiView(r: PreferensiNotifikasiResponse): PreferensiView {
  return {
    preferensi: r.preferensi.map((p) => ({ kanal: p.kanal, severityMin: p.severity_min, aktif: p.aktif, tersedia: p.tersedia })),
    vapidPublicKey: r.vapid_public_key,
  };
}

/** Badan PUT /v1/ews/notifikasi/preferensi. */
export function toPreferensiBody(prefs: Pick<PreferensiNotifikasi, "kanal" | "severityMin" | "aktif">[]) {
  return { preferensi: prefs.map((p) => ({ kanal: p.kanal, severity_min: p.severityMin, aktif: p.aktif })) };
}

/** Badan PUT /v1/ews/notifikasi/langganan-push dari PushSubscription.toJSON(); null bila tidak lengkap. */
export function toLanggananPushBody(sub: { endpoint?: string; keys?: Record<string, string> }) {
  const { endpoint, keys } = sub;
  if (!endpoint || !keys?.p256dh || !keys.auth) return null;
  return { endpoint, p256dh: keys.p256dh, auth: keys.auth };
}

/** Badan DELETE /v1/ews/notifikasi/langganan-push: server mengenali langganan dari endpoint-nya. */
export function toBatalPushBody(endpoint: string) {
  return { endpoint };
}

/** Kunci VAPID (base64url) → bytes untuk pushManager.subscribe. */
export function kunciVapidKeBytes(base64Url: string): Uint8Array {
  const padded = base64Url.replace(/-/g, "+").replace(/_/g, "/").padEnd(Math.ceil(base64Url.length / 4) * 4, "=");
  return Uint8Array.from(atob(padded), (c) => c.charCodeAt(0));
}
