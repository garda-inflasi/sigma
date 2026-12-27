"""Lingkungan sementara untuk menguji citra api-mobile: PostgreSQL, Redis, api-mobile, api (web), dan worker sendiri.

Basis datanya salinan templat `uji_templat` (scripts/uji/rust.sh siapkan). Semua nama berawalan `uji-mobile-` dan dihapus saat
selesai; kontainer dan basis data lain tidak disentuh, kecuali templat yang dibaca dari PG_CONTAINER.
"""
import base64
import hashlib
import hmac
import http.client
import http.server
import json
import os
import pathlib
import re
import socket
import socketserver
import struct
import subprocess
import sys
import threading
import time
import uuid
import zlib

AKAR = pathlib.Path(__file__).resolve().parents[2]
TAG = os.environ.get("IMAGE_TAG", "latest")
SUMBER_PG = os.environ.get("PG_CONTAINER", "garda-postgres")
JARINGAN = "uji-mobile-net"
RAHASIA = "rahasia-uji-alur-mobile-yang-panjang-sekali"
SANDI_DB = "sandi-uji-saja"
SANDI_DEMO = "Garda2024!"
VERSI = "1.4.0"
HP = "0190a5b2-7c1e-7000-8000-0000000000aa"
PORT = {"api-mobile": 18090, "api-mobile-ops": 18091, "api": 18092, "worker-ops": 18093}
KONTRAK = json.loads((AKAR / "openapi/mobile.json").read_text())


def jalankan(*perintah, masuk=None, boleh_gagal=False):
    hasil = subprocess.run(perintah, input=masuk, capture_output=True, text=not isinstance(masuk, bytes))
    if hasil.returncode and not boleh_gagal:
        raise RuntimeError(f"{' '.join(perintah[:4])} gagal: {hasil.stderr}")
    return hasil.stdout.strip()


def sql(teks):
    return jalankan("docker", "exec", "-i", "uji-mobile-pg", "psql", "-qtAX", "-v", "ON_ERROR_STOP=1", "-U", "garda",
                    "-d", "garda", masuk=teks)


# --- Penyimpanan foto -------------------------------------------------------------------------------------------------


class S3Tiruan(http.server.BaseHTTPRequestHandler):
    """Cukup untuk menyimpan, membaca, dan menghapus satu objek; `mati` memutus setiap koneksi."""

    protocol_version = "HTTP/1.1"
    objek, mati = {}, False

    def _jawab(self, status, isi=b"", panjang=None):
        self.send_response(status)
        self.send_header("ETag", f'"{hashlib.md5(isi).hexdigest()}"')
        self.send_header("Last-Modified", "Thu, 24 Dec 2026 01:00:00 GMT")
        self.send_header("Content-Length", str(len(isi) if panjang is None else panjang))
        self.end_headers()
        self.wfile.write(isi)

    def _putus(self):
        if S3Tiruan.mati:
            self.close_connection = True
        return S3Tiruan.mati

    def do_PUT(self):
        isi = self.rfile.read(int(self.headers["Content-Length"]))
        if not self._putus():
            S3Tiruan.objek[self.path.split("?")[0]] = isi
            self._jawab(200)

    def do_GET(self):
        if not self._putus():
            isi = S3Tiruan.objek.get(self.path.split("?")[0])
            self._jawab(404 if isi is None else 200, isi or b"")

    def do_HEAD(self):
        if not self._putus():
            isi = S3Tiruan.objek.get(self.path.split("?")[0])
            self._jawab(404 if isi is None else 200, panjang=len(isi or b""))

    def do_DELETE(self):
        if not self._putus():
            S3Tiruan.objek.pop(self.path.split("?")[0], None)
            self._jawab(204)

    def do_POST(self):
        """DeleteObjects: worker dan API menghapus lewat jalur ini juga untuk satu objek."""
        isi = self.rfile.read(int(self.headers["Content-Length"])).decode()
        if self._putus():
            return
        ember, _, kueri = self.path.partition("?")
        if kueri.rstrip("=") != "delete":
            return self._jawab(501)
        kunci = re.findall(r"<Key>([^<]+)</Key>", isi)
        for k in kunci:
            S3Tiruan.objek.pop(f"{ember.rstrip('/')}/{k}", None)
        hasil = "".join(f"<Deleted><Key>{k}</Key></Deleted>" for k in kunci)
        self._jawab(200, f"<DeleteResult>{hasil}</DeleteResult>".encode())

    def log_message(self, *_):
        pass


# --- Jaringan yang putus ----------------------------------------------------------------------------------------------


class Putus(socketserver.ThreadingTCPServer):
    """Perantara ke api-mobile yang memutus satu permintaan: `sebelum`, `tengah`, atau `sesudah` server menjawab."""

    daemon_threads = True
    allow_reuse_address = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), PutusPenangan)
        self.cara = "sebelum"
        threading.Thread(target=self.serve_forever, daemon=True).start()


class PutusPenangan(socketserver.BaseRequestHandler):
    def handle(self):
        cara = self.server.cara
        if cara == "sebelum":
            return
        data = b""
        while b"\r\n\r\n" not in data:
            data += self.request.recv(65536)
        kepala, isi = data.split(b"\r\n\r\n", 1)
        panjang = int(re.search(rb"(?i)content-length: *(\d+)", kepala).group(1))
        while len(isi) < panjang:
            isi += self.request.recv(65536)
        with socket.create_connection(("127.0.0.1", PORT["api-mobile"])) as server:
            if cara == "tengah":
                server.sendall(kepala + b"\r\n\r\n" + isi[: panjang // 2])
                time.sleep(0.1)
                return
            server.sendall(kepala + b"\r\n\r\n" + isi)
            server.recv(65536)  # Server sudah selesai; jawabannya tidak pernah sampai ke HP.


# --- Klien ------------------------------------------------------------------------------------------------------------

POLA = [(m.upper(), p, re.compile("^" + re.sub(r"\{\w+\}", "[^/]+", p) + "$"))
        for p, item in sorted(KONTRAK["paths"].items(), key=lambda x: "{" in x[0]) for m in item]
TERLIHAT = {}


class Terputus(Exception):
    pass


class Jawaban:
    def __init__(self, status, header, badan):
        self.status, self.header, self.badan = status, header, badan
        try:
            self.isi = json.loads(badan) if badan else None
        except ValueError:
            self.isi = None

    @property
    def data(self):
        return self.isi["data"]

    @property
    def kode(self):
        return (self.isi or {}).get("error", {}).get("code")

    def __repr__(self):
        return f"{self.status} {self.badan[:400]!r}"


def minta(metode, path, token=None, isi=None, header=None, port=None, versi=VERSI, hp=None, koneksi=None):
    """Satu permintaan; `isi` dict menjadi JSON, bytes dikirim apa adanya. Status per rute dicatat untuk cakupan."""
    h = {"X-App-Version": versi, "X-Platform": "android", "X-Device-Id": hp or HP}
    if token:
        h["Authorization"] = f"Bearer {token}"
    if isinstance(isi, (dict, list)):
        isi, h["Content-Type"] = json.dumps(isi).encode(), "application/json"
    h |= header or {}
    port = port or PORT["api-mobile"]
    k = koneksi or http.client.HTTPConnection("127.0.0.1", port, timeout=60)
    try:
        k.request(metode, path, isi if isi is not None else (b"" if metode != "GET" else None), h)
        r = k.getresponse()
        jawab = Jawaban(r.status, r.headers, r.read())
    except (OSError, http.client.HTTPException) as e:
        raise Terputus(str(e)) from e
    finally:
        if not koneksi:
            k.close()
    if port == PORT["api-mobile"]:
        for m, pola, cocok in POLA:
            if m == metode and cocok.match(path.split("?")[0]):
                TERLIHAT.setdefault((m, pola), set()).add(jawab.status)
                break
    return jawab


def harap(jawab, status, kode=None):
    if jawab.status != status or kode and jawab.kode != kode:
        raise AssertionError(f"diharapkan {status} {kode or ''}, dijawab {jawab}")
    return jawab


def png(sisi=64, warna=120):
    """Foto kecil yang benar-benar bisa dibuka."""
    baris = b"".join(b"\0" + bytes((warna, (x + y) % 256, x % 256)[c] for x in range(sisi) for c in range(3))
                     for y in range(sisi))
    potong = lambda n, d: struct.pack(">I", len(d)) + n + d + struct.pack(">I", zlib.crc32(n + d))
    return (b"\x89PNG\r\n\x1a\n" + potong(b"IHDR", struct.pack(">IIBBBBB", sisi, sisi, 8, 2, 0, 0, 0))
            + potong(b"IDAT", zlib.compress(baris)) + potong(b"IEND", b""))


def formulir(foto):
    batas = "batas-uji"
    isi = (f'--{batas}\r\nContent-Disposition: form-data; name="foto"; filename="a.png"\r\n'
           f"Content-Type: image/png\r\n\r\n").encode() + foto + f"\r\n--{batas}--\r\n".encode()
    return isi, {"Content-Type": f"multipart/form-data; boundary={batas}"}


def totp(rahasia, geser=0):
    kunci = base64.b32decode(rahasia + "=" * (-len(rahasia) % 8))
    d = hmac.new(kunci, struct.pack(">Q", int(time.time()) // 30 + geser), "sha1").digest()
    o = d[-1] & 15
    return f"{(struct.unpack('>I', d[o:o + 4])[0] & 0x7FFFFFFF) % 10**6:06d}"


def token_buatan(uid, izin, aud="garda-mobile", umur=900, peran="OPS_MAHASISWA"):
    b64 = lambda b: base64.urlsafe_b64encode(b).rstrip(b"=").decode()
    kini = int(time.time())
    klaim = {"sub": uid, "user_id": uid, "role": peran, "permissions": izin, "iss": "garda-auth", "aud": [aud],
             "iat": kini - 3600, "nbf": kini - 3600, "exp": kini + umur}
    isi = b64(b'{"alg":"HS256","typ":"JWT"}') + "." + b64(json.dumps(klaim).encode())
    return isi + "." + b64(hmac.new(RAHASIA.encode(), isi.encode(), "sha256").digest())


# --- Data uji ---------------------------------------------------------------------------------------------------------


def akun(nama, peran="OPS_MAHASISWA", kabupaten="1171"):
    """Akun aktif dengan sandi demo; mengembalikan (id, email)."""
    uid, email = str(uuid.uuid4()), f"{nama}-{uuid.uuid4().hex[:6]}@uji.local"
    sql(f"""INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga, kabupaten_kode)
            SELECT '{uid}', 'Uji {nama}', '{email}', password_hash, '{peran}', lapis, 'AKTIF', 'Uji', '{kabupaten}'
            FROM pengguna WHERE peran = '{peran}' AND password_hash IS NOT NULL LIMIT 1""")
    return uid, email


def masuk(email, **opsi):
    return harap(minta("POST", "/v1/auth/login", isi={"email": email, "password": SANDI_DEMO, "device": "HP uji"}, **opsi), 200).data


# --- Kontainer --------------------------------------------------------------------------------------------------------


def hapus():
    # Nama yang persis, supaya kontainer lain dengan awalan mirip tidak ikut terhapus.
    for n in ("pg", "redis", "api-mobile", "api", "worker"):
        jalankan("docker", "rm", "-fv", f"uji-mobile-{n}", boleh_gagal=True)
    jalankan("docker", "network", "rm", JARINGAN, boleh_gagal=True)


def tunggu(cek, apa, detik=20):
    batas = time.time() + detik
    while time.time() < batas:
        try:
            if cek():
                return
        except (Terputus, OSError):
            pass
        time.sleep(0.2)
    raise AssertionError(f"{apa} belum siap setelah {detik} detik; lihat docker logs uji-mobile-*")


def siap(port):
    k = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        k.request("GET", "/readyz")
        return k.getresponse().status == 200
    except http.client.HTTPException:
        return False
    finally:
        k.close()


def layanan(nama, citra=None, **env):
    """Satu layanan dengan pembatasan yang sama seperti docker/compose.yaml."""
    memori, port = {
        "api-mobile": ("256m", [(PORT["api-mobile"], 8080), (PORT["api-mobile-ops"], 9090)]),
        "api": ("256m", [(PORT["api"], 8080)]),
        "worker": ("128m", [(PORT["worker-ops"], 9092)]),
    }[nama]
    env = {
        "APP_ENV": "development", "APP_ADDR": "0.0.0.0:8080", "OPS_ADDR": "0.0.0.0:9090", "JWT_SECRET": RAHASIA,
        "AES_KEY": "0123456789abcdef0123456789abcdef", "DB_MAX_CONNECTIONS": "20",
        "DATABASE_URL": f"postgres://garda_app:{SANDI_DB}@uji-mobile-pg:5432/garda?sslmode=disable",
        "REDIS_URL": "redis://uji-mobile-redis:6379", "TRUSTED_PROXIES": "172.16.0.0/12,192.168.0.0/16",
        "S3_ENDPOINT": f"http://host.docker.internal:{S3_PORT}", "S3_REGION": "auto", "S3_BUCKET": "uji",
        "S3_ACCESS_KEY_ID": "uji", "S3_SECRET_ACCESS_KEY": "uji-saja", "AUTH_RATE_LIMIT_PER_MENIT": "100000",
        "MOBILE_ANDROID_MIN_VERSION": "1.2.0", "MOBILE_ANDROID_LATEST_VERSION": "1.4.0",
        "MOBILE_ANDROID_STORE_URL": "https://play.google.com/store/apps/details?id=uji",
        "MOBILE_IOS_MIN_VERSION": "1.0.0", "S3_PREFIX_LAPANGAN": "/lapangan//",
        "SSO_GOOGLE_ENABLED": "true", "SSO_GOOGLE_CLIENT_ID": "klien-uji", "SSO_GOOGLE_CLIENT_SECRET": "uji-saja",
    } | env
    jalankan("docker", "rm", "-fv", f"uji-mobile-{nama}", boleh_gagal=True)
    perintah = ["docker", "run", "-d", "--name", f"uji-mobile-{nama}", "--network", JARINGAN, "--memory", memori,
                "--read-only", "--cap-drop", "ALL", "--security-opt", "no-new-privileges:true"]
    if sys.platform != "darwin":
        perintah += ["--add-host", "host.docker.internal:host-gateway"]
    for luar, dalam in port:
        perintah += ["-p", f"127.0.0.1:{luar}:{dalam}"]
    for k, v in env.items():
        perintah += ["-e", f"{k}={v}"]
    jalankan(*perintah, citra or f"garda-{nama}:{TAG}")


def pasang(*nama):
    global S3_PORT
    s3 = http.server.ThreadingHTTPServer(("127.0.0.1" if sys.platform == "darwin" else "0.0.0.0", 0), S3Tiruan)
    S3_PORT = s3.server_address[1]
    threading.Thread(target=s3.serve_forever, daemon=True).start()
    hapus()
    jalankan("docker", "network", "create", JARINGAN)
    jalankan("docker", "run", "-d", "--name", "uji-mobile-pg", "--network", JARINGAN, "-e", "POSTGRES_USER=garda", "-e",
             f"POSTGRES_PASSWORD={SANDI_DB}", "-e", "POSTGRES_DB=garda", "postgres:16-alpine")
    jalankan("docker", "run", "-d", "--name", "uji-mobile-redis", "--network", JARINGAN, "redis:7-alpine")
    # Lewat TCP: server sementara saat inisialisasi hanya menerima soket Unix.
    tunggu(lambda: "accepting" in jalankan("docker", "exec", "uji-mobile-pg", "pg_isready", "-h", "127.0.0.1",
                                           boleh_gagal=True), "PostgreSQL")
    sql("CREATE ROLE garda_aplikasi NOLOGIN")
    ambil = subprocess.Popen(["docker", "exec", SUMBER_PG, "sh", "-c", 'pg_dump -U "$POSTGRES_USER" -O -d uji_templat'],
                             stdout=subprocess.PIPE)
    isi = subprocess.run(["docker", "exec", "-i", "uji-mobile-pg", "psql", "-q", "-v", "ON_ERROR_STOP=1", "-U", "garda", "-d",
                          "garda"], stdin=ambil.stdout, stdout=subprocess.DEVNULL)
    if ambil.wait() or isi.returncode:
        sys.exit("templat tidak bisa disalin; jalankan scripts/uji/rust.sh siapkan")
    env = os.environ | {"DB_APP_USER": "garda_app", "DB_APP_PASSWORD": SANDI_DB, "DB_USER": "garda", "DB_NAME": "garda",
                        "PSQL_CMD": "docker exec -i uji-mobile-pg psql -U garda -d garda"}
    subprocess.run([AKAR / "scripts/provision_db_app_user.sh"], env=env, check=True, stdout=subprocess.DEVNULL)
    sql("ANALYZE")
    for n in nama:
        layanan(n)
    if "api-mobile" in nama:
        tunggu(lambda: siap(PORT["api-mobile-ops"]), "api-mobile")
    if "api" in nama:
        tunggu(lambda: minta("GET", "/v1/auth/sso/status", port=PORT["api"]).status == 200, "api")
    if "worker" in nama:
        tunggu(lambda: siap(PORT["worker-ops"]), "worker")


def metrik(port, nama):
    """Nilai per label dari satu metrik."""
    k = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    k.request("GET", "/metrics")
    teks = k.getresponse().read().decode()
    k.close()
    return {label or "": float(n) for label, n in re.findall(rf"^{nama}(?:{{(.*)}})? ([\d.e+-]+)$", teks, re.M)}
