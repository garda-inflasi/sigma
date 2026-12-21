# AI Garda Inflasi — Design System & Mobile Reference (`design.md`)

> **Sumber kebenaran webapp:** [globals.css](../apps/web/src/app/globals.css), [layout.tsx](../apps/web/src/app/layout.tsx), [tokens.ts](../apps/web/src/lib/design/tokens.ts), [presets.ts](../apps/web/src/lib/motion/presets.ts), [field-shell.tsx](../apps/web/src/components/lapangan/field-shell.tsx), [offline-indicator.tsx](../apps/web/src/components/lapangan/offline-indicator.tsx), [status-badge.tsx](../apps/web/src/components/garda/status-badge.tsx), dan [brand-mark.tsx](../apps/web/src/components/layout/brand-mark.tsx).
>
> **Gaya visual:** **v2 "Clean Clinical"** — datar, tenang, padat informasi, putih/near-black netral dengan aksen *deep clinical teal*, garis rambut (`1px`), tanpa efek *glass blur*, dan bayangan nyaris tak terlihat (hanya elemen melayang yang terangkat).

---

## 1. Identitas & Brand Mark

- **Nama produk:** `AI Garda Inflasi` (mode lapangan/mobile: **`Garda Lapangan`**).
- **Deskripsi:** Platform terintegrasi pengendalian inflasi daerah berbasis data & rantai pasok (FMIPA USK × Kanwil DJPb).
- **Logo (`BrandMark`, `36×36` viewBox):**
  - Wadah: kotak membulat `rx="9"` berwarna near-black `#18181b`.
  - Garis koridor putus-putus: `#5eead4` (`opacity 0.4`, `strokeWidth 1.2`, dash `2 2.4`).
  - Kurva harga yang "dijinakkan": `#2dd4bf` (`strokeWidth 2.2`, *round linecap*).
  - Titik akhir: lingkaran putih `#ffffff` (`r="2.1"`).
- **Bahasa UI:** Bahasa Indonesia ringkas, aktif, non-teknis untuk petugas lapangan (hindari jargon sistem di layar utama).
- **Ikonografi:** `lucide-react` (outline `strokeWidth ~1.75–2`, ukuran standar `16px` inline, `20px` bottom nav / aksi sentuh).

---

## 2. Palet Warna

### 2.1 Netral & Permukaan (*Light* & *Dark Mode*)

| Token Semantik | Light Mode | Dark Mode | Kegunaan Mobile |
| --- | --- | --- | --- |
| `background` | `#f8f9fa` | `#0c0d10` | Latar layar utama |
| `foreground` | `#111827` | `#ecedef` | Teks utama |
| `card` | `#ffffff` | `#131418` | Kartu, panel, header bar |
| `popover` | `#ffffff` | `#16171c` | Bottom sheet, modal, toast, bottom nav melayang |
| `primary` | `#18181b` | `#f4f4f5` | Tombol aksi utama, tab aktif bottom nav (light) |
| `primary-foreground` | `#fafafa` | `#18181b` | Teks/ikon di atas `primary` |
| `secondary` / `muted` | `#f3f4f6` | `#1b1c22` | Sub-panel, chip nonaktif, latar input disabled |
| `muted-foreground` | `#6b7280` | `#8b8f98` | Label sekunder, timestamp, helper text |
| `accent` | `#f0fdfa` | `rgba(45, 212, 191, 0.12)` | Highlight pilihan, fokus aktif |
| `accent-foreground` | `#0f766e` | `#5eead4` | Teks/ikon di atas `accent` |
| `destructive` | `#dc2626` | `#f87171` | Aksi hapus, error kritis |
| `border` | `#eaecef` | `#24262d` | Garis rambut kartu & divider (`1px`) |
| `input` | `#e2e5e9` | `#2c2f37` | Divider dalam form |
| `control-border` | `#8b919c` | `#62666f` | Border kontrol form (kontras ≥ `3:1` WCAG 1.4.11) |
| `ring` | `#0d9488` | `#2dd4bf` | Cincin fokus input / aksesibilitas (`2px`) |

### 2.2 Skala Warna Merek

| Skala | 50 | 100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 | 950 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| **`navy` (tinta netral)** | `#f8f9fa` | `#f1f3f5` | `#eaecef` | `#d1d5db` | `#9ca3af` | `#6b7280` | `#4b5563` | `#374151` | `#18181b` | `#111827` | `#09090b` |
| **`data` (clinical teal)** | `#f0fdfa` | `#ccfbf1` | `#99f6e4` | `#5eead4` | `#2dd4bf` | `#14b8a6` | `#0d9488` | `#0f766e` | `#115e59` | `#134e4a` | `#042f2e` |
| **`mist` (kanvas)** | `#fafafb` | `#f8f9fa` | `#eaecef` | `#d9dce1` | `#b5bac3` | — | — | — | — | — | — |

> **Catatan dark mode di lapangan:** tab aktif bottom nav memakai `#0d9488` (`data-600`) dengan teks putih agar kontras tinggi di layar OLED.

### 2.3 Warna Semantik Status (*Pastel Pill*)

Setiap badge status menggunakan **latar lembut (`soft`) + tinta pekat (`ink`) + titik bulat kecil (`6px`, `base`)**.

| Tone | Light `base` | Light `soft` | Light `ink` | Dark `soft` | Dark `ink` |
| --- | --- | --- | --- | --- | --- |
| **`normal`** (stabil / terpublikasi / online) | `#10b981` | `#ecfdf5` | `#059669` | `rgba(16, 185, 129, 0.14)` | `#34d399` |
| **`waspada`** (pending / menunggu validasi / basi) | `#f59e0b` | `#fffbeb` | `#d97706` | `rgba(245, 158, 11, 0.14)` | `#fbbf24` |
| **`defisit`** (ditolak / konflik / error / tekanan) | `#ef4444` | `#fef2f2` | `#dc2626` | `rgba(239, 68, 68, 0.14)` | `#f87171` |
| **`surplus`** (turun tajam / surplus pangan) | `#3b82f6` | `#eff6ff` | `#2563eb` | `rgba(59, 130, 246, 0.14)` | `#60a5fa` |
| **`kritis`** (EWS kritis) | `#dc2626` | `#fef2f2` | `#b91c1c` | `rgba(220, 38, 38, 0.20)` | `#fda4af` |
| **`data`** (syncing / divalidasi / info) | `#0d9488` | `#f0fdfa` | `#0f766e` | `rgba(20, 184, 166, 0.15)` | `#5eead4` |
| **`netral`** (draf / offline tanpa antrean) | `#b5bac3` | `#f8f9fa` | `#6b7280` | `rgba(255, 255, 255, 0.05)` | `#8b8f98` |

### 2.4 Warna Siklus Ekonomi Ambient (`data-siklus`)

Seluruh aksen status global mobile dapat mengikuti status siklus ekonomi aktif dari `GET /v1/siklus/aktif`:
- **`normal`:** base `#10b981`, soft `#ecfdf5` (dark `14%`), ink `#059669` (dark `#34d399`).
- **`tekanan`:** base `#ef4444`, soft `#fef2f2` (dark `14%`), ink `#dc2626` (dark `#f87171`).
- **`surplus`:** base `#3b82f6`, soft `#eff6ff` (dark `14%`), ink `#2563eb` (dark `#60a5fa`).

### 2.5 Skala Heatmap Perubahan Harga (`heatTone`, Δ% vs rata-rata 7 hari)

| Rentang Δ% | Label | Fill | Ink |
| --- | --- | --- | --- |
| `≤ -8%` | Turun tajam | `#bfdbfe` | `#1d4ed8` |
| `-8% < Δ ≤ -3%` | Turun | `#dbeafe` | `#2563eb` |
| `-3% < Δ < +3%` | Stabil | `#d1fae5` | `#059669` |
| `+3% ≤ Δ < +7%` | Naik | `#fef3c7` | `#d97706` |
| `+7% ≤ Δ < +12%` | Naik tajam | `#fde68a` | `#b45309` |
| `≥ +12%` | Lonjakan | `#fecaca` | `#dc2626` |

---

## 3. Tipografi

| Peran | Font Family | Weight | Catatan Mobile |
| --- | --- | --- | --- |
| **UI & Body (`sans`)** | `Inter` (fallback system sans) | 400, 500, 600 | Wajib aktifkan **tabular numbers** (`tnum` / `fontVariant: ['tabular-nums']`) untuk seluruh angka harga & progres |
| **Heading (`display`)** | `Plus Jakarta Sans` | 500, 600, 700, 800 | Judul halaman, kartu utama, header sheet |
| **Chrome / Nav (`chrome`)** | `IBM Plex Sans` | 400, 500, 600 | Header bar, label navigasi, badge struktural *(tanpa fitur `cv11`/`ss03`)* |
| **Kode / ID (`mono`)** | `JetBrains Mono` | 400, 500, 600 | Kode pasar/komoditas (`CBM-KRT`), nominal monospaced bila diperlukan |

### Skala Ukuran Tipe

| Token | Ukuran | Line Height | Letter Spacing | Pemakaian |
| --- | --- | --- | --- | --- |
| `display-2xl` | `52px` (`3.25rem`) | `1.04` | `-0.035em` | Hero KPI web (opsional di tablet) |
| `display-xl` | `40px` (`2.5rem`) | `1.08` | `-0.03em` | Angka harga utama di layar konfirmasi/input |
| `display-lg` | `28px` (`1.75rem`) | `1.15` | `-0.025em` | Angka KPI besar / nominal input |
| `display-md` | `20px` (`1.25rem`) | `1.30` | `-0.015em` | **Judul halaman** |
| `display-sm` | `14px` (`0.875rem`) | `1.35` | `-0.006em` | Header seksi / judul kartu |
| `body` | `13px`–`14px` | `1.45` | `0` | Teks isi & item daftar (mobile min `13px`–`14px`) |
| `caption` | `12px` (`0.75rem`) | `1.35` | `0` | Label badge, metadata, timestamp |
| `2xs` / nav | `11px` (`0.6875rem`) | `16px` | `0` | Label tab bottom navigation |
| `counter` | `10px` | `1` | `0` | Counter antrean pending di badge bulat |

---

## 4. Spasi, Radius & Elevasi

### 4.1 Radius Sudut
- **Chip / badge / tombol kecil (`md`):** `6px` (`0.375rem`)
- **Kartu / input / sub-panel (`lg` / `xl`):** `8px` (`0.5rem`) — *pada shell mobile lapangan, floating header & bottom nav memakai `12px` (`rounded-xl` di RN/Flutter)*
- **Modal / bottom sheet / drawer (`modal`):** `12px` (`0.75rem`)
- **Pil status sinkronisasi / avatar / dot / badge angka:** `9999px` (full pill)

### 4.2 Elevasi & Bayangan (*Flat Clinical*)
- **Kartu standar (`glass`):** `background: card`, `border: 1px solid border`, shadow `0 1px 2px rgba(16, 24, 40, 0.04)` (`ambient-xs`).
- **Sub-panel / kolom (`glass-subtle`):** `background: secondary`, `border: 1px solid border`, tanpa bayangan.
- **Elemen melayang (`glass-strong` — bottom nav, bottom sheet, toast, banner):** `background: popover`, `border: 1px solid border`, shadow `0 12px 32px -8px rgba(16, 24, 40, 0.16), 0 2px 6px -2px rgba(16, 24, 40, 0.06)` (`ambient-lg`).
- **Glow fokus input:** teal `0 0 0 3px rgba(13, 148, 136, 0.16)` · error `0 0 0 3px rgba(220, 38, 38, 0.14)` · waspada `0 0 0 3px rgba(217, 119, 6, 0.16)`.

### 4.3 Spacing & Safe Area Mobile
- **Padding horizontal layar:** `16px` (`px-4`).
- **Lebar referensi kolom tunggal:** `max-width: 448px` (`max-w-md`) terpusat pada layar lebar.
- **Safe area atas (header):** `max(safeAreaTop, 12px)`.
- **Safe area bawah (bottom nav):** `max(safeAreaBottom, 12px)`.
- **Target sentuh minimum:** **`44×44 px`** (tombol ikon header `40–44px`, tab bottom nav tinggi **`56px`**).
- **Padding bawah konten scroll:** beri ruang ≥ `100–176px` (`bottom nav + safe area`) agar item terakhir tidak pernah tertutup navigasi melayang.

---

## 5. Layout Shell Mobile (`FieldShell` → Native Mobile)

Mengikuti implementasi live di [field-shell.tsx](../apps/web/src/components/lapangan/field-shell.tsx):

```text
┌────────────────────────────────────┐
│  [Logo]  Halo, Aulia    [● Sync] [Avatar] │  ← Sticky Floating Header (h=56px, r=12px)
│          Kota Banda Aceh                  │
├────────────────────────────────────┤
│  [Banner Offline gelap #18181b bila putus]│  ← Muncul animasi expand/collapse
│                                           │
│  Konten halaman (scrollable, px=16px)     │
│  - Kartu datar putih + border #eaecef     │
│  - Angka tabular-nums                     │
│  - Bottom sheet untuk detail tugas        │
│                                           │
├────────────────────────────────────┤
│ [Input harga]   [Riwayat (2)]   [Tugas]   │  ← Floating Bottom Nav (h=56px+pad 6px)
└────────────────────────────────────┘
```

- **Header melayang (`56px`):**
  - Kiri: `BrandMark` (`32×32`) + sapaan singkat (`Halo, <Nama Depan>`) + nama wilayah tugas (`Kota Banda Aceh` / `Seluruh Aceh`).
  - Kanan: **Pil Status Sinkron (`OfflineIndicator`)** yang bisa diketuk untuk sinkronisasi manual + avatar/menu **Profil** (bisa dikembangkan menjadi tab ke-4 **`Profil`** di native app agar lebih mudah dijangkau satu tangan).
- **Banner Offline:**
  - Latar `#18181b` (`navy-800`), teks putih, ikon `CloudOff`, radius `12px`, menjelaskan data tetap tersimpan aman di perangkat dan akan dikirim saat sinyal kembali.
- **Bottom Navigation melayang:**
  - Web PWA saat ini: 3 tab (`Input harga`, `Riwayat` + badge counter kuning `#f59e0b`, `Tugas`).
  - Rekomendasi native mobile app: 4 tab (`Tugas`, `Input`, `Riwayat` + badge counter, `Profil`) dengan indikator pil aktif `layoutId` spring (`#18181b` di light mode, `#0d9488` di dark mode).

---

## 6. Komponen Inti & Status Mapping

### 6.1 Pil Status Sinkronisasi (`OfflineIndicator`)

| Kondisi | Ikon | Label | Tone / Warna |
| --- | --- | --- | --- |
| Offline (ada antrean) | `CloudOff` | `Offline, X tersimpan` | `mist-200` / `#18181b` |
| Offline (kosong) | `CloudOff` | `Offline` | `mist-200` / `#18181b` |
| Sedang mengirim | `RefreshCw` *(spin `1.4s`)* | `Mengirim X` | `data-50` / `data-700` |
| Ada konflik `409` | `AlertTriangle` | `X perlu dicek` | `defisit-soft` / `defisit-ink` |
| Pending menunggu | `UploadCloud` | `X belum terkirim` | `waspada-soft` / `waspada-ink` |
| Semua terkirim | `Check` | `Semua terkirim` | `normal-soft` / `normal-ink` |

### 6.2 Pemetaan Status Entri Harga (`STATUS_ENTRI`)

| Status Server | Label UI | Tone |
| --- | --- | --- |
| `DRAF` | Draf | `netral` |
| `DIAJUKAN` | Menunggu validasi | `waspada` |
| `DIVALIDASI` | Divalidasi | `data` |
| `DIPUBLIKASI` | Dipublikasi | `normal` |
| `DITOLAK` | Ditolak | `defisit` |

### 6.3 Pemetaan Status Peringatan Dini (`STATUS_EWS`)

| Status Server | Label UI | Tone |
| --- | --- | --- |
| `BARU` | Baru | `defisit` |
| `DIAKUI` | Diakui | `data` |
| `DIESKALASI` | Dieskalasi | `waspada` |
| `SELESAI` | Selesai | `normal` |

### 6.4 Pemetaan Severity (`severityMeta`)

| Severity | Label | Tone | Warna | Rank |
| --- | --- | --- | --- | --- |
| `INFO` | Info | `data` | `#14b8a6` | 0 |
| `WASPADA` | Waspada | `waspada` | `#f59e0b` | 1 |
| `SIAGA` | Siaga | `defisit` | `#ef4444` | 2 |
| `KRITIS` | Kritis | `kritis` | `#dc2626` | 3 |

### 6.5 Komponen Pola Utama di Mobile
- **Detail Tugas (`TugasDetailSheet`):** gunakan **bottom sheet** (bukan pindah halaman penuh) agar tetap instan dan berjalan mulus saat offline; berisi progres (`jumlah_selesai/target`), tenggat, daftar komoditas (`terisi` vs `Belum diisi`), dan tombol utama **"Mulai isi"**.
- **Modal Kode Etik (`KodeEtikModal`):** muncul sekali per versi (`v1.0`) sebelum pengiriman harga pertama; tombol setuju nonaktif sampai checkbox pernyataan dicentang.
- **Form Input Harga (`PriceInputForm`):** langkah terpandu (Pilih pasar → Pilih komoditas → Masukkan nominal Rupiah integer → Status GPS geofence + perbandingan median 7 hari → Foto bukti terkompresi < 5 MB → Simpan/Kirim).
- **Shimmer Skeleton:** latar `#eef0f3` (dark `rgba(255,255,255,0.06)`) dengan sapuan cahaya `1.6s`.

---

## 7. Gerak & Animasi (`motion/presets.ts`)

Prinsip: **gerak menjawab aksi pengguna**; hormati *reduced motion* sistem (`prefers-reduced-motion` / `AccessibilityInfo.isReduceMotionEnabled`).

| Nama | Parameter | Kegunaan Mobile |
| --- | --- | --- |
| **Easing `garda`** | `cubic-bezier(0.22, 1, 0.36, 1)` | Transisi halaman, fade-up (`440ms`), stagger daftar (`30ms` maks 12 baris) |
| **Spring `soft`** | `stiffness: 240, damping: 28, mass: 0.9` | Kartu, bottom sheet, expand banner offline |
| **Spring `snappy`** | `stiffness: 420, damping: 30` | Tombol (`tap scale 0.975`), toggle, chip, pil sinkron |
| **Spring `bouncy`** | `stiffness: 440, damping: 22, mass: 0.85` | Pop-in badge baru, marker peta |
| **Spring `layout`** | `stiffness: 360, damping: 32` | Indikator pil aktif berpindah antar tab bottom nav |
| **Indikator `live`** | `2s ease-out infinite` ring pulse | Sinyal aktif / denyut EWS |

---

## 8. Pemetaan Token Siap Pakai (React Native / Flutter)

### React Native / Expo (`theme.ts`)
```ts
export const colors = {
  bg: "#f8f9fa",
  card: "#ffffff",
  popover: "#ffffff",
  fg: "#111827",
  primary: "#18181b",
  primaryFg: "#fafafa",
  secondary: "#f3f4f6",
  mutedFg: "#6b7280",
  border: "#eaecef",
  controlBorder: "#8b919c",
  ring: "#0d9488",
  teal: { 50: "#f0fdfa", 400: "#2dd4bf", 500: "#14b8a6", 600: "#0d9488", 700: "#0f766e" },
  normal: { base: "#10b981", soft: "#ecfdf5", ink: "#059669" },
  waspada: { base: "#f59e0b", soft: "#fffbeb", ink: "#d97706" },
  defisit: { base: "#ef4444", soft: "#fef2f2", ink: "#dc2626" },
  surplus: { base: "#3b82f6", soft: "#eff6ff", ink: "#2563eb" },
  kritis: { base: "#dc2626", soft: "#fef2f2", ink: "#b91c1c" },
} as const;

export const radius = { md: 6, lg: 8, modal: 12, full: 9999 } as const;
```

### Flutter (`ThemeData` token ringkas)
- `scaffoldBackgroundColor`: `Color(0xFFF8F9FA)` (dark: `Color(0xFF0C0D10)`)
- `cardColor`: `Color(0xFFFFFFFF)` (dark: `Color(0xFF131418)`)
- `colorScheme.primary`: `Color(0xFF18181B)` (dark: `Color(0xFFF4F4F5)`)
- `colorScheme.secondary` / fokus: `Color(0xFF0D9488)` (dark: `Color(0xFF2DD4BF)`)
- `colorScheme.error`: `Color(0xFFDC2626)` (dark: `Color(0xFFF87171)`)
- `dividerColor`: `Color(0xFFEAECEF)` (dark: `Color(0xFF24262D)`)
- Border default kartu: `Border.all(color: dividerColor, width: 1)`, `BorderRadius.circular(8)` (modal/nav: `12`).
- Font family: `Inter` (`FontFeature.tabularFigures()` pada angka), heading `Plus Jakarta Sans`, chrome/nav `IBM Plex Sans`, kode `JetBrains Mono`.
