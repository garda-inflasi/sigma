"use client";

import "leaflet/dist/leaflet.css";
import L from "leaflet";
import { useEffect, useRef } from "react";
import type { LokasiPasar } from "@/lib/api/harga";
import { TILE_PETA } from "@/lib/peta/aceh";

export interface PropsPetaLokasi {
  petugas?: { lat: number; lng: number };
  pasar?: LokasiPasar;
  dalamGeofence: boolean;
}

const WARNA_PASAR = "#0d9488";
const WARNA_DALAM = "#16a34a";
const WARNA_LUAR = "#d97706";
/** Zoom terdekat saat membingkai: nama jalan di sekitar pasar masih terbaca. */
const ZOOM_MAKS_AWAL = 17;

/** Titik petugas, titik pasar, dan lingkaran geofence satu entri. Dimuat `dynamic` tanpa SSR karena Leaflet butuh `window`. */
export default function PetaLokasiLeaflet({ petugas, pasar, dalamGeofence }: PropsPetaLokasi) {
  const wadah = useRef<HTMLDivElement>(null);
  const [lat, lng] = [petugas?.lat, petugas?.lng];
  const [pasarLat, pasarLng, radius] = [pasar?.lat, pasar?.lng, pasar?.radiusMeter];

  useEffect(() => {
    const el = wadah.current;
    if (!el) return;
    // Roda tetikus tetap menggulir modal; zoom lewat tombol, klik ganda, atau cubitan.
    const map = L.map(el, { zoomControl: false, scrollWheelZoom: false, maxZoom: 19 });
    map.attributionControl.setPrefix(false);
    L.control.zoom({ position: "topright", zoomInTitle: "Perbesar", zoomOutTitle: "Perkecil" }).addTo(map);
    L.tileLayer(TILE_PETA.url, { attribution: TILE_PETA.atribusi.split(" · ")[0], maxZoom: 19 }).addTo(map);

    const titik: L.LatLng[] = [];
    let batas: L.LatLngBounds | undefined;
    if (pasarLat !== undefined && pasarLng !== undefined) {
      const pusat = L.latLng(pasarLat, pasarLng);
      titik.push(pusat);
      if (radius) {
        L.circle(pusat, { radius, color: WARNA_PASAR, weight: 1.5, dashArray: "5 4", fillOpacity: 0.1, interactive: false }).addTo(map);
        batas = pusat.toBounds(radius * 2);
      }
      L.circleMarker(pusat, { radius: 7, color: "#fff", weight: 2, fillColor: WARNA_PASAR, fillOpacity: 1 })
        .bindTooltip("Titik pasar")
        .addTo(map);
    }
    if (lat !== undefined && lng !== undefined) {
      const posisi = L.latLng(lat, lng);
      if (titik[0])
        L.polyline([titik[0], posisi], { color: "#52525b", weight: 1.5, dashArray: "4 4", interactive: false }).addTo(map);
      titik.push(posisi);
      L.circleMarker(posisi, {
        radius: 8,
        color: "#fff",
        weight: 2.5,
        fillColor: dalamGeofence ? WARNA_DALAM : WARNA_LUAR,
        fillOpacity: 1,
      })
        .bindTooltip("Lokasi petugas saat mencatat")
        .addTo(map);
    }
    const bingkai = titik.reduce((b, t) => b.extend(t), batas ?? L.latLngBounds(titik));
    const paskan = () => {
      if (bingkai.isValid()) map.fitBounds(bingkai, { padding: [24, 24], maxZoom: ZOOM_MAKS_AWAL, animate: false });
    };
    paskan();
    // Ukuran wadah baru pasti setelah modal selesai dibuka, dan berubah saat jendela diputar atau dikecilkan.
    const pengamat =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => {
            if (!el.clientWidth || !el.clientHeight) return;
            map.invalidateSize({ animate: false });
            paskan();
          });
    pengamat?.observe(el);
    return () => {
      pengamat?.disconnect();
      map.remove();
    };
  }, [lat, lng, pasarLat, pasarLng, radius, dalamGeofence]);

  return <div ref={wadah} className="garda-peta size-full" />;
}
