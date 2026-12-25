import type { Metadata, Viewport } from "next";
import {
  IBM_Plex_Sans,
  Inter,
  JetBrains_Mono,
  Plus_Jakarta_Sans,
} from "next/font/google";
import { headers } from "next/headers";
import { getSession } from "@/lib/auth/session";
import { HEADER_NONCE } from "@/lib/keamanan/csp";
import { Providers } from "./providers";
import "./globals.css";

const inter = Inter({
  subsets: ["latin"],
  variable: "--font-inter",
  display: "swap",
});
const jakarta = Plus_Jakarta_Sans({
  subsets: ["latin"],
  variable: "--font-jakarta",
  weight: ["500", "600", "700", "800"],
  display: "swap",
});
const plex = IBM_Plex_Sans({
  subsets: ["latin"],
  variable: "--font-plex",
  weight: ["400", "500", "600"],
  display: "swap",
});
const mono = JetBrains_Mono({
  subsets: ["latin"],
  variable: "--font-jetbrains",
  weight: ["400", "500", "600"],
  display: "swap",
});

export const metadata: Metadata = {
  title: { default: "AI Garda Inflasi", template: "%s — Garda Inflasi" },
  description:
    "Platform terintegrasi pengendalian inflasi daerah berbasis data dan rantai pasok — FMIPA USK × Kanwil DJPb.",
  applicationName: "Garda Inflasi",
  appleWebApp: {
    capable: true,
    title: "Garda Lapangan",
    statusBarStyle: "default",
  },
  // Tanpa ini browser jatuh ke /favicon.ico yang tidak ada → 404 di konsol.
  icons: {
    icon: [
      { url: "/icons/icon-192.png", sizes: "192x192", type: "image/png" },
      { url: "/icons/icon-512.png", sizes: "512x512", type: "image/png" },
    ],
    apple: [
      { url: "/icons/icon-192.png", sizes: "192x192", type: "image/png" },
    ],
  },
};

export const viewport: Viewport = {
  themeColor: [
    { media: "(prefers-color-scheme: light)", color: "#f8f9fa" },
    { media: "(prefers-color-scheme: dark)", color: "#0c0d10" },
  ],
  width: "device-width",
  initialScale: 1,
  viewportFit: "cover",
};

export default async function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  const user = await getSession();
  const nonce = (await headers()).get(HEADER_NONCE) ?? undefined;
  return (
    <html
      lang="id"
      data-siklus="normal"
      suppressHydrationWarning
      className={`${inter.variable} ${jakarta.variable} ${plex.variable} ${mono.variable}`}
    >
      <body>
        <a
          href="#konten"
          className="sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-50 focus:rounded-lg focus:border focus:bg-white focus:px-4 focus:py-2"
        >
          Lewati ke konten
        </a>
        <Providers user={user} nonce={nonce}>{children}</Providers>
      </body>
    </html>
  );
}
