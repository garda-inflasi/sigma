#!/usr/bin/env python3
"""Garda Inflasi: backup terjadwal ke S3/R2 dan pemulihannya. Panduan: docs/BACKUP.md.

Perintah: jalankan | daftar | status | cek | verifikasi | pulihkan | kembalikan

Dump, manifest, dan uji restore dikerjakan backup.sh dan verify-restore.sh di folder yang sama. Skrip ini
menambahkan zip, enkripsi rahasia, unggah, retensi, pemeriksaan kapasitas, dan penukaran database.
Hanya memakai pustaka standar Python dan `openssl`, supaya bisa dijalankan di VM baru tanpa memasang apa pun.
"""

import argparse
import contextlib
import datetime as dt
import fcntl
import hashlib
import hmac
import http.client
import json
import os
import re
import shutil
import signal
import smtplib
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.parse
import xml.etree.ElementTree as ET
import zipfile
from email.message import EmailMessage
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
WIB = dt.timezone(dt.timedelta(hours=7), "WIB")
LINGKUNGAN = {"dev": "dev", "development": "dev", "staging": "staging", "prod": "prod", "production": "prod"}
FOLDER_DATA = {"raw", "silver", "gold", "models", "memory", "curated", "_shadow", "backup"}
POLA_ID = re.compile(r"garda-(dev|staging|prod)-(\d{8}T\d{6})-WIB")
POLA_KUNCI = re.compile(r"\d{4}/\d{2}/\d{2}/(garda-(dev|staging|prod)-\d{8}T\d{6}-WIB)\.zip(\.sha256)?")
MB, GB = 1024**2, 1024**3
KODE_TERKUNCI = 75


class Gagal(Exception):
    """Kegagalan yang pesannya cukup jelas untuk operator (tanpa traceback)."""


def log(tingkat, pesan):
    print(f"{dt.datetime.now(WIB):%Y-%m-%d %H:%M:%S} WIB [{tingkat}] {pesan}", file=sys.stderr, flush=True)


def info(pesan):
    log("INFO", pesan)


def ukuran(n):
    return f"{n / GB:.2f} GB" if n >= GB else f"{n / MB:.1f} MB" if n >= MB else f"{n / 1024:.1f} KB"


def sha256_berkas(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


# ── Konfigurasi ────────────────────────────────────────────────────────────


def baca_env(path):
    """KEY=VALUE sederhana; tanda kutip di kedua ujung dibuang."""
    hasil = {}
    if path.is_file():
        for baris in path.read_text().splitlines():
            m = re.match(r"\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_]*)=(.*)$", baris)
            if m:
                nilai = m[2].strip()
                if len(nilai) >= 2 and nilai[0] == nilai[-1] and nilai[0] in "'\"":
                    nilai = nilai[1:-1]
                hasil[m[1]] = nilai
    return hasil


class Konfig:
    def __init__(self, akar):
        self.akar = akar
        self.env = {**baca_env(akar / ".env"), **os.environ}
        get = self.get
        self.db = get("POSTGRES_DB", "garda_inflasi")
        self.pguser = get("POSTGRES_USER", "garda")
        self.pg = get("PG_CONTAINER", "garda-postgres")
        self.redis = get("BACKUP_REDIS_CONTAINER", "garda-redis")
        self.dir = Path(get("BACKUP_LOKAL_DIR", str(akar / "backups" / "terjadwal")))
        self.penerima = Path(get("BACKUP_PENERIMA", str(akar / "penerima-backup.pem")))
        self.retensi_hari = self.bulat("BACKUP_S3_RETENSI_HARI", 7)
        self.min_simpan = self.bulat("BACKUP_S3_MIN_SIMPAN", 3)
        self.lokal_simpan = self.bulat("BACKUP_LOKAL_SIMPAN", 2)
        self.maks_s3 = self.bulat("BACKUP_S3_MAKS_MB", 5120) * MB
        self.cadangan_disk = self.bulat("BACKUP_CADANGAN_DISK_MB", 2048) * MB
        self.volume = get("BACKUP_VOLUME", "garda_lapangan_uploads garda-app_audit_arsip").split()
        self.volume_rahasia = get("BACKUP_VOLUME_RAHASIA", "caddy-gardainflasi_caddy_data").split()
        self.konfig = get(
            "BACKUP_KONFIG", ".env .env.tags compose docker db/migrations ../caddy-gardainflasi"
        ).split()
        self.penulis = get(
            "BACKUP_PENULIS", "garda-web garda-api garda-api-mobile garda-worker garda-crawler garda-ml-worker garda-ml"
        ).split()
        if self.retensi_hari < 1 or self.min_simpan < 1 or self.lokal_simpan < 0:
            raise Gagal("Retensi minimal 1 hari dan BACKUP_S3_MIN_SIMPAN minimal 1.")

    def get(self, nama, bawaan=""):
        return (self.env.get(nama) or "").strip() or bawaan

    def bulat(self, nama, bawaan):
        nilai = self.get(nama, str(bawaan))
        if not nilai.isdigit():
            raise Gagal(f"{nama} harus bilangan bulat.")
        return int(nilai)

    def s3(self):
        """Aturan yang sama dengan crates/kernel/src/storage_env.rs."""
        nama = self.get("DEPLOY_ENV").lower()
        if nama not in LINGKUNGAN:
            raise Gagal("DEPLOY_ENV wajib diisi: dev, staging, atau prod.")
        env = LINGKUNGAN[nama]
        server = self.get("APP_ENV").lower() in ("prod", "production")
        if env != "dev" and not server:
            raise Gagal(f"DEPLOY_ENV={env} hanya untuk server (APP_ENV=production).")
        milik = {e: self.get(f"S3_BUCKET_{e.upper()}") for e in ("dev", "staging", "prod")}
        terisi = [b for b in milik.values() if b]
        if len(terisi) != len(set(terisi)):
            raise Gagal("Dua S3_BUCKET_<LINGKUNGAN> menunjuk lokasi yang sama.")
        if terisi and not milik[env]:
            raise Gagal(f"DEPLOY_ENV={env} tetapi S3_BUCKET_{env.upper()} kosong.")
        lokasi = milik[env] or self.get("S3_BUCKET")
        bucket, garis, folder = lokasi.partition("/")
        if garis and (not re.fullmatch(r"[A-Za-z0-9_-]+", folder) or folder in FOLDER_DATA):
            raise Gagal(f"Folder akar bucket '{folder}' tidak valid.")

        def pasangan(awalan, akhiran=""):
            a, b = (self.get(f"{awalan}_{n}{akhiran}") for n in ("ACCESS_KEY_ID", "SECRET_ACCESS_KEY"))
            if bool(a) != bool(b):
                raise Gagal(f"{awalan}_ACCESS_KEY_ID{akhiran} dan pasangannya harus diisi berdua.")
            return (a, b) if a else None

        kunci = pasangan("BACKUP_S3") or pasangan("S3", f"_{env.upper()}") or pasangan("S3")
        endpoint = self.get(f"S3_ENDPOINT_{env.upper()}") or self.get("S3_ENDPOINT")
        if not (bucket and endpoint and kunci):
            raise Gagal("S3 belum lengkap: endpoint, bucket, dan kunci wajib diisi.")
        return env, S3(endpoint, self.get("S3_REGION", "auto"), bucket, *kunci), f"{folder}/" if folder else ""


# ── S3 ─────────────────────────────────────────────────────────────────────


class S3:
    """Klien S3 kecil (SigV4, path-style). SHA-256 isi ikut ditandatangani, jadi server menolak isi yang berubah."""

    MAKS_OBJEK = 4900 * MB  # batas satu PUT adalah 5 GB

    def __init__(self, endpoint, region, bucket, kunci_id, kunci_rahasia):
        u = urllib.parse.urlsplit(endpoint)
        if u.scheme not in ("http", "https") or not u.netloc:
            raise Gagal("S3_ENDPOINT harus berupa URL http(s).")
        self.tls, self.host, self.awal = u.scheme == "https", u.netloc, u.path.rstrip("/")
        self.region, self.bucket, self.kid, self.ks = region, bucket, kunci_id, kunci_rahasia

    def _sekali(self, metode, kunci, query, sumber, tujuan):
        sha = sha256_berkas(sumber) if isinstance(sumber, Path) else hashlib.sha256(sumber or b"").hexdigest()
        panjang = sumber.stat().st_size if isinstance(sumber, Path) else len(sumber or b"")
        jalur = urllib.parse.quote(f"{self.awal}/{self.bucket}" + (f"/{kunci}" if kunci else ""), safe="/-_.~")
        q = "&".join(
            f"{urllib.parse.quote(k, safe='-_.~')}={urllib.parse.quote(v, safe='-_.~')}"
            for k, v in sorted(query.items())
        )
        waktu = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        kepala = {"host": self.host, "x-amz-content-sha256": sha, "x-amz-date": waktu}
        nama = ";".join(sorted(kepala))
        kanonik = "\n".join(
            [metode, jalur, q, *(f"{k}:{kepala[k]}" for k in sorted(kepala)), "", nama, sha]
        )
        lingkup = f"{waktu[:8]}/{self.region}/s3/aws4_request"
        naskah = "\n".join(["AWS4-HMAC-SHA256", waktu, lingkup, hashlib.sha256(kanonik.encode()).hexdigest()])
        k = f"AWS4{self.ks}".encode()
        for bagian in (*lingkup.split("/"), naskah):
            k = hmac.new(k, bagian.encode(), hashlib.sha256).digest()
        kepala["authorization"] = (
            f"AWS4-HMAC-SHA256 Credential={self.kid}/{lingkup}, SignedHeaders={nama}, Signature={k.hex()}"
        )
        kepala["content-length"] = str(panjang)
        kelas = http.client.HTTPSConnection if self.tls else http.client.HTTPConnection
        conn = kelas(self.host, timeout=60)
        try:
            with open(sumber, "rb") if isinstance(sumber, Path) else contextlib.nullcontext(sumber) as badan:
                conn.request(metode, jalur + (f"?{q}" if q else ""), body=badan or None, headers=kepala)
                r = conn.getresponse()
                if tujuan is not None and r.status == 200:
                    with open(tujuan, "wb") as f:
                        shutil.copyfileobj(r, f, MB)
                    if r.length:
                        raise OSError("unduhan terpotong")
                    return r.status, b""
                return r.status, r.read()
        finally:
            conn.close()

    def minta(self, metode, kunci="", query=None, sumber=None, tujuan=None, boleh=(200, 204)):
        for ke in range(5):
            try:
                status, isi = self._sekali(metode, kunci, query or {}, sumber, tujuan)
                if status in boleh:
                    return status, isi
                m = re.search(rb"<Code>([^<]*)</Code>", isi)
                sebab = f"HTTP {status} {m[1].decode() if m else ''}".strip()
                if status < 500 and status not in (408, 429):
                    raise Gagal(f"S3 {metode} {kunci or '(daftar)'} ditolak: {sebab}")
            except (OSError, http.client.HTTPException) as e:
                sebab = f"{type(e).__name__}: {e}"
            if ke < 4:
                jeda = 2 ** (ke + 1)
                log("WARN", f"S3 {metode} {kunci} gagal ({sebab}); coba lagi dalam {jeda} detik.")
                time.sleep(jeda)
        raise Gagal(f"S3 {metode} {kunci} tetap gagal setelah 5 percobaan: {sebab}")

    def daftar(self, prefiks):
        token = None
        while True:
            q = {"list-type": "2", "prefix": prefiks, **({"continuation-token": token} if token else {})}
            akar = ET.fromstring(self.minta("GET", query=q)[1])
            ns = {"s": akar.tag[1:].split("}")[0]} if akar.tag.startswith("{") else {"s": ""}
            for c in akar.findall("s:Contents", ns):
                yield c.findtext("s:Key", "", ns), int(c.findtext("s:Size", "0", ns))
            token = akar.findtext("s:NextContinuationToken", None, ns)
            if not token:
                return


class Gudang:
    """Satu-satunya jalan ke folder backup/ lingkungan aktif; kunci di luar folder itu tidak bisa dibentuk."""

    def __init__(self, env, s3, akar):
        self.env, self.s3, self.akar, self.prefiks = env, s3, akar, f"{akar}backup/"

    def unggah(self, rel, sumber):
        if isinstance(sumber, Path) and sumber.stat().st_size > S3.MAKS_OBJEK:
            raise Gagal("Zip melebihi 4,9 GB; satu PUT S3 tidak cukup. Perlu unggahan multipart.")
        self.s3.minta("PUT", self.prefiks + rel, sumber=sumber)

    def unduh(self, rel, tujuan):
        self.s3.minta("GET", self.prefiks + rel, tujuan=tujuan)

    def baca(self, rel):
        status, isi = self.s3.minta("GET", self.prefiks + rel, boleh=(200, 404))
        return isi if status == 200 else None

    def hapus(self, rel):
        m = POLA_KUNCI.fullmatch(rel)
        if not m or m[2] != self.env:
            raise Gagal(f"Menolak menghapus objek yang bukan backup {self.env}: {rel}")
        self.s3.minta("DELETE", self.prefiks + rel)

    def semua(self):
        """{id: {rel, ukuran, sah, waktu}}, terbaru dulu. Sah berarti ada .sha256, yang baru diunggah setelah lolos uji."""
        zip_, tanda = {}, set()
        for kunci, besar in self.s3.daftar(self.prefiks):
            rel = kunci[len(self.prefiks):]
            m = POLA_KUNCI.fullmatch(rel)
            if m and m[2] == self.env:
                if m[3]:
                    tanda.add(m[1])
                else:
                    zip_[m[1]] = {"rel": rel, "ukuran": besar, "waktu": waktu_id(m[1])}
        for i, d in zip_.items():
            d["sah"] = i in tanda
        return dict(sorted(zip_.items(), reverse=True))

    def terbaru(self):
        isi = self.baca("latest.json")
        return json.loads(isi) if isi else None

    def data_lain(self):
        """Jumlah dan ukuran objek per folder di luar backup/ (dan di luar dev/ bila lingkungan ini memakai akar bucket)."""
        hasil = {}
        for kunci, besar in self.s3.daftar(self.akar):
            folder = kunci[len(self.akar):].split("/")[0]
            if folder not in ("backup", "dev") or (folder == "dev" and self.akar):
                d = hasil.setdefault(folder, {"objek": 0, "byte": 0})
                d["objek"] += 1
                d["byte"] += besar
        return hasil


def waktu_id(id_):
    return dt.datetime.strptime(POLA_ID.fullmatch(id_)[2], "%Y%m%dT%H%M%S").replace(tzinfo=WIB)


# ── Perintah luar ──────────────────────────────────────────────────────────


def perintah(argv, *, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL, env=None, tampil=False):
    """tampil=True meneruskan stderr (log skrip lama); selain itu stderr hanya muncul bila gagal."""
    r = subprocess.run(argv, stdin=stdin, stdout=stdout, stderr=None if tampil else subprocess.PIPE, env=env)
    if r.returncode:
        ekor = (r.stderr or b"").decode(errors="replace").strip()[-600:]
        raise Gagal(f"{' '.join(map(str, argv[:4]))} … gagal (kode {r.returncode}) {ekor}")
    return (r.stdout or b"").decode()


class Basis:
    def __init__(self, k):
        self.k = k

    def sql(self, sql, db="postgres"):
        return perintah(
            ["docker", "exec", self.k.pg, "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-At",
             "-U", self.k.pguser, "-d", db, "-c", sql]
        ).strip()

    def ada(self, db):
        return self.sql(f"SELECT 1 FROM pg_database WHERE datname = '{db}'") == "1"

    def besar(self, db):
        return int(self.sql(f"SELECT pg_database_size('{db}')"))

    def tunggu(self, detik=180):
        batas = time.monotonic() + detik
        while True:
            try:
                self.sql("SELECT 1")
                return
            except Gagal as e:
                if time.monotonic() > batas:
                    raise Gagal(f"PostgreSQL tidak siap setelah {detik} detik: {e}") from e
                time.sleep(3)

    def bebas(self):
        baris = perintah(["docker", "exec", self.k.pg, "df", "-Pk", "/var/lib/postgresql/data"])
        return int(baris.splitlines()[-1].split()[3]) * 1024

    def skrip(self, nama, *argumen, **tambahan):
        env = {k: v for k, v in os.environ.items() if k not in ("PGHOST", "VERIFY_TABLES", "BACKUP_MANIFEST")}
        env |= {"PG_CONTAINER": self.k.pg, "PGUSER": self.k.pguser, "PGDATABASE": self.k.db, **tambahan}
        return perintah(["sh", str(SCRIPT_DIR / nama), *argumen], env=env, tampil=True).strip()

    def hak_database(self):
        """Hak dan setelan tingkat database. pg_restore tanpa --create tidak memulihkannya."""
        db = self.k.db
        hak = self.sql(
            "SELECT format('GRANT %s ON DATABASE {db} TO %s', a.privilege_type, "
            "CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE quote_ident(pg_get_userbyid(a.grantee)) END) "
            f"FROM pg_database d, aclexplode(d.datacl) a WHERE d.datname = '{db}' AND a.grantee <> d.datdba"
        ).splitlines()
        setelan = self.sql(
            "SELECT format('ALTER %s SET %I TO %s', CASE s.setrole WHEN 0 THEN 'DATABASE {db}' ELSE "
            "format('ROLE %I IN DATABASE {db}', pg_get_userbyid(s.setrole)) END, split_part(c, '=', 1), "
            "CASE WHEN split_part(c, '=', 1) IN ('search_path', 'temp_tablespaces', 'session_preload_libraries') "
            "THEN substr(c, strpos(c, '=') + 1) ELSE quote_literal(substr(c, strpos(c, '=') + 1)) END) "
            "FROM pg_db_role_setting s JOIN pg_database d ON d.oid = s.setdatabase, unnest(s.setconfig) c "
            f"WHERE d.datname = '{db}'"
        ).splitlines()
        # Hak bawaan PUBLIC selalu ada di database baru, jadi pencabutannya harus ikut dicatat.
        return ["REVOKE ALL ON DATABASE {db} FROM PUBLIC", *hak, *setelan] if hak else setelan

    def peran(self):
        return self.sql(r"SELECT rolname FROM pg_roles WHERE rolname !~ '^pg_' ORDER BY 1").splitlines()

    def bersihkan_sisa(self):
        """Hapus database uji yang tertinggal lebih dari 24 jam (proses sebelumnya mati paksa)."""
        for db in self.sql(r"SELECT datname FROM pg_database WHERE datname ~ '^garda_verify_\d{14}_\d+$'").splitlines():
            lahir = dt.datetime.strptime(db.split("_")[2], "%Y%m%d%H%M%S").replace(tzinfo=dt.timezone.utc)
            if dt.datetime.now(dt.timezone.utc) - lahir > dt.timedelta(hours=24):
                log("WARN", f"Menghapus database uji yang tertinggal: {db}")
                self.sql(f"DROP DATABASE {db} WITH (FORCE)")


def volume_ada(nama):
    return subprocess.run(["docker", "volume", "inspect", nama], capture_output=True).returncode == 0


def isi_volume(nama, *cmd, **kw):
    return perintah(
        ["docker", "run", "--rm", "--network", "none", "--cpus", "0.5", "--memory", "128m",
         "-v", f"{nama}:/v:ro", "--entrypoint", cmd[0], "postgres:16-alpine", *cmd[1:]], **kw
    )


# ── Membuat backup ─────────────────────────────────────────────────────────


@contextlib.contextmanager
def terkunci(k):
    k.dir.mkdir(parents=True, exist_ok=True, mode=0o700)
    with open(k.dir / ".kunci", "w") as f:
        try:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            log("ERROR", "Backup atau pemulihan lain sedang berjalan; dibatalkan.")
            sys.exit(KODE_TERKUNCI)
        # Kunci sudah di tangan, jadi folder kerja yang tersisa pasti milik proses yang mati.
        for sisa in k.dir.glob("kerja-*"):
            shutil.rmtree(sisa, ignore_errors=True)
        yield


@contextlib.contextmanager
def folder_kerja(k):
    kerja = Path(tempfile.mkdtemp(prefix="kerja-", dir=k.dir))
    try:
        yield kerja
    finally:
        shutil.rmtree(kerja, ignore_errors=True)


def pastikan_ruang(k, b, lokal, database):
    """Kebutuhan dijumlahkan untuk kedua lokasi karena di VM keduanya berada di disk yang sama."""
    perlu = lokal + database + k.cadangan_disk
    for nama, bebas in (("folder backup", shutil.disk_usage(k.dir).free), ("PostgreSQL", b.bebas())):
        if bebas < perlu:
            raise Gagal(
                f"Disk {nama} tidak cukup: butuh {ukuran(perlu)} (termasuk cadangan "
                f"{ukuran(k.cadangan_disk)}), bebas {ukuran(bebas)}. Tidak ada yang ditulis."
            )
    info(f"Ruang cukup: perkiraan kebutuhan {ukuran(perlu)}.")


def arsip_konfigurasi(k, tujuan):
    masuk, hilang = [], []
    with tarfile.open(tujuan, "w:gz") as t:
        for nama in k.konfig:
            p = (k.akar / nama).resolve()
            if p.exists():
                t.add(p, arcname=p.name if nama.startswith(("..", "/")) else nama)
                masuk.append(nama)
            else:
                hilang.append(nama)
    return masuk, hilang


def enkripsi(k, sumber, tujuan):
    perintah(["openssl", "cms", "-encrypt", "-binary", "-aes256", "-outform", "DER",
              "-in", str(sumber), "-out", str(tujuan), str(k.penerima)])


def baca_manifest_dump(path):
    goose, tabel = "", {}
    for baris in path.read_text().splitlines():
        if baris.startswith("goose_version="):
            goose = baris.split("=", 1)[1]
        elif baris.startswith("count|"):
            _, nama, _, sesudah = baris.split("|")
            tabel[nama] = int(sesudah)
    return goose, tabel


def buat_zip(k, b, gudang, id_, mulai, kerja):
    isi = kerja / "isi"
    (isi / "db").mkdir(parents=True)
    peringatan = []
    dump = Path(b.skrip("backup.sh", BACKUP_DIR=str(isi / "db"), BACKUP_COMPRESS=k.get("BACKUP_COMPRESS", "zstd:9")))
    goose, tabel = baca_manifest_dump(Path(f"{dump}.manifest"))

    rahasia = kerja / "rahasia"
    rahasia.mkdir()
    with open(rahasia / "globals.sql", "wb") as f:
        perintah(["docker", "exec", k.pg, "pg_dumpall", "-U", k.pguser, "--globals-only"], stdout=f)
    masuk, hilang = arsip_konfigurasi(k, rahasia / "konfigurasi.tar.gz")
    if hilang:
        peringatan.append(f"Konfigurasi tidak ditemukan: {', '.join(hilang)}")

    volume = {}
    for nama in k.volume + k.volume_rahasia:
        if not volume_ada(nama):
            volume[nama] = "tidak ada"
            continue
        (isi / "volume").mkdir(exist_ok=True)
        wadah = rahasia if nama in k.volume_rahasia else isi / "volume"
        with open(wadah / f"{nama}.tar.gz", "wb") as f:
            isi_volume(nama, "tar", "-czf", "-", "-C", "/v", ".", stdout=f)
        volume[nama] = "terenkripsi" if nama in k.volume_rahasia else "disertakan"

    with tarfile.open(kerja / "rahasia.tar", "w") as t:
        t.add(rahasia, arcname="rahasia")
    enkripsi(k, kerja / "rahasia.tar", isi / "rahasia.tar.cms")
    shutil.rmtree(rahasia)
    (kerja / "rahasia.tar").unlink()

    berkas = {
        str(p.relative_to(isi)): {"byte": p.stat().st_size, "sha256": sha256_berkas(p)}
        for p in sorted(isi.rglob("*")) if p.is_file()
    }
    manifest = {
        "format": 1, "id": id_, "lingkungan": gudang.env, "mulai": mulai.isoformat(),
        "selesai_dump": dt.datetime.now(WIB).isoformat(timespec="seconds"),
        "database": k.db, "database_byte": b.besar(k.db), "postgres": b.sql("SHOW server_version"),
        "goose": goose, "tabel": tabel, "peran": b.peran(), "hak_database": b.hak_database(),
        "dump": str(dump.relative_to(isi)), "konfigurasi": masuk, "volume": volume,
        "image": dict(
            sorted(x.split("\t") for x in perintah(["docker", "ps", "--format", "{{.Names}}\t{{.Image}}"]).splitlines())
        ),
        "s3_tidak_disalin": gudang.data_lain(), "berkas": berkas,
    }
    (isi / "manifest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False))
    berkas_zip = kerja / f"{id_}.zip"
    # Dump, tar.gz, dan CMS tidak mengecil lagi; mengompresnya dua kali hanya membuang CPU.
    with zipfile.ZipFile(berkas_zip, "w", zipfile.ZIP_STORED) as z:
        for p in sorted(isi.rglob("*")):
            if p.is_file():
                teks = p.suffix in (".json", ".manifest")
                z.write(p, p.relative_to(isi), zipfile.ZIP_DEFLATED if teks else zipfile.ZIP_STORED)
    shutil.rmtree(isi)
    return berkas_zip, manifest, peringatan


def ekstrak_teruji(berkas_zip, tujuan):
    """Buka zip dan cocokkan tiap berkas dengan manifest di dalamnya."""
    try:
        with zipfile.ZipFile(berkas_zip) as z:
            rusak = z.testzip()
            if rusak:
                raise Gagal(f"Zip rusak pada {rusak}.")
            z.extractall(tujuan)
        manifest = json.loads((tujuan / "manifest.json").read_text())
    except (zipfile.BadZipFile, OSError, ValueError, EOFError) as e:
        raise Gagal(f"Zip rusak atau tidak lengkap: {e}") from e
    nyata = {str(p.relative_to(tujuan)) for p in tujuan.rglob("*") if p.is_file()} - {"manifest.json"}
    if nyata != set(manifest["berkas"]):
        raise Gagal("Isi zip tidak sama dengan daftar di manifest.")
    for nama, d in manifest["berkas"].items():
        if sha256_berkas(tujuan / nama) != d["sha256"]:
            raise Gagal(f"SHA-256 {nama} di dalam zip tidak cocok.")
    return manifest


def ambil_teruji(gudang, rel, sha, kerja):
    """Unduh zip, cocokkan SHA-256, lalu ekstrak. Mengembalikan (folder, manifest)."""
    unduhan = kerja / "unduhan.zip"
    gudang.unduh(rel, unduhan)
    if sha256_berkas(unduhan) != sha:
        raise Gagal(f"SHA-256 {rel} tidak cocok; berkas di S3 rusak atau berubah.")
    folder = kerja / "unduhan"
    manifest = ekstrak_teruji(unduhan, folder)
    unduhan.unlink()
    info("SHA-256 unduhan dan seluruh isi zip cocok.")
    return folder, manifest


def uji_restore(b, folder, manifest, simpan_sebagai=None):
    tambahan = {"VERIFY_KEEP_DB": "1", "VERIFY_DB_NAME": simpan_sebagai} if simpan_sebagai else {"VERIFY_KEEP_DB": "0"}
    mulai = time.monotonic()
    b.skrip("verify-restore.sh", "--file", str(folder / manifest["dump"]), **tambahan)
    return round(time.monotonic() - mulai, 1)


def bandingkan(lama, baru):
    """Peringatan bila ukuran atau jumlah baris berubah lebih dari separuh sejak backup sebelumnya."""
    hasil = []
    if not lama:
        return hasil
    for nama, kunci in (("Ukuran zip", "ukuran"), ("Ukuran database", "database_byte")):
        a, z = lama.get(kunci, 0), baru[kunci]
        if a and abs(z - a) > a * 0.5:
            hasil.append(f"{nama} berubah dari {ukuran(a)} ke {ukuran(z)}")
    for nama, a in lama.get("tabel", {}).items():
        z = baru["tabel"].get(nama)
        if z is None:
            hasil.append(f"Tabel {nama} hilang (sebelumnya {a} baris)")
        elif a >= 100 and z < a * 0.5:
            hasil.append(f"Tabel {nama} menyusut dari {a} ke {z} baris")
    return hasil


def terapkan_retensi(k, gudang, sekarang):
    """Hapus yang lewat masa simpan, kecuali backup sah terbaru sebanyak BACKUP_S3_MIN_SIMPAN."""
    batas = sekarang - dt.timedelta(days=k.retensi_hari)
    semua = gudang.semua()
    dijaga = set([i for i, d in semua.items() if d["sah"]][: k.min_simpan])
    sisa = 0
    for id_, d in semua.items():
        if d["waktu"] < batas and id_ not in dijaga:
            info(f"Retensi: menghapus {id_}")
            # Tanda sah dihapus dulu, supaya backup yang setengah terhapus tidak pernah tampak sah.
            if d["sah"]:
                gudang.hapus(f"{d['rel']}.sha256")
            gudang.hapus(d["rel"])
        else:
            sisa += d["ukuran"]
    return sisa


def cmd_jalankan(k, _):
    if not k.penerima.is_file():
        raise Gagal(f"Sertifikat enkripsi {k.penerima} tidak ada. Buat dengan `make backup/kunci`.")
    gudang, b = Gudang(*k.s3()), Basis(k)
    with terkunci(k):
        mulai, t0 = dt.datetime.now(WIB).replace(microsecond=0), time.monotonic()
        id_ = f"garda-{gudang.env}-{mulai:%Y%m%dT%H%M%S}-WIB"
        rel = f"{mulai:%Y/%m/%d}/{id_}.zip"
        info(f"Backup {id_} dimulai.")
        b.tunggu()
        b.bersihkan_sisa()
        lama = gudang.terbaru()
        besar = b.besar(k.db)
        berkas_volume = sum(
            int(isi_volume(v, "du", "-sk", "/v").split()[0]) * 1024
            for v in k.volume + k.volume_rahasia if volume_ada(v)
        )
        # Dump, zip, unduhan, dan hasil ekstrak bisa ada bersamaan: 4 salinan. Tanpa riwayat, anggap dump = 1/4 database.
        zip_kira = max(lama["ukuran"] * 3 // 2 if lama else besar // 4, berkas_volume)
        pastikan_ruang(k, b, zip_kira * 4, besar * 5 // 4)

        with folder_kerja(k) as kerja:
            berkas_zip, manifest, peringatan = buat_zip(k, b, gudang, id_, mulai, kerja)
            sha, besar_zip = sha256_berkas(berkas_zip), berkas_zip.stat().st_size
            info(f"Mengunggah {ukuran(besar_zip)} ke {gudang.prefiks}{rel}")
            try:
                gudang.unggah(rel, berkas_zip)
                folder, m = ambil_teruji(gudang, rel, sha, kerja)
                detik_restore = uji_restore(b, folder, m)
            except BaseException:
                log("ERROR", "Validasi gagal; latest.json tidak diubah dan unggahan ini dihapus.")
                with contextlib.suppress(Exception):
                    gudang.hapus(rel)
                raise
            gudang.unggah(f"{rel}.sha256", f"{sha}  {id_}.zip\n".encode())
            ringkas = {
                "id": id_, "rel": rel, "sha256": sha, "ukuran": besar_zip, "database_byte": manifest["database_byte"],
                "goose": manifest["goose"], "tabel": manifest["tabel"], "mulai": manifest["mulai"],
                "tervalidasi": dt.datetime.now(WIB).isoformat(timespec="seconds"),
                "detik_total": round(time.monotonic() - t0, 1), "detik_restore": detik_restore,
            }
            peringatan += bandingkan(lama, ringkas)
            gudang.unggah("latest.json", json.dumps({**ringkas, "peringatan": peringatan}, indent=2).encode())
            info(f"Backup {id_} tervalidasi dan menjadi yang terbaru.")

            if k.lokal_simpan:
                os.replace(berkas_zip, k.dir / berkas_zip.name)
            lokal = sorted((p for p in k.dir.glob("garda-*.zip") if POLA_ID.fullmatch(p.stem)), reverse=True)
            for p in lokal[k.lokal_simpan:]:
                p.unlink()

        total = terapkan_retensi(k, gudang, dt.datetime.now(WIB))
        disk = shutil.disk_usage(k.dir)
        persen = 100 * (disk.total - disk.free) // disk.total
        if persen > 80:
            peringatan.append(f"Disk terpakai {persen}%")
        if total > k.maks_s3:
            peringatan.append(f"Total backup di S3 {ukuran(total)}, melewati batas {ukuran(k.maks_s3)}")
        gudang.unggah(
            "latest.json",
            json.dumps({**ringkas, "peringatan": peringatan, "s3_total": total, "disk_persen": persen}, indent=2).encode(),
        )
        info(
            f"SELESAI {id_}: zip {ukuran(besar_zip)}, database {ukuran(manifest['database_byte'])}, "
            f"{ringkas['detik_total']} detik, uji restore {detik_restore} detik, S3 {ukuran(total)}, disk {persen}%."
        )
        for p in peringatan:
            log("WARN", p)
        if peringatan:
            beri_tahu(k, f"Backup {gudang.env} berhasil dengan peringatan", "\n".join(peringatan))


# ── Melihat dan memeriksa ──────────────────────────────────────────────────


def cmd_daftar(k, _):
    gudang = Gudang(*k.s3())
    semua = gudang.semua()
    terbaru = (gudang.terbaru() or {}).get("id")
    for id_, d in semua.items():
        tanda = "SAH" if d["sah"] else "BELUM TERUJI"
        print(f"{id_}  {ukuran(d['ukuran']):>10}  {tanda}{'  <- terbaru' if id_ == terbaru else ''}")
    print(f"{len(semua)} backup, total {ukuran(sum(d['ukuran'] for d in semua.values()))}")


def usia_jam(terbaru):
    return (dt.datetime.now(WIB) - dt.datetime.fromisoformat(terbaru["mulai"])).total_seconds() / 3600


def periksa(k, gudang):
    """(terbaru, masalah). Masalah berisi alasan backup dianggap tidak sehat."""
    batas = k.bulat("BACKUP_USIA_MAKS_JAM", 13)
    terbaru = gudang.terbaru()
    if not terbaru:
        return None, "Belum ada backup yang tervalidasi."
    if usia_jam(terbaru) > batas:
        return terbaru, f"Backup sah terakhir berusia {usia_jam(terbaru):.1f} jam (batas {batas} jam)."
    objek = gudang.semua().get(terbaru["id"])
    if not objek or not objek["sah"] or objek["ukuran"] != terbaru["ukuran"]:
        return terbaru, f"Objek backup terbaru {terbaru['id']} hilang atau ukurannya berubah di S3."
    return terbaru, None


def cmd_status(k, _):
    gudang = Gudang(*k.s3())
    t, masalah = periksa(k, gudang)
    if t:
        print(f"Backup terbaru : {t['id']} ({usia_jam(t):.1f} jam lalu)")
        print(f"Ukuran         : zip {ukuran(t['ukuran'])}, database {ukuran(t['database_byte'])}")
        print(f"Durasi         : {t['detik_total']} detik, termasuk uji restore {t['detik_restore']} detik")
        print(f"Kapasitas      : S3 {ukuran(t.get('s3_total', 0))}, disk {t.get('disk_persen', '?')}%")
        for p in t.get("peringatan", []):
            print(f"PERINGATAN     : {p}")
    with contextlib.suppress(Gagal):
        b = Basis(k)
        for db in database_lama(k, b):
            print(f"Database lama  : {db} ({ukuran(b.besar(db))}); hapus bila sudah tidak perlu")
    print(f"Kesehatan      : {masalah or 'SEHAT'}")
    return 1 if masalah else 0


def cmd_cek(k, _):
    """Dipanggil timer tiap jam: gagal dan memberi tahu bila backup basi."""
    _, masalah = periksa(k, Gudang(*k.s3()))
    if masalah:
        raise Gagal(masalah)
    info("Backup sehat.")


def beri_tahu(k, judul, isi):
    """Kirim email lewat SMTP aplikasi. Diam bila belum diatur; judul yang sama dikirim paling sering tiap 12 jam."""
    ke, host = k.get("BACKUP_NOTIF_EMAIL"), k.get("SMTP_HOST")
    if not (ke and host):
        return
    catatan = k.dir / ".notifikasi.json"
    try:
        riwayat = json.loads(catatan.read_text()) if catatan.is_file() else {}
        if time.time() - riwayat.get(judul, 0) < 12 * 3600:
            return
        pesan = EmailMessage()
        pesan["Subject"], pesan["From"], pesan["To"] = f"[Garda] {judul}", k.get("SMTP_FROM"), ke
        pesan.set_content(f"{isi}\n\nPeriksa: make backup/status")
        port = k.bulat("SMTP_PORT", 587)
        with (smtplib.SMTP_SSL if port == 465 else smtplib.SMTP)(host, port, timeout=30) as s:
            if k.get("SMTP_USERNAME"):
                if port != 465:
                    s.starttls()
                s.login(k.get("SMTP_USERNAME"), k.get("SMTP_PASSWORD"))
            s.send_message(pesan)
        catatan.write_text(json.dumps({**riwayat, judul: time.time()}))
    except (OSError, ValueError, smtplib.SMTPException) as e:
        log("WARN", f"Email pemberitahuan gagal: {type(e).__name__}: {e}")


# ── Pemulihan ──────────────────────────────────────────────────────────────


def pilih(gudang, id_):
    """(id, rel, sha256) backup sah yang diminta, atau yang terbaru."""
    semua = gudang.semua()
    if not id_:
        id_ = (gudang.terbaru() or {}).get("id")
        if not semua.get(id_, {}).get("sah"):
            id_ = next((i for i, d in semua.items() if d["sah"]), None)
    if not id_ or id_ not in semua:
        raise Gagal(f"Backup {id_ or ''} tidak ditemukan. Lihat `make backup/list`.")
    if not semua[id_]["sah"]:
        raise Gagal(f"Backup {id_} belum pernah lolos validasi.")
    rel = semua[id_]["rel"]
    return id_, rel, gudang.baca(f"{rel}.sha256").decode().split()[0]


def cmd_verifikasi(k, a):
    gudang, b = Gudang(*k.s3()), Basis(k)
    with terkunci(k), folder_kerja(k) as kerja:
        id_, rel, sha = pilih(gudang, a.id)
        folder, m = ambil_teruji(gudang, rel, sha, kerja)
        pastikan_ruang(k, b, 0, m["database_byte"] * 5 // 4)
        detik = uji_restore(b, folder, m)
        print(f"{id_} SAH: bisa dipulihkan dalam {detik} detik, {len(m['tabel'])} tabel cocok.")


def database_lama(k, b):
    return b.sql(
        rf"SELECT datname FROM pg_database WHERE datname ~ '^{k.db}_sebelum_\d{{14}}$' ORDER BY 1 DESC"
    ).splitlines()


def konfirmasi(k, a, pertanyaan):
    if a.ya:
        if a.ya != k.db:
            raise Gagal(f"--ya harus berisi nama database: {k.db}")
        return
    if not sys.stdin.isatty():
        raise Gagal(f"Perlu konfirmasi: jalankan dari terminal atau tambahkan --ya {k.db}")
    if input(f"{pertanyaan}\nKetik nama database ({k.db}) untuk melanjutkan: ").strip() != k.db:
        raise Gagal("Dibatalkan. Database hidup tidak berubah.")


def ganti_nama(b, *pasangan):
    """Semua penggantian nama terjadi dalam satu transaksi: berhasil semua atau tidak sama sekali."""
    asal = ", ".join(f"'{a}'" for a, _ in pasangan)
    ubah = "; ".join(f"ALTER DATABASE {a} RENAME TO {z}" for a, z in pasangan)
    for ke in range(5):
        b.sql(f"SELECT count(pg_terminate_backend(pid)) FROM pg_stat_activity WHERE datname IN ({asal})")
        try:
            b.sql(f"BEGIN; {ubah}; COMMIT")
            return
        except Gagal as e:
            if ke == 4:
                raise
            log("WARN", f"Penukaran belum berhasil, dicoba lagi: {str(e)[-160:]}")
            time.sleep(1)


def keadaan(nama):
    r = subprocess.run(
        ["docker", "inspect", "-f", "{{.State.Running}} {{if .State.Health}}{{.State.Health.Status}}{{end}}", nama],
        capture_output=True, text=True,
    )
    jalan, _, sehat = r.stdout.strip().partition(" ")
    return jalan == "true", sehat


def tunggu_sehat(nama_nama, detik):
    batas = time.monotonic() + detik
    while True:
        belum = [n for n in nama_nama if keadaan(n) not in ((True, "healthy"), (True, ""))]
        if not belum:
            return []
        if time.monotonic() > batas:
            return belum
        time.sleep(2)


def tukar(k, b, pengganti, singkirkan_ke):
    """Hentikan penulis, tukar `pengganti` menjadi database hidup, nyalakan lagi. Bila tidak sehat, tukar balik."""
    hidup = b.ada(k.db)
    jalan = [n for n in k.penulis if keadaan(n)[0]]
    wajib_sehat = [n for n in jalan if keadaan(n)[1] in ("healthy", "")]
    maju = ([(k.db, singkirkan_ke)] if hidup else []) + [(pengganti, k.db)]
    ditukar = False

    def henti():
        if jalan:
            perintah(["docker", "stop", *jalan])

    def nyala():
        if jalan:
            perintah(["docker", "start", *reversed(jalan)])

    info(f"Menghentikan: {', '.join(jalan) or '(tidak ada)'}")
    try:
        henti()
        ganti_nama(b, *maju)
        ditukar = True
        segarkan_cache(k)
    finally:
        nyala()
    sakit = tunggu_sehat(wajib_sehat, k.bulat("BACKUP_TUNGGU_SEHAT_DETIK", 180))
    if sakit and ditukar and hidup:
        log("ERROR", f"Tidak sehat setelah penukaran: {', '.join(sakit)}. Mengembalikan database semula.")
        try:
            henti()
            ganti_nama(b, (k.db, pengganti), (singkirkan_ke, k.db))
            segarkan_cache(k)
        finally:
            nyala()
        raise Gagal(f"Penukaran dibatalkan; database semula aktif lagi.")
    if sakit:
        raise Gagal(f"Database sudah aktif, tetapi layanan ini belum sehat: {', '.join(sakit)}")


def segarkan_cache(k):
    """Naikkan epoch agar API tidak menyajikan angka dari database sebelumnya."""
    for kunci in ("apiv2:dash:epoch", "ml:epoch"):
        r = subprocess.run(["docker", "exec", k.redis, "redis-cli", "INCR", kunci], capture_output=True, text=True)
        if r.returncode or not r.stdout.strip().isdigit():
            log("WARN", f"Epoch cache {kunci} tidak bisa dinaikkan; cache lama hilang sendiri setelah TTL.")


def stempel():
    return dt.datetime.now(dt.timezone.utc).strftime("%Y%m%d%H%M%S")


def cmd_pulihkan(k, a):
    gudang, b = Gudang(*k.s3()), Basis(k)
    with terkunci(k), folder_kerja(k) as kerja:
        t0 = time.monotonic()
        b.tunggu()
        id_, rel, sha = pilih(gudang, a.id)
        info(f"Memulihkan {id_} (dibuat {waktu_id(id_):%d-%m-%Y %H:%M} WIB).")
        folder, m = ambil_teruji(gudang, rel, sha, kerja)
        kurang = set(m["peran"]) - set(b.peran())
        if kurang:
            raise Gagal(
                f"Peran belum ada di server ini: {', '.join(sorted(kurang))}. Jalankan globals.sql dulu "
                "(docs/BACKUP.md, bagian VM hilang total)."
            )
        hidup = b.ada(k.db)
        pastikan_ruang(k, b, b.besar(k.db) // 4 if hidup else 0, m["database_byte"] * 5 // 4)
        waktu = stempel()
        baru = f"garda_verify_{waktu}_{os.getpid()}"
        selesai = False
        try:
            uji_restore(b, folder, m, simpan_sebagai=baru)
            for perintah_sql in m["hak_database"]:
                b.sql(perintah_sql.replace("{db}", baru))
            b.sql("ANALYZE", baru)

            print(f"\nBackup            : {id_}")
            print(f"Isi               : {len(m['tabel'])} tabel, {ukuran(m['database_byte'])}, migrasi {m['goose']}")
            if hidup:
                ringkas_beda(b, k, m)
            print()
            konfirmasi(k, a, f"Database hidup {k.db} akan diganti; data setelah backup di atas tidak ikut.")
            if hidup and not a.tanpa_backup_awal:
                try:
                    awal = k.dir.parent / "sebelum-pulih"
                    awal.mkdir(mode=0o700, exist_ok=True)
                    info(f"Kondisi saat ini disimpan: {b.skrip('backup.sh', BACKUP_DIR=str(awal))}")
                except Gagal as e:
                    raise Gagal(
                        f"Backup kondisi saat ini gagal: {e}. Bila database memang korup, ulangi dengan "
                        "--tanpa-backup-awal; database lama tetap disimpan dengan nama lain."
                    ) from e
            lama = f"{k.db}_sebelum_{waktu}"
            tukar(k, b, baru, lama)
            selesai = True
        finally:
            if not selesai:
                with contextlib.suppress(Exception):
                    # Setelah penukaran, nama ini sudah tidak ada, jadi database hidup tidak pernah tersentuh.
                    b.sql(f"DROP DATABASE IF EXISTS {baru} WITH (FORCE)")
        print(f"\nPEMULIHAN SELESAI dalam {time.monotonic() - t0:.0f} detik. {k.db} kini berisi {id_}.")
        if hidup:
            print(f"Database lama disimpan sebagai {lama}. Batalkan dengan `make backup/undo`.")


def ringkas_beda(b, k, m):
    try:
        goose = b.sql("SELECT COALESCE(max(version_id), 0) FROM goose_db_version WHERE is_applied", k.db)
        if goose != m["goose"]:
            print(f"PERHATIAN         : migrasi database hidup {goose}, backup {m['goose']}. "
                  "Jalankan deploy dengan migrasi setelah pemulihan.")
        kini = {
            baris.split("|")[0]: int(baris.split("|")[1])
            for baris in perintah(
                ["sh", "-c", '. "$1/lib.sh"; row_counts "$2"', "sh", str(SCRIPT_DIR), k.db],
                env={**os.environ, "PG_CONTAINER": k.pg, "PGUSER": k.pguser, "PGDATABASE": k.db},
            ).splitlines()
        }
    except Gagal as e:
        print(f"Database hidup tidak bisa dibaca: {str(e)[-200:]}")
        return
    beda = [(t, kini.get(t), m["tabel"].get(t)) for t in sorted(kini.keys() | m["tabel"].keys())]
    beda = [x for x in beda if x[1] != x[2]]
    beda.sort(key=lambda x: -abs((x[1] or 0) - (x[2] or 0)))
    print(f"Tabel yang berbeda: {len(beda)} (hidup -> backup)")
    for t, h, z in beda[:15]:
        print(f"  {t:<36} {'tidak ada' if h is None else h} -> {'tidak ada' if z is None else z}")


def cmd_kembalikan(k, a):
    b = Basis(k)
    with terkunci(k):
        lama = database_lama(k, b)
        if not lama:
            raise Gagal(f"Tidak ada database {k.db}_sebelum_* untuk dikembalikan.")
        konfirmasi(k, a, f"{k.db} akan ditukar kembali dengan {lama[0]}.")
        singkir = f"{k.db}_sebelum_{stempel()}"
        tukar(k, b, lama[0], singkir)
        print(f"{lama[0]} aktif kembali sebagai {k.db}. Database yang digantikan: {singkir}.")


def main():
    p = argparse.ArgumentParser(description="Backup dan pemulihan Garda Inflasi (docs/BACKUP.md)")
    p.add_argument("--akar", type=Path, default=SCRIPT_DIR.parent.parent, help="folder berisi .env")
    sub = p.add_subparsers(dest="cmd", required=True)
    for nama, fungsi in (
        ("jalankan", cmd_jalankan), ("daftar", cmd_daftar), ("status", cmd_status), ("cek", cmd_cek),
        ("verifikasi", cmd_verifikasi), ("pulihkan", cmd_pulihkan), ("kembalikan", cmd_kembalikan),
    ):
        s = sub.add_parser(nama)
        s.set_defaults(fungsi=fungsi)
        if nama in ("verifikasi", "pulihkan"):
            s.add_argument("--id", help="bawaan: backup sah terbaru")
        if nama in ("pulihkan", "kembalikan"):
            s.add_argument("--ya", metavar="NAMA_DB", help="lewati pertanyaan dengan menyebut nama database")
        if nama == "pulihkan":
            s.add_argument("--tanpa-backup-awal", action="store_true", help="untuk database korup yang tidak bisa di-dump")
    a = p.parse_args()
    os.umask(0o077)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    k = None
    try:
        k = Konfig(a.akar.resolve())
        return a.fungsi(k, a) or 0
    except Gagal as e:
        log("ERROR", str(e))
        if k and a.cmd in ("jalankan", "cek"):
            beri_tahu(k, f"Backup GAGAL ({a.cmd})", str(e))
        return 1
    except KeyboardInterrupt:
        log("ERROR", "Dihentikan.")
        return 130


if __name__ == "__main__":
    sys.exit(main())
