#!/usr/bin/env python3
"""Alur utama aplikasi (tugas, checklist, input, simpan luring, sinkron) di simulator iOS terhadap api-mobile sungguhan.

  IMAGE_TAG=<tag> scripts/uji/app_mobile.py

Hanya di macOS, dengan syarat yang sama seperti sdk_mobile.py. Simulatornya dibuat sendiri dan dihapus saat selesai.
"""
import os
import socket
import socketserver
import struct
import subprocess
import sys
import tempfile
import threading

import mobile_lingkungan as L
from mobile_lingkungan import jalankan, sql
from sdk_mobile import PASAR, TUGAS, siapkan_data

SAKLAR, JALUR = 18098, 18099


class Jalur(socketserver.BaseRequestHandler):
    """Meneruskan ke api-mobile; saat putus, setiap koneksi langsung ditutup."""

    putus, terbuka = False, set()

    def handle(self):
        if Jalur.putus:
            return
        with socket.create_connection(("127.0.0.1", L.PORT["api-mobile"])) as server:
            Jalur.terbuka |= {self.request, server}
            balik = threading.Thread(target=self.salin, args=(server, self.request), daemon=True)
            balik.start()
            self.salin(self.request, server)
            balik.join()
            Jalur.terbuka -= {self.request, server}

    @staticmethod
    def salin(dari, ke):
        try:
            while isi := dari.recv(65536):
                ke.sendall(isi)
            ke.shutdown(socket.SHUT_WR)
        except OSError:
            pass


class Saklar(socketserver.StreamRequestHandler):
    def handle(self):
        Jalur.putus = b"/cut" in self.rfile.readline()
        if Jalur.putus:
            for koneksi in list(Jalur.terbuka):
                try:
                    koneksi.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass
        self.wfile.write(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")


def foto_miring(folder):
    """JPEG 4032x3024 yang ramai, dengan EXIF: orientasi 6 (ponsel ditegakkan) dan penanda di blok GPS."""
    lebar, tinggi = 4032, 3024
    bmp, jpeg = f"{folder}/foto.bmp", f"{folder}/foto.jpg"
    blok = os.urandom(lebar * 3 * 8)
    with open(bmp, "wb") as berkas:
        berkas.write(b"BM" + struct.pack("<IHHI", 54 + lebar * tinggi * 3, 0, 0, 54)
                     + struct.pack("<IiiHHIIiiII", 40, lebar, tinggi, 1, 24, 0, 0, 0, 0, 0, 0))
        for _ in range(tinggi // 8):
            berkas.write(blok)
    jalankan("sips", "-s", "format", "jpeg", bmp, "--out", jpeg)
    os.remove(bmp)
    tanda = b"UJI-GPS\0"
    # IFD0: orientasi (0x0112) dan letak IFD GPS (0x8825); IFD GPS: datum (0x0012) berisi penanda.
    ifd0 = struct.pack(">HHHIHHHHIII", 2, 0x0112, 3, 1, 6, 0, 0x8825, 4, 1, 38, 0)
    gps = struct.pack(">HHHIII", 1, 0x0012, 2, len(tanda), 56, 0) + tanda
    exif = b"Exif\0\0MM\0*" + struct.pack(">I", 8) + ifd0 + gps
    with open(jpeg, "rb") as berkas:
        isi = berkas.read()
    with open(jpeg, "wb") as berkas:
        berkas.write(isi[:2] + b"\xff\xe1" + struct.pack(">H", len(exif) + 2) + exif + isi[2:])
    return jpeg


def layani(port, penangan):
    socketserver.ThreadingTCPServer.allow_reuse_address = True
    socketserver.ThreadingTCPServer.daemon_threads = True
    server = socketserver.ThreadingTCPServer(("127.0.0.1", port), penangan)
    threading.Thread(target=server.serve_forever, daemon=True).start()


def main():
    # Simulator hanya untuk pengembang: http:// ke server uji boleh, tidak seperti di build rilis.
    sdk = subprocess.Popen(
        ["cargo", "build", "-q", "--release", "--locked", "--lib", "-p", "garda-sdk-ffi", "--target",
         "aarch64-apple-ios-sim", "--config", "profile.release.debug-assertions=true"],
        cwd=L.AKAR / "mobile/sdk", env=os.environ | {"IPHONEOS_DEPLOYMENT_TARGET": "15.0"})
    folder = tempfile.TemporaryDirectory()
    ponsel = jalankan("xcrun", "simctl", "create", "uji-garda", "iPhone 17 Pro")
    try:
        jalankan("xcrun", "simctl", "boot", ponsel)
        L.pasang("api-mobile")
        petugas, _, _ = siapkan_data()
        petugas_id, email = petugas[0]
        layani(JALUR, Jalur)
        layani(SAKLAR, Saklar)
        if sdk.wait():
            return 1
        nilai = {"API_BASE_URL": f"http://127.0.0.1:{JALUR}", "TEST_LINE": f"http://127.0.0.1:{SAKLAR}",
                 "TEST_EMAIL": email, "TEST_PASSWORD": L.SANDI_DEMO,
                 "TEST_PHOTO": foto_miring(folder.name),
                 "TEST_MARKET": sql(f"SELECT nama FROM pasar WHERE kode = '{PASAR}'")}
        hasil = subprocess.run(
            ["flutter", "test", "integration_test/field_flow_test.dart", "-d", ponsel, "--flavor", "dev",
             *(f"--dart-define={kunci}={isi}" for kunci, isi in nilai.items())],
            cwd=L.AKAR / "mobile/app",
            env=os.environ | {"TOOLCHAINS": "com.apple.dt.toolchain.XcodeDefault"}).returncode
        tersimpan = sql(f"SELECT COUNT(*) FROM entri_harga WHERE petugas_id = '{petugas_id}'")
        selesai = sql(f"SELECT COUNT(*) FROM tugas_lapangan WHERE petugas_id = '{petugas_id}' AND selesai_pada IS NOT NULL")
        print(f"harga di server: {tersimpan} dari {len(TUGAS)}, tugas selesai: {selesai}")
        return hasil or int((tersimpan, selesai) != (str(len(TUGAS)), "1"))
    finally:
        folder.cleanup()
        sdk.wait()
        jalankan("xcrun", "simctl", "shutdown", ponsel, boleh_gagal=True)
        jalankan("xcrun", "simctl", "delete", ponsel)


if __name__ == "__main__":
    try:
        kode = main()
    finally:
        if not os.environ.get("BIARKAN"):
            L.hapus()
    sys.exit(kode)
