import type { Role } from "./roles";

export const PERMISSIONS = [
  "dashboard.operasional",
  "dashboard.eksekutif",
  "harga.input",
  "harga.lihat",
  "harga.validasi",
  "harga.publikasi",
  "harga.ekspor",
  "tugas.lihat_sendiri",
  "tugas.kelola",
  "ews.lihat",
  "ews.akui",
  "ews.eskalasi",
  "ews.atur_ambang",
  "prediksi.lihat",
  "model.kelola",
  "spasial.lihat",
  "logistik.kelola",
  "coldstorage.lihat",
  "coldstorage.kelola",
  "fiskal.lihat",
  "intervensi.lihat",
  "intervensi.kelola",
  "intervensi.setujui",
  "intervensi.setujui_fiskal",
  "brief.lihat",
  "brief.susun",
  "brief.setujui",
  "kpi.lihat",
  "kalender.lihat",
  "kalender.kelola",
  "kalender.setujui",
  "master.lihat",
  "master.ajukan",
  "master.setujui",
  "sumber.lihat",
  "sumber.kelola",
  "pengguna.kelola",
  "impersonasi.kelola",
  "audit.lihat",
] as const;
export type Permission = (typeof PERMISSIONS)[number];

const BACA_STRATEGIS: Permission[] = [
  "dashboard.eksekutif", "dashboard.operasional", "harga.lihat", "harga.ekspor", "ews.lihat",
  "prediksi.lihat", "spasial.lihat", "coldstorage.lihat", "fiskal.lihat", "intervensi.lihat",
  "brief.lihat", "kpi.lihat", "master.lihat", "sumber.lihat", "audit.lihat",
  "kalender.lihat",
];
const KEPUTUSAN_STRATEGIS: Permission[] = ["intervensi.setujui", "brief.setujui"];

/**
 * Matriks peran → izin BAWAAN (katalog + seed). Sejak 02-C (Opsi B) izin yang berlaku dibaca dari basis data dan
 * dibawa token sebagai klaim `permissions` (peran + izin langsung); matriks ini hanya fallback untuk mode mock dan
 * token tanpa klaim (lihat `can`), serta cermin matriks bawaan di API (dijaga sama oleh permissions.test.ts).
 * Prinsip matriks bawaan:
 * - Least privilege: tiap peran hanya izin yang dibutuhkan tugasnya.
 * - Pemisahan tugas (SoD) ditegakkan API per aksi, bukan lewat ketiadaan izin: penginput ≠ validator ≠ publisher,
 *   pengaju ≠ penyetuju, penyusun ≠ penyetuju. Berlaku juga bagi Administrator Sistem.
 * - Persetujuan dukungan fiskal khusus Kanwil DJPb (selain Administrator Sistem yang memegang seluruh katalog).
 */
export const ROLE_PERMISSIONS: Record<Role, readonly Permission[]> = {
  STRATEGIS_FMIPA: [...BACA_STRATEGIS, ...KEPUTUSAN_STRATEGIS, "master.setujui", "kalender.setujui"],
  STRATEGIS_BI: [...BACA_STRATEGIS, ...KEPUTUSAN_STRATEGIS],
  STRATEGIS_BPS: [...BACA_STRATEGIS, ...KEPUTUSAN_STRATEGIS, "master.setujui", "kalender.setujui"],
  STRATEGIS_DJPB: [...BACA_STRATEGIS, ...KEPUTUSAN_STRATEGIS, "intervensi.setujui_fiskal"],

  MANAJER_PROGRAM: [
    "dashboard.operasional", "dashboard.eksekutif", "harga.lihat", "harga.ekspor", "tugas.kelola",
    "ews.lihat", "ews.akui", "ews.eskalasi", "prediksi.lihat", "spasial.lihat", "logistik.kelola",
    "coldstorage.lihat", "fiskal.lihat", "intervensi.lihat", "intervensi.kelola", "brief.lihat",
    "brief.susun", "kpi.lihat", "master.lihat", "master.ajukan", "sumber.lihat", "audit.lihat",
    "kalender.lihat", "kalender.kelola",
  ],
  MANAJER_DATA: [
    "dashboard.operasional", "harga.lihat", "harga.publikasi", "harga.ekspor", "ews.lihat", "ews.akui",
    "ews.eskalasi", "ews.atur_ambang", "prediksi.lihat", "model.kelola", "spasial.lihat",
    "intervensi.lihat", "brief.lihat", "kpi.lihat", "master.lihat", "master.ajukan", "sumber.lihat",
    "sumber.kelola", "audit.lihat",
    "kalender.lihat", "kalender.kelola",
  ],
  MANAJER_KEBIJAKAN: [
    "dashboard.operasional", "dashboard.eksekutif", "harga.lihat", "ews.lihat", "prediksi.lihat",
    "spasial.lihat", "fiskal.lihat", "intervensi.lihat", "intervensi.kelola", "brief.lihat",
    "brief.susun", "kpi.lihat",
    "kalender.lihat",
  ],
  MANAJER_PEMBIAYAAN: [
    "dashboard.operasional", "dashboard.eksekutif", "harga.lihat", "spasial.lihat", "coldstorage.lihat",
    "fiskal.lihat", "intervensi.lihat", "brief.lihat", "kpi.lihat",
    "kalender.lihat",
  ],
  MANAJER_RISIKO: [
    "dashboard.operasional", "harga.lihat", "harga.publikasi", "harga.ekspor", "ews.lihat", "ews.akui",
    "ews.eskalasi", "coldstorage.lihat", "intervensi.lihat", "kpi.lihat", "master.lihat", "audit.lihat",
    "kalender.lihat",
  ],
  MANAJER_MUTU: [
    "dashboard.operasional", "harga.lihat", "ews.lihat", "prediksi.lihat", "coldstorage.lihat",
    "coldstorage.kelola", "intervensi.lihat", "intervensi.kelola", "kpi.lihat",
    "kalender.lihat",
  ],

  OPS_KOORDINATOR: [
    "dashboard.operasional", "harga.input", "harga.lihat", "harga.validasi", "tugas.kelola",
    "tugas.lihat_sendiri", "ews.lihat", "ews.akui", "spasial.lihat", "intervensi.lihat", "master.lihat",
    "kalender.lihat",
  ],
  OPS_AGREGATOR: [
    "dashboard.operasional", "harga.input", "harga.lihat", "tugas.lihat_sendiri", "ews.lihat",
    "coldstorage.lihat", "coldstorage.kelola", "logistik.kelola", "intervensi.lihat",
    "kalender.lihat",
  ],
  OPS_MAHASISWA: ["harga.input", "tugas.lihat_sendiri"],

  // ADMIN_SISTEM (superadmin) memegang seluruh katalog, termasuk izin yang ditambahkan kelak; API menjaminnya saat
  // runtime. `impersonasi.kelola` tetap eksklusif miliknya: API Go menolaknya bagi peran lain, lewat matriks maupun izin langsung.
  ADMIN_SISTEM: [...PERMISSIONS],
};

/** Peran yang kolomnya di matriks akses hanya baca: selalu memegang seluruh izin, API menolak pengurangannya. */
export const peranIzinTerkunci = (role: Role) => role === "ADMIN_SISTEM";

const cache = new Map<Role, Set<Permission>>();
function izinBawaan(role: Role, perm: Permission): boolean {
  let set = cache.get(role);
  if (!set) {
    set = new Set(ROLE_PERMISSIONS[role]);
    cache.set(role, set);
  }
  return set.has(perm);
}

/**
 * Pemegang izin: peran beserta daftar izin efektif dari klaim token (peran + izin langsung yang berlaku saat
 * token terbit). `permissions` kosong/undefined berarti klaim tidak ada (mode mock, token lama): pakai matriks bawaan.
 * `permissions: []` berarti sungguh tanpa izin, bukan "tidak ada klaim".
 */
export interface PemegangIzin {
  role: Role;
  permissions?: readonly string[] | null;
}

const setKlaim = new WeakMap<readonly string[], ReadonlySet<string>>();
function izinKlaim(permissions: readonly string[]): ReadonlySet<string> {
  let set = setKlaim.get(permissions);
  if (!set) {
    set = new Set(permissions);
    setKlaim.set(permissions, set);
  }
  return set;
}

/**
 * Apakah subjek memiliki izin. Subjek berupa pengguna sesi (`{ role, permissions }`) memakai izin efektif dari token;
 * berupa peran saja (mode mock, pemanggil tanpa sesi) memakai matriks bawaan. API Go tetap otoritatif.
 */
export function can(subject: Role | PemegangIzin | null | undefined, perm: Permission): boolean {
  if (!subject) return false;
  if (typeof subject === "string") return izinBawaan(subject, perm);
  if (subject.permissions) return izinKlaim(subject.permissions).has(perm);
  return izinBawaan(subject.role, perm);
}

export function canAll(subject: Role | PemegangIzin | null | undefined, perms: Permission[]) {
  return perms.every((p) => can(subject, p));
}
