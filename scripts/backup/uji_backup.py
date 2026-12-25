#!/usr/bin/env python3
"""Uji garda_backup.py ujung ke ujung: `make backup/uji`. Butuh Docker dan openssl.

Memakai PostgreSQL sementara dan server S3 tiruan di memori. Tidak menyentuh database dev atau S3 sungguhan.
"""

import contextlib
import datetime as dt
import hashlib
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.parse
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).parent))
import garda_backup as gb  # noqa: E402

PID = os.getpid()
PG, API = f"garda-uji-pg-{PID}", f"garda-uji-api-{PID}"
VOLUME = f"garda-uji-vol-{PID}"
OBJEK, GANGGU = {}, {}


class S3Tiruan(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def balas(self, status, isi=b""):
        self.send_response(status)
        self.send_header("Content-Length", str(len(isi)))
        self.end_headers()
        self.wfile.write(isi)

    def tangani(self):
        u = urllib.parse.urlsplit(self.path)
        kunci = urllib.parse.unquote(u.path).removeprefix("/uji").lstrip("/")
        isi = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if GANGGU.get(self.command, 0) > 0:
            GANGGU[self.command] -= 1
            return self.balas(503, b"<Error><Code>SlowDown</Code></Error>")
        if hashlib.sha256(isi).hexdigest() != self.headers["x-amz-content-sha256"]:
            return self.balas(400, b"<Error><Code>XAmzContentSHA256Mismatch</Code></Error>")
        if self.command == "PUT":
            OBJEK[kunci] = isi
            return self.balas(200)
        if self.command == "DELETE":
            OBJEK.pop(kunci, None)
            return self.balas(204)
        if not kunci:
            q = dict(urllib.parse.parse_qsl(u.query))
            # Dua objek per halaman, supaya penomoran halaman ikut teruji.
            nama = [k for k in sorted(OBJEK) if k.startswith(q.get("prefix", "")) and k > q.get("continuation-token", "")]
            baris = "".join(f"<Contents><Key>{k}</Key><Size>{len(OBJEK[k])}</Size></Contents>" for k in nama[:2])
            lanjut = f"<NextContinuationToken>{nama[1]}</NextContinuationToken>" if len(nama) > 2 else ""
            return self.balas(200, f'<R xmlns="http://s3">{baris}{lanjut}</R>'.encode())
        if kunci not in OBJEK:
            return self.balas(404, b"<Error><Code>NoSuchKey</Code></Error>")
        isi = OBJEK[kunci]
        if GANGGU.get("rusak") and kunci.endswith(".zip"):
            isi = isi[: len(isi) // 2] + bytes([isi[len(isi) // 2] ^ 1]) + isi[len(isi) // 2 + 1:]
        self.balas(200, isi)

    do_GET = do_PUT = do_DELETE = tangani


def docker(*a):
    return subprocess.run(["docker", *a], check=True, capture_output=True, text=True).stdout.strip()


def sql(teks, db="garda_inflasi"):
    return docker("exec", PG, "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-At", "-U", "garda", "-d", db, "-c", teks)


SKEMA = """
CREATE ROLE garda_aplikasi NOLOGIN; CREATE ROLE garda_app LOGIN PASSWORD 'x' IN ROLE garda_aplikasi;
REVOKE CONNECT ON DATABASE garda_inflasi FROM PUBLIC; GRANT CONNECT ON DATABASE garda_inflasi TO garda_aplikasi;
ALTER DATABASE garda_inflasi SET statement_timeout TO '77s';
CREATE TABLE goose_db_version(version_id bigint, is_applied bool); INSERT INTO goose_db_version VALUES (159, true);
CREATE TABLE harga(id serial PRIMARY KEY, nilai text);
INSERT INTO harga(nilai) SELECT md5(i::text) FROM generate_series(1, 5000) i;
GRANT SELECT ON harga TO garda_aplikasi;
CREATE MATERIALIZED VIEW ringkas AS SELECT count(*) n FROM harga;
"""


class Uji(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.akar = Path(tempfile.mkdtemp(prefix="garda-uji-"))
        cls.addClassCleanup(shutil.rmtree, cls.akar, True)
        cls.addClassCleanup(subprocess.run, ["docker", "volume", "rm", "-f", VOLUME], capture_output=True)
        cls.addClassCleanup(subprocess.run, ["docker", "rm", "-fv", PG, API], capture_output=True)
        docker("volume", "create", VOLUME)
        docker("run", "-d", "--name", PG, "--memory", "512m", "-e", "POSTGRES_USER=garda", "-e", "POSTGRES_PASSWORD=x",
               "-e", "POSTGRES_DB=garda_inflasi", "-v", f"{VOLUME}:/unggah", "postgres:16-alpine")
        # Pengganti layanan API: sehat selama berkas /tmp/sakit tidak ada.
        docker("run", "-d", "--name", API, "--stop-timeout", "1", "--health-cmd", "test ! -e /tmp/sakit",
               "--health-interval", "1s", "--health-retries", "1", "--entrypoint", "sleep", "postgres:16-alpine", "9999")
        for _ in range(120):
            log = subprocess.run(["docker", "logs", PG], capture_output=True, text=True)
            # Server pertama hanya untuk inisialisasi; yang dipakai adalah yang menyala setelahnya.
            if "init process complete" in log.stdout and "ready to accept" in log.stderr.rpartition("shut down")[2]:
                break
            time.sleep(0.5)
        for perintah in filter(str.strip, SKEMA.split(";")):
            sql(perintah)
        docker("exec", PG, "sh", "-c", "echo foto > /unggah/foto.jpg")
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=uji", "-keyout",
                        cls.akar / "kunci.key", "-out", cls.akar / "penerima-backup.pem"], check=True, capture_output=True)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), S3Tiruan)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        cls.addClassCleanup(server.shutdown)
        (cls.akar / ".env").write_text(f"""APP_ENV=production
DEPLOY_ENV=staging
AES_KEY='rahasia-uji'
S3_ENDPOINT=http://127.0.0.1:{server.server_port}
S3_BUCKET=uji
S3_ACCESS_KEY_ID=a
S3_SECRET_ACCESS_KEY=b
PG_CONTAINER={PG}
BACKUP_PENULIS={API}
BACKUP_REDIS_CONTAINER=tidak-ada-{PID}
BACKUP_VOLUME={VOLUME} tidak-ada-{PID}
BACKUP_VOLUME_RAHASIA=tidak-ada-{PID}
BACKUP_KONFIG=.env
BACKUP_CADANGAN_DISK_MB=1
BACKUP_TUNGGU_SEHAT_DETIK=8
""")

    def setUp(self):
        OBJEK.clear()
        GANGGU.clear()
        OBJEK.update({"raw/a.json": b"1", "models/m.bin": b"22", "dev/raw/x": b"3"})
        self.k = gb.Konfig(self.akar)
        jeda = mock.patch.object(gb.time, "sleep", lambda d, asli=time.sleep: asli(min(d, 0.2)))
        jeda.start()
        self.addCleanup(jeda.stop)

    def tearDown(self):
        self.assertEqual(list(self.k.dir.glob("kerja-*")), [], "folder kerja tertinggal")
        self.assertEqual(sql("SELECT count(*) FROM pg_database WHERE datname LIKE 'garda_verify_%'"), "0")
        self.assertEqual(OBJEK["raw/a.json"] + OBJEK["models/m.bin"] + OBJEK["dev/raw/x"], b"1223")

    def jalan(self, cmd, **arg):
        a = mock.Mock(id=None, ya="garda_inflasi", tanpa_backup_awal=False)
        a.configure_mock(**arg)
        with open(os.devnull, "w") as buang, contextlib.redirect_stdout(buang):
            return getattr(gb, f"cmd_{cmd}")(self.k, a)

    def terbaru(self):
        return json.loads(OBJEK["backup/latest.json"])

    def test_1_siklus_penuh_dan_pulih_setelah_tabel_hilang(self):
        GANGGU["PUT"] = 2  # unggahan putus dua kali, lalu berhasil
        self.jalan("jalankan")
        t = self.terbaru()
        self.assertRegex(t["rel"], r"^\d{4}/\d{2}/\d{2}/garda-staging-\d{8}T\d{6}-WIB\.zip$")
        zip_ = self.akar / "x.zip"
        zip_.write_bytes(OBJEK[f"backup/{t['rel']}"])
        self.assertEqual(gb.sha256_berkas(zip_), OBJEK[f"backup/{t['rel']}.sha256"].decode().split()[0])
        subprocess.run(["unzip", "-tq", zip_], check=True, capture_output=True)

        m = gb.ekstrak_teruji(zip_, self.akar / "x")
        self.assertEqual(m["tabel"]["harga"], 5000)
        self.assertEqual(m["s3_tidak_disalin"], {"raw": {"objek": 1, "byte": 1}, "models": {"objek": 1, "byte": 2}})
        self.assertIn("foto.jpg", subprocess.run(["tar", "-tzf", self.akar / "x" / "volume" / f"{VOLUME}.tar.gz"],
                                                 capture_output=True, text=True, check=True).stdout)
        self.assertNotIn(b"rahasia-uji", zip_.read_bytes())
        # Rahasia terbuka dengan kunci privat, memakai perintah yang tertulis di docs/BACKUP.md.
        subprocess.run(["openssl", "cms", "-decrypt", "-binary", "-inform", "DER", "-in", self.akar / "x/rahasia.tar.cms",
                        "-inkey", self.akar / "kunci.key", "-out", self.akar / "r.tar"], check=True, capture_output=True)
        subprocess.run(["tar", "-xf", self.akar / "r.tar", "-C", self.akar], check=True)
        self.assertIn("CREATE ROLE garda_app;", (self.akar / "rahasia/globals.sql").read_text())
        self.assertIn(b"rahasia-uji", subprocess.run(["tar", "-xzOf", self.akar / "rahasia/konfigurasi.tar.gz", ".env"],
                                                     capture_output=True, check=True).stdout)
        self.assertEqual(self.jalan("status"), 0)

        sql("DROP TABLE harga CASCADE")
        self.jalan("pulihkan")
        self.assertEqual(sql("SELECT count(*), min(length(nilai)) FROM harga"), "5000|32")
        self.assertEqual(sql("SELECT n FROM ringkas"), "5000")
        self.assertEqual(sql("SHOW statement_timeout"), "77s")
        self.assertEqual(sql("SELECT has_database_privilege('garda_app','garda_inflasi','CONNECT'), "
                             "has_table_privilege('garda_app','harga','SELECT')"), "t|t")
        sql("CREATE ROLE orang_lain")
        self.assertEqual(sql("SELECT has_database_privilege('orang_lain','garda_inflasi','CONNECT')"), "f")
        sql("DROP ROLE orang_lain")
        self.assertEqual(gb.keadaan(API), (True, "healthy"))

        # Batalkan pemulihan: database tanpa tabel harga aktif lagi; lalu balik sekali lagi.
        self.jalan("kembalikan")
        self.assertEqual(sql("SELECT to_regclass('harga') IS NULL"), "t")
        self.jalan("kembalikan")
        self.assertEqual(sql("SELECT count(*) FROM harga"), "5000")

    def test_2_layanan_sakit_menukar_balik(self):
        self.jalan("jalankan")
        sql("CREATE TABLE penanda_hidup(x int)")
        docker("exec", API, "touch", "/tmp/sakit")
        with mock.patch.object(gb, "keadaan", lambda n, asli=gb.keadaan, c=[0]: (
                c.__setitem__(0, c[0] + 1), (True, "healthy") if c[0] <= 2 else asli(n))[1]):
            with self.assertRaisesRegex(gb.Gagal, "semula aktif lagi"):
                self.jalan("pulihkan")
        self.assertEqual(sql("SELECT to_regclass('penanda_hidup') IS NOT NULL"), "t")
        docker("exec", API, "rm", "/tmp/sakit")
        sql("DROP TABLE penanda_hidup")
        self.assertEqual(gb.tunggu_sehat([API], 10), [])

    def test_3_rusak_ditolak(self):
        self.jalan("jalankan")
        sebelum = dict(OBJEK)
        GANGGU["rusak"] = 1
        with self.assertRaisesRegex(gb.Gagal, "SHA-256"):
            time.sleep(1.1)
            self.jalan("jalankan")
        self.assertEqual(OBJEK, sebelum, "backup gagal tidak boleh mengubah S3")
        with self.assertRaisesRegex(gb.Gagal, "SHA-256"):
            self.jalan("pulihkan")
        GANGGU.clear()
        # Zip terpotong yang checksum-nya ikut diganti tetap ditolak oleh pemeriksaan isi.
        zip_ = self.akar / "potong.zip"
        zip_.write_bytes(sebelum[f"backup/{self.terbaru()['rel']}"][:-500])
        with self.assertRaisesRegex(gb.Gagal, "rusak"):
            gb.ekstrak_teruji(zip_, self.akar / "potong")

    def test_4_s3_mati(self):
        GANGGU["PUT"] = 99
        with self.assertRaisesRegex(gb.Gagal, "5 percobaan"):
            self.jalan("jalankan")
        self.assertNotIn("backup/latest.json", OBJEK)
        self.assertEqual([x for x in OBJEK if x.startswith("backup/")], [])

    def test_5_disk_penuh_dan_kunci(self):
        with mock.patch.object(gb.Basis, "bebas", lambda _: 10 * gb.MB):
            self.k.cadangan_disk = 100 * gb.MB
            with self.assertRaisesRegex(gb.Gagal, "Disk PostgreSQL tidak cukup"):
                self.jalan("jalankan")
        with gb.terkunci(self.k), self.assertRaises(SystemExit) as e:
            self.jalan("jalankan")
        self.assertEqual(e.exception.code, gb.KODE_TERKUNCI)

    def isi_riwayat(self, usia_hari, sah=True):
        w = dt.datetime.now(gb.WIB) - dt.timedelta(days=usia_hari)
        rel = f"backup/{w:%Y/%m/%d}/garda-staging-{w:%Y%m%dT%H%M%S}-WIB.zip"
        OBJEK[rel] = b"z"
        if sah:
            OBJEK[f"{rel}.sha256"] = b"0  z"
        return rel

    def test_6_retensi(self):
        gudang = gb.Gudang(*self.k.s3())
        baru = [self.isi_riwayat(h) for h in (0, 1, 6.9)]
        tua = [self.isi_riwayat(h) for h in (7.1, 8, 30)] + [self.isi_riwayat(9, sah=False)]
        asing = ["backup/catatan.txt", "backup/2020/01/01/garda-prod-20200101T080000-WIB.zip"]
        OBJEK.update(dict.fromkeys(asing, b"?"))
        gb.terapkan_retensi(self.k, gudang, dt.datetime.now(gb.WIB))
        for r in baru + asing:
            self.assertIn(r, OBJEK)
        for r in tua:
            self.assertNotIn(r, OBJEK)
            self.assertNotIn(f"{r}.sha256", OBJEK)
        # Semua sudah kedaluwarsa: tiga backup sah terbaru tetap ada.
        for x in [x for x in OBJEK if x.startswith("backup/2")]:
            del OBJEK[x]
        tua = [self.isi_riwayat(h) for h in (10, 11, 12, 13)]
        gb.terapkan_retensi(self.k, gudang, dt.datetime.now(gb.WIB))
        self.assertEqual([r in OBJEK for r in tua], [True, True, True, False])
        for jahat in ("../raw/a.json", "latest.json", "2020/01/01/garda-prod-20200101T080000-WIB.zip", ""):
            with self.assertRaises(gb.Gagal):
                gudang.hapus(jahat)

    def test_7_konfigurasi_lingkungan(self):
        def s3(**env):
            self.k.env = {"S3_ENDPOINT": "http://x", "S3_ACCESS_KEY_ID": "a", "S3_SECRET_ACCESS_KEY": "b", **env}
            return self.k.s3()

        env, klien, akar = s3(DEPLOY_ENV="dev", S3_BUCKET_DEV="b/dev")
        self.assertEqual((env, klien.bucket, akar), ("dev", "b", "dev/"))
        for buruk in (
            {"S3_BUCKET": "b"},
            {"DEPLOY_ENV": "staging", "S3_BUCKET": "b"},
            {"DEPLOY_ENV": "dev", "S3_BUCKET_STAGING": "b"},
            {"DEPLOY_ENV": "dev", "S3_BUCKET_DEV": "b", "S3_BUCKET_PROD": "b"},
            {"DEPLOY_ENV": "dev", "S3_BUCKET_DEV": "b/raw"},
            {"DEPLOY_ENV": "dev", "S3_BUCKET": "b", "BACKUP_S3_ACCESS_KEY_ID": "a"},
        ):
            with self.assertRaises(gb.Gagal, msg=str(buruk)):
                s3(**buruk)

    def test_8_peringatan_dan_usia(self):
        lama = {"ukuran": 100, "database_byte": 100, "tabel": {"a": 1000, "b": 5, "c": 300}}
        p = gb.bandingkan(lama, {"ukuran": 40, "database_byte": 120, "tabel": {"a": 400, "b": 0}})
        self.assertEqual(len(p), 3, p)
        gudang = gb.Gudang(*self.k.s3())
        self.assertIn("Belum ada", gb.periksa(self.k, gudang)[1])
        for jam, sehat in ((12.5, True), (13.5, False)):
            rel = self.isi_riwayat(jam / 24).removeprefix("backup/")
            mulai = (dt.datetime.now(gb.WIB) - dt.timedelta(hours=jam)).isoformat()
            OBJEK["backup/latest.json"] = json.dumps(
                {"id": re.search("garda-.*WIB", rel)[0], "rel": rel, "ukuran": 1, "mulai": mulai}).encode()
            self.assertEqual(gb.periksa(self.k, gudang)[1] is None, sehat)
        del OBJEK[f"backup/{rel}"]


if __name__ == "__main__":
    unittest.main(verbosity=2)
