#!/usr/bin/env python3
"""Uji SDK aplikasi (mobile/sdk) terhadap citra api-mobile sungguhan, termasuk koneksi yang diputus di tengah.

  IMAGE_TAG=<tag> scripts/uji/sdk_mobile.py

Butuh Docker, citra garda-api-mobile, dan templat uji (scripts/uji/rust.sh siapkan). Semua kontainernya berawalan
`uji-mobile-` dan dihapus saat selesai; basis data dev tidak dibaca maupun diubah.
"""
import os
import subprocess
import sys
import tempfile

import mobile_lingkungan as L
from mobile_lingkungan import sql

PASAR = "PSR-1171-01"
TUGAS = ["BRS-MED", "BWM", "CBM-KRT"]


def siapkan_data():
    petugas = [L.akun(f"sdk-{n}") for n in range(1, 7)]
    sql(f"""INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target, dibuat_pada)
            VALUES ('Harga pagi', '{PASAR}', '{petugas[0][0]}', ARRAY['{"','".join(TUGAS)}'], 'KONSUMEN',
                    NOW() + INTERVAL '6 hours', {len(TUGAS)}, NOW() - INTERVAL '1 day')""")
    # Komoditas sendiri, supaya hanya dua ponsel uji yang berselisih dan tes riwayat tidak mengganggu yang lain.
    sengketa, sendiri = ["UJI-SDK-1", "UJI-SDK-2"], ["UJI-SDK-3", "UJI-SDK-4"]
    for kode in sengketa + sendiri:
        sql(f"""INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari)
                VALUES ('{kode}', 'Uji {kode}', 'kg', 'UJI', 50000, 7)""")
    komoditas = sql("SELECT kode FROM komoditas WHERE kode NOT LIKE 'UJI-%' ORDER BY kode").split()
    return petugas, sengketa, sendiri, komoditas


def main():
    L.pasang("api-mobile")
    petugas, sengketa, sendiri, komoditas = siapkan_data()
    with tempfile.NamedTemporaryFile(suffix=".png") as foto:
        foto.write(L.png())
        foto.flush()
        env = os.environ | {
            "GARDA_TEST_SERVER": f"127.0.0.1:{L.PORT['api-mobile']}", "GARDA_TEST_PASSWORD": L.SANDI_DEMO,
            "GARDA_TEST_MARKET": PASAR, "GARDA_TEST_COMMODITIES": ",".join(komoditas),
            "GARDA_TEST_DISPUTED": ",".join(sengketa), "GARDA_TEST_OWN": ",".join(sendiri),
            "GARDA_TEST_PHOTO": foto.name,
        } | {f"GARDA_TEST_OFFICER_{n}": email for n, (_, email) in enumerate(petugas, 1)}
        perintah = ["cargo", "test", "--locked", "-p", "garda-sdk-ffi", "--lib", "server_tests", "--", "--ignored"]
        hasil = subprocess.run(perintah, cwd=L.AKAR / "mobile/sdk", env=env).returncode
    ganda = sql("SELECT COUNT(*) FROM (SELECT idempotency_key FROM entri_harga WHERE idempotency_key IS NOT NULL "
                "GROUP BY petugas_id, idempotency_key HAVING COUNT(*) > 1) g")
    print(f"local_id ganda di server: {ganda}")
    return hasil or int(ganda != "0")


if __name__ == "__main__":
    try:
        kode = main()
    finally:
        if not os.environ.get("BIARKAN"):
            L.hapus()
    sys.exit(kode)
