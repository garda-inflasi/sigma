#!/usr/bin/env python3
"""Ukur api-mobile di bawah beban terhadap basis data sementara yang terisi (tasks-mobile/15). Selesai dalam ± 2 menit.

  IMAGE_TAG=<tag> scripts/uji/beban_mobile.py [jumlah entri awal, bawaan 500000]

Gagal hanya bila ada data hilang, kontainer kehabisan memori, atau jawaban di luar kontrak. Angka latensi dilaporkan apa
adanya: mesin ini bukan server, jadi sasaran 400 ms diputuskan dari angka staging.
"""
import http.client
import os
import re
import statistics
import struct
import sys
import threading
import time
import uuid
import zlib
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone

import mobile_lingkungan as L
from mobile_lingkungan import minta, sql

ENTRI = int(sys.argv[1]) if len(sys.argv) > 1 else 500_000
PETUGAS = 200


def isi_data():
    sql(f"""
        INSERT INTO pasar (kode, nama, kabupaten_kode, lat, lng)
        SELECT 'BBN-' || n, 'Pasar beban ' || n, '1171', 5.55, 95.32 FROM generate_series(1, 200) n;
        INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga, kabupaten_kode)
        SELECT gen_random_uuid(), 'Beban ' || n, 'beban-' || n || '@uji.local', c.password_hash, 'OPS_MAHASISWA', c.lapis,
               'AKTIF', 'Uji', '1171'
          FROM generate_series(1, {PETUGAS}) n,
               (SELECT password_hash, lapis FROM pengguna WHERE email = 'mahasiswa.1@gardainflasi.id') c;
        INSERT INTO persetujuan_kode_etik (user_id, versi)
        SELECT p.id, k.versi FROM pengguna p, kode_etik k WHERE k.aktif AND p.email LIKE 'beban-%';
        SET session_replication_role = replica;
        SET synchronous_commit = off;
        INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, status, lat, lng, dicatat_pada, petugas_id,
                                 idempotency_key, dibuat_pada)
        SELECT k.kode, 'BBN-' || (1 + n % 200), 'KONSUMEN', 20000 + n % 3000, 'kg', 'DIVALIDASI', 5.55, 95.32,
               NOW() - INTERVAL '4 hours' - n * INTERVAL '31 seconds' * 500000 / {ENTRI}, p.id, gen_random_uuid()::text, NOW()
          FROM generate_series(1, {ENTRI}) n
          JOIN (SELECT kode, row_number() OVER (ORDER BY kode) - 1 AS u, count(*) OVER () AS c FROM komoditas) k ON k.u = (n / 200) % k.c
          JOIN (SELECT id, row_number() OVER (ORDER BY email) - 1 AS u FROM pengguna WHERE email LIKE 'beban-%') p
            ON p.u = n % {PETUGAS};
        SET session_replication_role = DEFAULT;
        ANALYZE entri_harga; ANALYZE pengguna; ANALYZE pasar;""")


def persentil(nilai, p):
    urut = sorted(nilai)
    return urut[min(len(urut) - 1, int(len(urut) * p / 100))] if urut else float("nan")


def ember(rute):
    """Histogram latensi satu rute di server: {batas atas: jumlah kumulatif}."""
    m = L.metrik(L.PORT["api-mobile-ops"], "http_request_duration_seconds_bucket")
    return {re.search(r'le="([^"]+)"', k).group(1): n for k, n in m.items() if f'route="{rute}"' in k and 'method="POST"' in k}


def p95_server(awal, akhir):
    beda = {float(b.replace("+Inf", "inf")): akhir[b] - awal.get(b, 0) for b in akhir}
    total = beda[float("inf")]
    return min(b for b, n in beda.items() if n >= 0.95 * total)


class Pemantau(threading.Thread):
    """Latensi web dan jumlah koneksi basis data selama beban berjalan."""

    def __init__(self, token):
        super().__init__(daemon=True)
        self.token, self.web, self.pool, self.jalan, self.gagal = token, [], [], True, 0

    def run(self):
        while self.jalan:
            a = time.time()
            j = minta("GET", "/v1/harga?limit=25", self.token, port=L.PORT["api"])
            self.gagal += j.status != 200
            self.web.append((time.time() - a) * 1000)
            self.pool.append(int(sql("SELECT COUNT(*) FROM pg_stat_activity WHERE usename = 'garda_app' AND state <> 'idle'")))
            time.sleep(0.1)

    def hasil(self):
        self.jalan = False
        self.join()
        return f"web p50 {persentil(self.web, 50):.0f} ms, p95 {persentil(self.web, 95):.0f} ms, gagal {self.gagal}; koneksi aktif maks {max(self.pool)}"


def memori():
    """(puncak, sekarang) memori kontainer dalam MB; `anon` tanpa cache berkas."""
    baca = lambda f: L.jalankan("docker", "exec", "uji-mobile-api-mobile", "cat", f"/sys/fs/cgroup/{f}")
    anon = int(re.search(r"^anon (\d+)", baca("memory.stat"), re.M).group(1))
    return f"memori puncak {int(baca('memory.peak')) / 2**20:.0f} MB dari 256, sekarang {anon / 2**20:.0f} MB"


def harga(pasar, komoditas, menit=5):
    saat = datetime.now(timezone.utc) - timedelta(minutes=menit)
    return {"local_id": str(uuid.uuid4()), "pasar_id": pasar, "komoditas_id": komoditas, "tipe": "ECERAN", "harga": 21000,
            "dicatat_pada": saat.isoformat(), "lat": 5.55, "lng": 95.32, "akurasi_m": 10, "sumber_lokasi": "gps",
            "ada_foto": False}


def foto_besar():
    """Foto 12 megapiksel sekitar 4 MB: yang mahal bagi server adalah membukanya, 36 MB per foto."""
    lebar, tinggi, acak = 4000, 3000, 340
    baris = [b"\0" + os.urandom(lebar * 3) if y < acak else b"\0" + bytes(lebar * 3) for y in range(tinggi)]
    potong = lambda n, d: struct.pack(">I", len(d)) + n + d + struct.pack(">I", zlib.crc32(n + d))
    return (b"\x89PNG\r\n\x1a\n" + potong(b"IHDR", struct.pack(">IIBBBBB", lebar, tinggi, 8, 2, 0, 0, 0))
            + potong(b"IDAT", zlib.compress(b"".join(baris), 1)) + potong(b"IEND", b""))


def hitung(status):
    return ", ".join(f"{s}: {status.count(s)}" for s in sorted(set(status)))


def main():
    mulai = time.time()
    try:
        L.pasang("api")
        isi_data()
        # Semua beban datang dari satu alamat; di lapangan alamatnya banyak.
        L.layanan("api-mobile", MOBILE_RATE_LIMIT_IP_PER_MENIT="10000000", MOBILE_RATE_LIMIT_PENGGUNA_PER_MENIT="100000")
        L.tunggu(lambda: L.siap(L.PORT["api-mobile-ops"]), "api-mobile")
        komoditas = sql("SELECT kode FROM komoditas ORDER BY 1").split()
        print(f"data: {sql('SELECT COUNT(*) FROM entri_harga')} entri, {PETUGAS} petugas, 200 pasar "
              f"({time.time() - mulai:.0f} dtk)", flush=True)
        orang = [tuple(b.split("|")) for b in sql("SELECT id, peran FROM pengguna WHERE email LIKE 'beban-%'").splitlines()]
        token = [L.token_buatan(i, ["harga.input", "tugas.lihat_sendiri"]) for i, _ in orang]
        web = L.masuk(L.akun("web-beban", "OPS_KOORDINATOR")[1], port=L.PORT["api"])["access_token"]
        diam = [0.0] * 30
        for n in range(30):
            a = time.time()
            L.harap(minta("GET", "/v1/harga?limit=25", web, port=L.PORT["api"]), 200)
            diam[n] = (time.time() - a) * 1000
        print(f"tanpa beban: web p50 {statistics.median(diam):.0f} ms, p95 {persentil(diam, 95):.0f} ms", flush=True)
        dasar = int(sql("SELECT COUNT(*) FROM entri_harga"))
        tersimpan = 0

        # 1. Satu harga per kiriman: 40 petugas bersamaan, tanpa jeda, 15 detik.
        awal, pemantau = ember("/v1/lapangan/harga"), Pemantau(web)
        pemantau.start()
        batas, latensi, status = time.time() + 15, [], []

        def kirim_terus(n):
            k = http.client.HTTPConnection("127.0.0.1", L.PORT["api-mobile"], timeout=60)
            urut = 0
            while time.time() < batas:
                isi = harga(f"BBN-{1 + n}", komoditas[urut % len(komoditas)])
                a = time.time()
                j = minta("POST", "/v1/lapangan/harga", token[n], isi, {"Idempotency-Key": isi["local_id"]}, koneksi=k)
                latensi.append((time.time() - a) * 1000)
                status.append(j.status)
                urut += 1
            k.close()

        with ThreadPoolExecutor(40) as t:
            list(t.map(kirim_terus, range(40)))
        tersimpan += status.count(201)
        print(f"harga satuan: {len(status) / 15:.0f}/dtk, p50 {persentil(latensi, 50):.0f} ms, p95 {persentil(latensi, 95):.0f} ms "
              f"(server: p95 <= {p95_server(awal, ember('/v1/lapangan/harga')) * 1000:.0f} ms); {hitung(status)}; "
              f"{pemantau.hasil()}; {memori()}", flush=True)
        assert set(status) <= {201}, status

        # 2. Sinyal kembali: semua petugas mengirim 50 harga pada detik yang sama, mengulang bila ditolak sementara.
        pemantau, status, lama = Pemantau(web), [], []
        pemantau.start()

        def sinkron(n):
            items = [harga(f"BBN-{1 + (n + m // len(komoditas)) % 200}", komoditas[m % len(komoditas)], menit=200 + 10 * (m // len(komoditas)))
                     for m in range(50)]
            a = time.time()
            for coba in range(8):
                j = minta("POST", "/v1/lapangan/sync/batch", token[n], {"items": items})
                status.append(j.status)
                if j.status == 207:
                    lama.append((time.time() - a) * 1000)
                    return [h["status_http"] for h in j.data["hasil"]]
                time.sleep(0.5 * 2 ** coba)
            return []

        a = time.time()
        with ThreadPoolExecutor(PETUGAS) as t:
            hasil = [s for h in t.map(sinkron, range(PETUGAS)) for s in h]
        durasi = time.time() - a
        tersimpan += hasil.count(201) + hasil.count(409)
        print(f"sinkron serentak: {PETUGAS} petugas x 50 harga dalam {durasi:.1f} dtk ({len(hasil) / durasi:.0f} harga/dtk), per petugas "
              f"p50 {persentil(lama, 50):.0f} ms, p95 {persentil(lama, 95):.0f} ms; permintaan {hitung(status)}; item {hitung(hasil)}; "
              f"{pemantau.hasil()}; {memori()}", flush=True)
        assert len(hasil) == PETUGAS * 50 and set(hasil) <= {201, 409}, hitung(hasil)
        sama = int(sql("SELECT COUNT(*) FROM entri_harga")) - dasar
        assert sama == tersimpan, f"tersimpan {sama}, dijawab {tersimpan}"

        # 3. Foto 12 megapiksel bersamaan; server membuka satu per satu.
        foto = foto_besar()
        berkas = [(n, *b.split("|")) for n, (i, _) in enumerate(orang[:24]) for b in
                  [sql(f"SELECT id, idempotency_key FROM entri_harga WHERE petugas_id = '{i}' ORDER BY id DESC LIMIT 1")]]
        pemantau, lama, status = Pemantau(web), [], []
        pemantau.start()

        def unggah(b):
            n, entri, kunci = b
            isi, header = L.formulir(foto)
            a = time.time()
            for coba in range(8):
                j = minta("POST", f"/v1/lapangan/harga/{entri}/foto", token[n], isi, header | {"Idempotency-Key": f"{kunci}:foto"})
                status.append(j.status)
                if j.status in (200, 201):
                    lama.append((time.time() - a) * 1000)
                    return True
                assert j.status in (429, 503), j
                time.sleep(0.5 * 2 ** coba)
            return False

        a = time.time()
        with ThreadPoolExecutor(24) as t:
            berhasil = list(t.map(unggah, berkas))
        print(f"foto serentak: 24 x {len(foto) / 2**20:.1f} MB (12 MP) dalam {time.time() - a:.1f} dtk, p50 {persentil(lama, 50):.0f} ms, "
              f"p95 {persentil(lama, 95):.0f} ms; {hitung(status)}; {pemantau.hasil()}; {memori()}", flush=True)
        assert all(berhasil), "ada foto yang tidak pernah diterima"
        keadaan = L.jalankan("docker", "inspect", "uji-mobile-api-mobile", "--format", "{{.State.Running}} {{.State.OOMKilled}} {{.RestartCount}}")
        assert keadaan == "true false 0", f"kontainer: {keadaan}"
        print(f"LULUS: tidak ada data hilang, kontainer tidak dimatikan ({time.time() - mulai:.0f} dtk)")
    finally:
        L.hapus()


if __name__ == "__main__":
    main()
