#!/usr/bin/env python3
"""Uji alur petugas terhadap citra api-mobile yang akan dirilis (tasks-mobile/15): hari kerja, sinyal putus, aplikasi
dimatikan, konflik, jam HP salah, keamanan tiap rute, layanan mati, isi log, dan kembali ke citra lama.

  IMAGE_TAG=<tag> scripts/uji/alur_mobile.py
  IMAGE_TAG=<tag> CITRA_API_LAMA=garda-api:<tag> CITRA_MOBILE_LAMA=garda-api-mobile:<tag> scripts/uji/alur_mobile.py

Butuh Docker, citra garda-api-mobile, garda-api, dan garda-worker, serta templat uji (scripts/uji/rust.sh siapkan).
"""
import json
import os
import re
import sys
import time
import uuid
from datetime import datetime, timedelta, timezone

import mobile_lingkungan as L
from mobile_lingkungan import harap, masuk, minta, sql

PASAR = {"id": "PSR-1171-01"}
KOMODITAS = ["BRS-MED", "BRS-PRM", "BWM", "BWP", "CBM-KRT", "CBR-RWT", "DAG-AYM", "DAG-SPI", "GLA", "IKN-TGK"]
WEB = {"port": L.PORT["api"]}
RAHASIA_LOG = set()


def sama(nilai, harapan, apa=""):
    if nilai != harapan:
        raise AssertionError(f"{apa}: diharapkan {harapan!r}, didapat {nilai!r}")


def harga(komoditas, nilai, menit=5, **isi):
    saat = datetime.now(timezone.utc) - timedelta(minutes=menit)
    return {"local_id": str(uuid.uuid4()), "pasar_id": PASAR["id"], "komoditas_id": komoditas, "tipe": "ECERAN",
            "harga": nilai, "dicatat_pada": saat.isoformat(), "lat": PASAR["lat"], "lng": PASAR["lng"], "akurasi_m": 12.5,
            "sumber_lokasi": "gps", "ada_foto": True} | isi


def kirim(token, isi, **opsi):
    return minta("POST", "/v1/lapangan/harga", token, isi, {"Idempotency-Key": isi["local_id"]}, **opsi)


def unggah(token, entri, local_id, foto, **opsi):
    isi, header = L.formulir(foto)
    return minta("POST", f"/v1/lapangan/harga/{entri}/foto", token, isi, header | {"Idempotency-Key": f"{local_id}:foto"}, **opsi)


def petugas(nama, setuju=True):
    uid, email = L.akun(nama)
    if setuju:
        sql(f"INSERT INTO persetujuan_kode_etik (user_id, versi) SELECT '{uid}', versi FROM kode_etik WHERE aktif")
    d = masuk(email)
    RAHASIA_LOG.update((email, d["access_token"], d["refresh_token"]))
    return {"id": uid, "email": email, "token": d["access_token"], "refresh": d["refresh_token"]}


def jumlah(uid):
    return int(sql(f"SELECT COUNT(*) FROM entri_harga WHERE petugas_id = '{uid}'"))


def hari_kerja():
    p = petugas("hari", setuju=False)
    # Verifikasi 2 langkah: dipasang, lalu dipakai masuk lagi.
    rahasia = harap(minta("POST", "/v1/auth/mfa/setup", p["token"]), 200).data["secret"]
    cadangan = harap(minta("POST", "/v1/auth/mfa/verify", p["token"], {"code": L.totp(rahasia)}), 200).data["backup_codes"]
    harap(minta("POST", "/v1/auth/logout", p["token"], {"refresh_token": p["refresh"]}), 204)
    harap(minta("GET", "/v1/auth/me", p["token"]), 401)
    d = masuk(p["email"])
    sama(d.get("access_token"), None, "token sebelum langkah kedua")
    salah = "000000" if L.totp(rahasia) != "000000" else "111111"
    harap(minta("POST", "/v1/auth/mfa/validate", isi={"mfa_token": d["mfa_token"], "code": salah}), 401, "MFA_KODE_SALAH")
    d = harap(minta("POST", "/v1/auth/mfa/validate", isi={"mfa_token": d["mfa_token"], "backup_code": cadangan[0]}), 200).data
    token = d["access_token"]
    RAHASIA_LOG.update((token, d["refresh_token"], rahasia, cadangan[0]))

    # Acuan, kode etik, dan tugas diambil saat ada sinyal.
    acuan = harap(minta("GET", "/v1/lapangan/acuan", token), 200)
    harap(minta("GET", "/v1/lapangan/acuan", token, header={"If-None-Match": acuan.header["ETag"]}), 304)
    versi = harap(minta("GET", "/v1/lapangan/kode-etik", token), 200).data["versi"]
    harap(kirim(token, harga(KOMODITAS[0], 13500)), 422, "KODE_ETIK_BELUM")
    harap(minta("POST", "/v1/lapangan/kode-etik/setuju", token, {"versi": versi}, {"Idempotency-Key": str(uuid.uuid4())}), 200)
    sql(f"""INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target, dibuat_pada)
            VALUES ('Harga pagi', '{PASAR['id']}', '{p['id']}', ARRAY['{"','".join(KOMODITAS)}'], 'KONSUMEN',
                    NOW() + INTERVAL '6 hours', 10, NOW() - INTERVAL '1 day')""")
    tugas = harap(minta("GET", "/v1/lapangan/tugas/saya", token), 200).data
    sama([(t["jumlah_selesai"], t["target"]) for t in tugas], [(0, 10)], "tugas")
    perangkat = {"token": f"token-hp-{uuid.uuid4()}", "platform": "android", "device_id": L.HP}
    push = minta("POST", "/v1/devices/push-token", token, perangkat)
    harap(push, 201)

    # Sepuluh harga dicatat tanpa sinyal, lalu disinkronkan bersama fotonya.
    antrean = [harga(k, 20000 + 500 * n, menit=60 - n, tugas_id=tugas[0]["id"]) for n, k in enumerate(KOMODITAS)]
    hasil = harap(minta("POST", "/v1/lapangan/sync/batch", token, {"items": antrean}), 207).data["hasil"]
    sama([(h["local_id"], h["status_http"]) for h in hasil], [(a["local_id"], 201) for a in antrean], "hasil sinkron")
    for n, h in enumerate(hasil):
        harap(unggah(token, h["harga_id"], h["local_id"], L.png(warna=n)), 201)
    entri = [h["harga_id"] for h in hasil]
    harap(minta("GET", f"/v1/lapangan/harga/{entri[0]}/foto?ukuran=thumb", token), 200)
    detail = harap(minta("GET", f"/v1/lapangan/tugas/{tugas[0]['id']}", token), 200)
    assert detail.data, "rincian tugas"
    selesai = harap(minta("POST", "/v1/lapangan/tugas/bulk", token, {"tugas_ids": [tugas[0]["id"]], "status": "SELESAI"}), 200)
    sama(selesai.data["diperbarui"], [tugas[0]["id"]], "tugas selesai")

    # Validator di web memvalidasi delapan dan menolak dua.
    _, email = L.akun("validator", "OPS_KOORDINATOR")
    web = masuk(email, **WEB)["access_token"]
    harap(minta("POST", "/v1/harga/bulk", web, {"action": "validasi", "ids": entri[:8]}, **WEB), 200)
    harap(minta("POST", "/v1/harga/bulk", web, {"action": "tolak", "ids": entri[8:], "alasan": "Foto tidak menunjukkan harga"},
                **WEB), 200)

    # Petugas melihat keputusannya, dan satu notifikasi dibuat untuk dua penolakan itu.
    saya = harap(minta("GET", "/v1/harga/saya?limit=20", token), 200).data
    status = {e["id"]: (e["status"], e["alasan_penolakan"]) for e in saya}
    sama(status, {i: ("DIVALIDASI", None) for i in entri[:8]} | {i: ("DITOLAK", "Foto tidak menunjukkan harga") for i in entri[8:]},
         "status di HP")
    for bagian in ("", "/riwayat", "/versi", "/lineage"):
        harap(minta("GET", f"/v1/harga/{entri[9]}{bagian}", token), 200)
    k = harap(minta("GET", "/v1/lapangan/kinerja", token), 200).data
    sama((k["entri_terkirim"], k["persen_lolos_validasi"]), (10, 80), "kinerja")
    antre = lambda: sql(f"""SELECT n.status FROM notifikasi_perangkat n JOIN perangkat_push h ON h.id = n.perangkat_push_id
                            WHERE h.pengguna_id = '{p['id']}' AND n.jenis = 'HARGA_DITOLAK'""")
    # Tanpa kunci FCM notifikasi hanya dicatat; antara pukul 21 dan 06 WIB ia menunggu pagi.
    malam = not 6 <= datetime.now(timezone(timedelta(hours=7))).hour < 21
    L.tunggu(lambda: antre() == ("MENUNGGU" if malam else "DICATAT"), "satu notifikasi penolakan", 30)
    return f"10 harga, 10 foto, 8 divalidasi, 2 ditolak, 1 notifikasi {antre()}"


def sinyal_putus():
    p, putus = petugas("putus"), L.Putus()
    lewat = {"port": putus.server_address[1]}
    lokasi = lambda uid: int(sql(f"SELECT COUNT(*) FROM lampiran_entri l JOIN entri_harga e ON e.id = l.entri_id "
                                 f"WHERE e.petugas_id = '{uid}'"))

    def putuskan(kirimkan):
        try:
            jawab = kirimkan()
        except L.Terputus:
            return
        raise AssertionError(f"seharusnya terputus: {jawab}")

    for n, cara in enumerate(("sebelum", "tengah", "sesudah")):
        putus.cara, sudah = cara, cara == "sesudah"
        awal, awal_foto = jumlah(p["id"]), lokasi(p["id"])
        satu = harga(KOMODITAS[n], 30000 + n)
        putuskan(lambda: kirim(p["token"], satu, **lewat))
        sama(jumlah(p["id"]) - awal, int(sudah), f"harga, putus {cara}")
        ulang = harap(kirim(p["token"], satu), 200 if sudah else 201)

        antre = [harga(k, 31000 + n, menit=9) for k in KOMODITAS[3 + 2 * n:5 + 2 * n]]
        putuskan(lambda: minta("POST", "/v1/lapangan/sync/batch", p["token"], {"items": antre}, **lewat))
        sama(jumlah(p["id"]) - awal, 1 + 2 * sudah, f"batch, putus {cara}")
        hasil = harap(minta("POST", "/v1/lapangan/sync/batch", p["token"], {"items": antre}), 207).data["hasil"]
        sama([h["duplikat"] for h in hasil], [sudah] * 2, f"batch diulang, putus {cara}")
        sama(jumlah(p["id"]) - awal, 3, f"jumlah entri, putus {cara}")

        foto = L.png(warna=50 + n)
        putuskan(lambda: unggah(p["token"], ulang.data["id"], satu["local_id"], foto, **lewat))
        harap(unggah(p["token"], ulang.data["id"], satu["local_id"], foto), 200 if sudah else 201)
        sama(lokasi(p["id"]) - awal_foto, 1, f"foto, putus {cara}")

        putuskan(lambda: minta("POST", "/v1/auth/refresh", isi={"refresh_token": p["refresh"]}, **lewat))
        baru = harap(minta("POST", "/v1/auth/refresh", isi={"refresh_token": p["refresh"]}), 200).data
        p |= {"token": baru["access_token"], "refresh": baru.get("refresh_token") or p["refresh"]}
        RAHASIA_LOG.update((p["token"], p["refresh"]))
        harap(minta("GET", "/v1/auth/me", p["token"]), 200)
    # Setelah masa tenggang 10 detik petugas masih masuk dengan token yang dipegangnya.
    time.sleep(11)
    harap(minta("POST", "/v1/auth/refresh", isi={"refresh_token": p["refresh"]}), 200)
    return "3 titik putus x harga, batch, foto, refresh: 9 entri dan 3 foto, tidak ada yang hilang atau ganda"


def aplikasi_dimatikan():
    p, putus = petugas("mati"), L.Putus()
    antre = [harga(k, 40000, menit=20) for k in KOMODITAS]
    # Lima item pertama sampai, jawabannya tidak; aplikasi lalu dimatikan sebelum sisanya terkirim.
    putus.cara = "sesudah"
    try:
        minta("POST", "/v1/lapangan/sync/batch", p["token"], {"items": antre[:5]}, port=putus.server_address[1])
        raise AssertionError("seharusnya terputus")
    except L.Terputus:
        pass
    ids = [a["local_id"] for a in antre]
    cek = harap(minta("POST", "/v1/lapangan/sync/cek", p["token"], {"local_ids": ids}), 200).data
    sama((sorted(d["local_id"] for d in cek["diterima"]), sorted(cek["belum"])), (sorted(ids[:5]), sorted(ids[5:])), "sync/cek")
    sisa = [a for a in antre if a["local_id"] in cek["belum"]]
    hasil = harap(minta("POST", "/v1/lapangan/sync/batch", p["token"], {"items": sisa}), 207).data["hasil"]
    sama([h["status_http"] for h in hasil], [201] * 5, "sisa antrean")
    sama(jumlah(p["id"]), 10, "jumlah entri")
    return "5 dari 10 dikenali sudah diterima, 5 sisanya dikirim, tepat 10 entri"


def konflik():
    a, b, c = petugas("konflik-a"), petugas("konflik-b"), petugas("konflik-c")
    sql("INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari) VALUES ('UJI-KON', 'Uji', 'kg', 'UJI', 50000, 7)")
    harap(kirim(a["token"], harga("UJI-KON", 50000)), 201)
    bentrok = []
    for p in (b, c):
        isi = harga("UJI-KON", 90000)
        j = harap(kirim(p["token"], isi), 409, "HARGA_KONFLIK")
        bentrok.append(j.isi["error"]["details"]["harga_id"])
        sama(harap(kirim(p["token"], isi), 409, "HARGA_KONFLIK").isi["error"]["details"]["harga_id"], bentrok[-1], "kiriman ulang")
    harap(minta("POST", f"/v1/lapangan/harga/{bentrok[0]}/catatan", b["token"], {"catatan": "Sudah dicek di tiga lapak"},
                {"Idempotency-Key": str(uuid.uuid4())}), 200)
    harap(minta("PATCH", f"/v1/lapangan/harga/{bentrok[1]}", c["token"], {"harga": 51000, "alasan": "Salah ketik"},
                {"If-Match": '"99"'}), 409)
    harap(minta("PATCH", f"/v1/lapangan/harga/{bentrok[1]}", c["token"], {"harga": 51000, "alasan": "Salah ketik"},
                {"If-Match": '"1"'}), 200)
    status = sql(f"SELECT status || ':' || harga FROM entri_harga WHERE id IN ({','.join(bentrok)}) ORDER BY id").split()
    sama(status, ["DIAJUKAN:90000", "DIAJUKAN:51000"], "setelah diselesaikan")
    # Satu konflik dibiarkan terbuka untuk uji kembali ke citra lama.
    harap(kirim(a["token"], harga("UJI-KON", 95000)), 409)
    return "dua konflik selesai lewat catatan dan ubah harga; kiriman ulang memberi entri yang sama"


def jam_salah():
    p = petugas("jam")
    # Komoditas sendiri: data demo punya harga petugas lain di jam-jam tertentu kemarin, dan itu menjadi konflik.
    sql("INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari) VALUES ('UJI-JAM', 'Uji', 'kg', 'UJI', 15000, 7)")
    j = harap(kirim(p["token"], harga("UJI-JAM", 15000, menit=-24 * 60)), 422, "WAKTU_MASA_DEPAN")
    assert j.isi["error"]["message"], "pesan kosong"
    j = harap(kirim(p["token"], harga("UJI-JAM", 15000, menit=24 * 60)), 201)
    beda = float(sql(f"SELECT EXTRACT(EPOCH FROM dibuat_pada - dicatat_pada) / 3600 FROM entri_harga WHERE id = {j.data['id']}"))
    assert 23.9 < beda < 24.1, f"beda waktu {beda} jam"
    return f"maju 1 hari ditolak, mundur 1 hari diterima dengan beda {beda:.1f} jam"


def akun_dan_perangkat():
    """Rute akun yang belum tersentuh alur lain."""
    p = petugas("akun")
    t = p["token"]
    harap(minta("GET", "/v1/app/version"), 200)
    ios = harap(minta("GET", "/v1/app/version?platform=ios"), 200).data
    sama((ios["min_version"], ios["store_url"], ios["force_update"]), ("1.0.0", None, False), "versi tanpa tautan toko")
    harap(minta("GET", "/v1/auth/sso/status"), 200)
    harap(minta("POST", "/v1/auth/sso/google/mobile/mulai"), 200)
    harap(minta("PATCH", "/v1/auth/me", t, {"nama": "Nama Baru"}), 200)
    sama(harap(minta("GET", "/v1/auth/me", t), 200).data["nama"], "Nama Baru", "nama")
    harap(minta("GET", "/v1/auth/me/riwayat-sesi", t), 200)
    harap(minta("GET", "/v1/auth/me/aktivitas", t), 200)
    lain, ketiga = masuk(p["email"]), masuk(p["email"])
    sesi = harap(minta("GET", "/v1/auth/sessions", lain["access_token"]), 200).data
    sama(len(sesi), 3, "perangkat")
    asing = petugas("asing")
    harap(minta("DELETE", f"/v1/auth/sessions/{sesi[0]['id']}", asing["token"]), 404)
    ini = [s["id"] for s in harap(minta("GET", "/v1/auth/sessions", ketiga["access_token"]), 200).data if s["saat_ini"]]
    harap(minta("DELETE", f"/v1/auth/sessions/{ini[0]}", t), 204)
    harap(minta("GET", "/v1/auth/me", ketiga["access_token"]), 401)
    harap(minta("POST", "/v1/auth/sessions/revoke-others", t), 200)
    harap(minta("GET", "/v1/auth/me", lain["access_token"]), 401)
    push = harap(minta("POST", "/v1/devices/push-token", t, {"token": f"hp-{uuid.uuid4()}", "platform": "android",
                                                            "device_id": L.HP}), 201).data["id"]
    harap(minta("DELETE", f"/v1/devices/push-token/{push}", asing["token"]), 404)
    harap(minta("DELETE", f"/v1/devices/push-token/{push}", t), 204)
    rahasia = harap(minta("POST", "/v1/auth/mfa/setup", t), 200).data["secret"]
    harap(minta("POST", "/v1/auth/mfa/verify", t, {"code": L.totp(rahasia)}), 200)
    harap(minta("POST", "/v1/auth/mfa/backup-codes", t, {"password": L.SANDI_DEMO}), 200)
    harap(minta("POST", "/v1/auth/mfa/disable", t, {"password": "salah-sekali"}), 422, "PASSWORD_SALAH")
    harap(minta("POST", "/v1/auth/mfa/disable", t, {"password": L.SANDI_DEMO}), 204)
    baru = "Sandi-Baru#2027"
    harap(minta("POST", "/v1/auth/change-password", t, {"password_lama": L.SANDI_DEMO, "password_baru": baru}), 200)
    harap(minta("POST", "/v1/auth/login", isi={"email": p["email"], "password": L.SANDI_DEMO}), 401, "KREDENSIAL_SALAH")
    harap(minta("POST", "/v1/auth/forgot-password", isi={"email": p["email"]}), 202)
    tautan, undangan = f"reset-{uuid.uuid4()}", f"undangan-{uuid.uuid4()}"
    sql(f"""INSERT INTO password_reset_tokens (user_id, token_hash, expires_at)
            VALUES ('{p['id']}', encode(sha256('{tautan}'), 'hex'), NOW() + INTERVAL '1 hour')""")
    harap(minta("POST", "/v1/auth/reset-password", isi={"token": tautan, "password": L.SANDI_DEMO}), 204)
    harap(minta("POST", "/v1/auth/reset-password", isi={"token": tautan, "password": baru}), 422, "TAUTAN_TIDAK_BERLAKU")
    diundang, email = L.akun("undangan")
    sql(f"""UPDATE pengguna SET status = 'NONAKTIF', password_hash = NULL WHERE id = '{diundang}';
            INSERT INTO undangan_pengguna (user_id, token_hash, email, expires_at)
            VALUES ('{diundang}', encode(sha256('{undangan}'), 'hex'), '{email}', NOW() + INTERVAL '1 hour')""")
    d = harap(minta("POST", "/v1/auth/aktivasi", isi={"kode_undangan": undangan, "password": baru}), 200).data
    RAHASIA_LOG.update((baru, tautan, undangan, email, d["refresh_token"], L.SANDI_DEMO))
    harap(minta("POST", "/v1/auth/logout-all", d["access_token"]), 204)
    harap(minta("GET", "/v1/auth/me", d["access_token"]), 401)
    return "profil, 2FA, sandi, perangkat, push, undangan, dan reset"


def keamanan():
    p, pemilik = petugas("aman"), petugas("pemilik")
    _, email = L.akun("web")
    web = masuk(email, **WEB)["access_token"]
    entri = harap(kirim(pemilik["token"], harga("MYK", 17000)), 201).data["id"]
    tugas = sql(f"""INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target)
                    VALUES ('Orang lain', '{PASAR['id']}', '{pemilik['id']}', ARRAY['MYK'], 'KONSUMEN', NOW() + INTERVAL '1 hour', 1)
                    RETURNING id""")
    izin = ["harga.input", "tugas.lihat_sendiri"]
    lama = L.token_buatan(p["id"], izin, umur=-120)
    # Izin dibaca ulang dari basis data, jadi yang tanpa izin harus peran yang benar-benar tidak punya izin.
    sql("DELETE FROM role_permissions WHERE role_kunci = 'STRATEGIS_DJPB'")
    tanpa = masuk(L.akun("tanpa-izin", "STRATEGIS_DJPB")[1])["access_token"]
    harap(minta("GET", "/v1/harga/saya", L.token_buatan(p["id"], [*izin, "harga.validasi"])), 401, "IZIN_BERUBAH")
    harap(minta("GET", "/v1/lapangan/tugas/saya", L.token_buatan(p["id"], izin)), 200)
    terlindung = berizin = milik = 0
    for path, item in L.KONTRAK["paths"].items():
        for metode, o in item.items():
            metode, jalur = metode.upper(), path
            asing = sql(f"SELECT id FROM refresh_tokens WHERE user_id = '{pemilik['id']}' LIMIT 1") if "/sessions/" in path else \
                tugas if "/tugas/" in path else str(uuid.uuid4()) if "/devices/" in path else entri
            jalur = path.replace("{id}", asing)
            header, isi = {"Idempotency-Key": str(uuid.uuid4()), "If-Match": '"1"'}, {} if metode in ("POST", "PATCH") else None
            if path not in ("/v1/app/version", "/v1/auth/logout"):
                harap(minta(metode, jalur, p["token"], isi, header, versi="1.0.0"), 426, "VERSI_KEDALUWARSA")
            if path != "/v1/app/version":
                harap(minta(metode, jalur, p["token"], isi, header, versi="satu"), 400, "HEADER_WAJIB")
            if not o["security"]:
                continue
            terlindung += 1
            for nama, token in (("tanpa token", None), ("token web", web), ("kedaluwarsa", lama), ("asal", "a.b.c")):
                j = minta(metode, jalur, token, isi, header)
                assert (j.status, j.kode) == (401, "TOKEN_TIDAK_VALID"), f"{metode} {path} {nama}: {j}"
            if o.get("x-izin"):
                berizin += 1
                harap(minta(metode, jalur, tanpa, isi, header), 403, "TIDAK_BERIZIN")
            if "{id}" in path:
                milik += 1
                contoh = {"catatan": "Bukan milik saya"} if "catatan" in path else {"harga": 1000, "alasan": "Bukan milik saya"}
                if path.endswith("/foto") and metode == "POST":
                    j = unggah(p["token"], asing, uuid.uuid4(), L.png())
                else:
                    j = minta(metode, jalur, p["token"], contoh if isi is not None else None, header)
                harap(j, 404, "TIDAK_DITEMUKAN")
    # Kebalikannya: token HP tidak berlaku di API web.
    harap(minta("GET", "/v1/auth/me", p["token"], **WEB), 401)
    sama(sql(f"SELECT status FROM entri_harga WHERE id = {entri}"), "DIAJUKAN", "entri orang lain")
    return f"{terlindung} rute menolak 4 macam token salah, {berizin} tanpa izin, {milik} milik orang lain; versi lama ditolak"


def layanan_mati():
    p, hasil = petugas("mati-layanan"), []
    nomor = iter(range(100))
    baru = lambda: harga(KOMODITAS[next(nomor) % 10], 25000)
    ukur = lambda f: (time.time(), f(), time.time())

    L.jalankan("docker", "stop", "-t", "1", "uji-mobile-redis")
    a, _, b = ukur(lambda: harap(kirim(p["token"], baru()), 201))
    masuk(p["email"])
    tunda = sorted((lambda t: t[2] - t[0])(ukur(lambda: harap(kirim(p["token"], baru()), 201))) for _ in range(5))
    assert b - a < 1 and tunda[-1] < 0.5, f"Redis mati memperlambat API: {b - a:.2f} dtk, lalu {tunda}"
    hasil.append(f"Redis mati: harga dan masuk tetap jalan ({(b - a) * 1000:.0f} md, berikutnya paling lama {tunda[-1] * 1000:.0f} md)")
    L.jalankan("docker", "start", "uji-mobile-redis")

    berfoto = baru()
    entri = harap(kirim(p["token"], berfoto), 201).data["id"]
    L.S3Tiruan.mati = True
    a, _, b = ukur(lambda: harap(unggah(p["token"], entri, berfoto["local_id"], L.png()), 503, "LAYANAN_TIDAK_TERSEDIA"))
    harap(kirim(p["token"], baru()), 201)
    L.S3Tiruan.mati = False
    harap(unggah(p["token"], entri, berfoto["local_id"], L.png()), 201)
    hasil.append(f"penyimpanan mati: foto 503 ({b - a:.1f} dtk), harga jalan, foto diulang 201")

    isi = baru()
    L.jalankan("docker", "stop", "-t", "2", "uji-mobile-pg")
    a, _, b = ukur(lambda: harap(kirim(p["token"], isi), 503, "LAYANAN_TIDAK_TERSEDIA"))
    harap(minta("POST", "/v1/auth/refresh", isi={"refresh_token": p["refresh"]}), 503, "LAYANAN_TIDAK_TERSEDIA")
    assert not L.siap(L.PORT["api-mobile-ops"]), "readyz seharusnya gagal"
    L.jalankan("docker", "start", "uji-mobile-pg")
    c = time.time()
    L.tunggu(lambda: kirim(p["token"], isi).status in (200, 201), "api-mobile setelah basis data kembali")
    hasil.append(f"basis data mati: 503 ({b - a:.1f} dtk), pulih sendiri {time.time() - c:.1f} dtk setelah dinyalakan")
    sama(jumlah(p["id"]), 9, "jumlah entri")
    harap(minta("POST", "/v1/auth/refresh", isi={"refresh_token": p["refresh"]}), 200)
    ulang = L.jalankan("docker", "inspect", "uji-mobile-api-mobile", "--format", "{{.RestartCount}} {{.State.OOMKilled}}")
    sama(ulang, "0 false", "kontainer dimulai ulang")
    return "; ".join(hasil)


def retensi_foto():
    """Mati: tidak ada yang disentuh. Hidup: hanya foto lama dari harga yang sudah diputuskan."""
    p, entri = petugas("retensi"), {}
    for i, (nama, umur, status) in enumerate((("lama", 40, "DIVALIDASI"), ("baru", 20, "DIVALIDASI"), ("menunggu", 40, "DIAJUKAN"))):
        isi = harga(KOMODITAS[i], 21000)
        entri[nama] = harap(kirim(p["token"], isi), 201).data["id"]
        harap(unggah(p["token"], entri[nama], isi["local_id"], L.png()), 201)
        sql(f"UPDATE lampiran_entri SET dibuat_pada = NOW() - INTERVAL '{umur} days' WHERE entri_id = {entri[nama]}; "
            f"UPDATE entri_harga SET status = '{status}' WHERE id = {entri[nama]}")

    def jalan(hari):
        return L.jalankan("docker", "exec", "-e", f"FOTO_RETENSI_HARI={hari}", "uji-mobile-worker", "/usr/local/bin/worker", "run",
                          "foto_retensi")

    def ada():
        return {n: minta("GET", f"/v1/lapangan/harga/{e}/foto", p["token"]).status for n, e in entri.items()}

    objek = len(L.S3Tiruan.objek)
    luar = [k for k in L.S3Tiruan.objek if not re.fullmatch(r"/uji/lapangan/foto/[0-9a-f-]{36}(\.thumb)?\.(jpg|png|webp)", k)]
    sama(luar, [], "objek di luar lapangan/")
    mati = jalan("")
    assert '"mati"' in mati, mati
    sama((ada(), len(L.S3Tiruan.objek)), ({"lama": 200, "baru": 200, "menunggu": 200}, objek), "retensi mati")
    hidup = re.search(r'"dihapus": (\d+)', jalan(30))
    assert hidup and hidup[1] == "1", hidup
    sama(ada(), {"lama": 404, "baru": 200, "menunggu": 200}, "retensi 30 hari")
    assert len(L.S3Tiruan.objek) < objek, "objek di penyimpanan tidak berkurang"
    sama(jumlah(p["id"]), 3, "jumlah entri")
    sama(sql("SELECT COUNT(*) > 0 FROM audit_log WHERE aksi = 'FOTO_RETENSI'"), "t", "audit")
    return f"mati: 3 foto utuh; 30 hari: hanya 1 foto lama yang hilang, 3 harga tetap"


def pengingat():
    """Pengingat tenggat berangkat pada jam berapa pun, jadi jalur sampai pengirim selalu teruji."""
    p = petugas("pengingat")
    harap(minta("POST", "/v1/devices/push-token", p["token"], {"token": f"token-hp-{uuid.uuid4()}", "platform": "android",
                                                              "device_id": L.HP}), 201)
    sql(f"""INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target)
            VALUES ('Segera', '{PASAR['id']}', '{p['id']}', ARRAY['MYK'], 'KONSUMEN', NOW() + INTERVAL '20 minutes', 1)""")
    antre = lambda: sql(f"""SELECT n.status FROM notifikasi_perangkat n JOIN perangkat_push h ON h.id = n.perangkat_push_id
                            WHERE h.pengguna_id = '{p['id']}' AND n.jenis = 'TUGAS_TENGGAT'""")
    L.tunggu(lambda: antre() == "DICATAT", "pengingat tenggat", 40)
    return "pengingat dibuat worker dan sampai ke pengirim (dicatat, tanpa kunci FCM)"


def pemantauan():
    m = L.metrik(L.PORT["api-mobile-ops"], "http_requests_total")
    assert any('route="/v1/lapangan/harga"' in k and 'status="201"' in k for k in m), m
    m = L.metrik(L.PORT["api-mobile-ops"], "mobile_requests_by_version_total")
    assert {'platform="android",versi="1.4.0"', 'platform="android",versi="1.0.0"'} <= m.keys(), m
    item = L.metrik(L.PORT["api-mobile-ops"], "mobile_sync_items_total")
    jeda = L.metrik(L.PORT["api-mobile-ops"], "mobile_sync_delay_seconds_count")
    push = L.metrik(L.PORT["worker-ops"], "push_notifications_total")
    assert item and jeda and push['hasil="dicatat"'] >= 1, (item, jeda, push)
    log = L.jalankan("docker", "logs", "uji-mobile-api-mobile") + "\n" + L.jalankan("docker", "logs", "uji-mobile-worker")
    for rahasia in RAHASIA_LOG:
        assert rahasia not in log, "isi rahasia ada di log"
    for pola, apa in ((r"eyJ[\w-]{10}", "token"), (r"[\w.-]+@uji\.local", "email"),
                      (re.escape(str(PASAR["lat"])) + "|" + re.escape(str(PASAR["lng"])), "koordinat"),
                      (r'"?harga"?[=:] ?\d{4}', "harga"), (r"token-hp-|\bhp-[0-9a-f]{8}", "token push")):
        assert not (ada := re.search(pola, log)), f"{apa} ada di log: {log[max(0, ada.start() - 200):ada.end() + 50]}"
    baris = [json.loads(b)["span"] for b in log.splitlines() if '"permintaan selesai"' in b]
    lengkap = [s for s in baris if {"request_id", "pengguna", "versi_app", "platform", "rute"} <= s.keys()]
    assert baris and lengkap, "log tanpa request_id, pengguna, atau versi"
    return f"push {push}; {len(baris)} baris log permintaan, {len(lengkap)} dengan pengguna, tanpa data rahasia"


def cakupan():
    """L3: tiap rute pernah berhasil, dan tiap rute terlindung pernah menolak."""
    # Balasan berhasilnya butuh id_token yang ditandatangani Google; diuji di apps/api-mobile/tests/masuk_pg.rs.
    lewat = {("POST", "/v1/auth/sso/google/mobile")}
    kurang = []
    for path, item in L.KONTRAK["paths"].items():
        for metode, o in item.items():
            status = L.TERLIHAT.get((metode.upper(), path), set())
            if (metode.upper(), path) not in lewat and not any(200 <= s < 300 for s in status):
                kurang.append(f"{metode.upper()} {path}: tidak pernah berhasil {status}")
            if o["security"] and not (401 in status and (status & {403, 404} or not (o.get("x-izin") or "{id}" in path))):
                kurang.append(f"{metode.upper()} {path}: penolakan belum lengkap {status}")
            asing = {str(s) for s in status} - o["responses"].keys() - {"304"}
            if asing:
                kurang.append(f"{metode.upper()} {path}: status {asing} tidak ada di kontrak")
    assert not kurang, "\n".join(kurang)
    return f"{len(L.POLA)} endpoint; 1 (masuk Google) berhasilnya hanya diuji di Rust"


def citra_lama():
    """L5: entri KONFLIK dan migrasi baru sudah ada, lalu layanan kembali ke citra sebelumnya."""
    api, mobile = os.environ.get("CITRA_API_LAMA"), os.environ.get("CITRA_MOBILE_LAMA")
    if not (api or mobile):
        return "DILEWATI: CITRA_API_LAMA dan CITRA_MOBILE_LAMA tidak diisi"
    konflik = sql("SELECT id FROM entri_harga WHERE status = 'KONFLIK' LIMIT 1")
    assert konflik, "tidak ada entri KONFLIK untuk dibaca"
    hasil = []
    # Data yang hanya bisa ditulis citra baru: tugas dari koordinator, foto yang sudah dihapus retensi, kiriman ber-online_at.
    lapangan = petugas("sebelum-rollback")
    _, email = L.akun("koordinator-baru", "MANAJER_PROGRAM")
    koordinator = masuk(email, **WEB)["access_token"]
    tenggat = (datetime.now(timezone.utc) + timedelta(days=2)).isoformat()
    tugas = harap(minta("POST", "/v1/lapangan/tugas", koordinator, {
        "judul": "Sebelum rollback", "pasar_id": PASAR["id"], "petugas_ids": [lapangan["id"]], "komoditas": [KOMODITAS[0]],
        "tipe": "KONSUMEN", "tenggat": tenggat}, **WEB), 201).data["dibuat"][0]["id"]
    kiriman = {"items": [harga(KOMODITAS[1], 21000)], "online_at": datetime.now(timezone.utc).isoformat()}
    harap(minta("POST", "/v1/lapangan/sync/batch", lapangan["token"], kiriman), 207)
    tanpa_foto = sql("SELECT entri_id FROM (SELECT e.id AS entri_id FROM entri_harga e JOIN pengguna p ON p.id = e.petugas_id WHERE "
                     "p.email LIKE '%retensi%' AND NOT EXISTS (SELECT 1 FROM lampiran_entri l WHERE l.entri_id = e.id)) x LIMIT 1")
    assert tanpa_foto, "tidak ada entri yang fotonya dihapus retensi"
    if api:
        L.layanan("api", api)
        L.tunggu(lambda: minta("GET", "/v1/auth/sso/status", **WEB).status == 200, "api lama")
        _, email = L.akun("web-lama", "OPS_KOORDINATOR")
        web = masuk(email, **WEB)["access_token"]
        for path in ("/v1/harga?limit=50", "/v1/harga?status=KONFLIK", "/v1/harga/ringkasan", f"/v1/harga/{konflik}",
                     f"/v1/harga/{konflik}/versi", f"/v1/harga/{tanpa_foto}"):
            j = minta("GET", path, web, **WEB)
            assert j.status < 500, f"api lama {path}: {j}"
            hasil.append(f"{path.split('?')[0].replace(konflik, '{id}').replace(tanpa_foto, '{tanpa foto}')} {j.status}")
        manajer = masuk(email, **WEB)["access_token"]
        t = harap(minta("GET", f"/v1/lapangan/tugas/{tugas}", manajer, **WEB), 200).data
        sama((t["judul"], t["status"]), ("Sebelum rollback", "BELUM"), "tugas dibaca api lama")
        hasil.append("tugas baru terbaca")
    if mobile:
        L.layanan("api-mobile", mobile)
        L.tunggu(lambda: L.siap(L.PORT["api-mobile-ops"]), "api-mobile lama")
        # Yang diperiksa hanya bahwa citra itu hidup dan membaca data baru; kontraknya boleh lebih tua.
        token = petugas("lama")["token"]
        kiriman = {"items": [harga(KOMODITAS[2], 21000)], "online_at": datetime.now(timezone.utc).isoformat()}
        j = minta("POST", "/v1/lapangan/sync/batch", lapangan["token"], kiriman)
        assert j.status in (207, 404), f"api-mobile lama menolak online_at: {j}"
        hasil.append(f"mobile sync ber-online_at {j.status}")
        for path in ("/v1/auth/me", "/v1/auth/sessions", "/v1/lapangan/tugas/saya"):
            j = minta("GET", path, token if path != "/v1/lapangan/tugas/saya" else lapangan["token"])
            assert j.status < 500, f"api-mobile lama {path}: {j}"
            hasil.append(f"mobile {path} {j.status}")
    L.layanan("api")
    L.layanan("api-mobile")
    L.tunggu(lambda: L.siap(L.PORT["api-mobile-ops"]), "api-mobile baru")
    return "; ".join(hasil) + "; citra baru dipasang lagi"


BAGIAN = [hari_kerja, sinyal_putus, aplikasi_dimatikan, konflik, jam_salah, akun_dan_perangkat, keamanan, layanan_mati,
          retensi_foto, pengingat, pemantauan, cakupan, citra_lama]


def main():
    mulai, gagal = time.time(), 0
    try:
        L.pasang("api-mobile", "api", "worker")
        lat, lng = sql(f"SELECT lat, lng FROM pasar WHERE kode = '{PASAR['id']}'").split("|")
        PASAR.update(lat=float(lat), lng=float(lng))
        print(f"lingkungan siap ({time.time() - mulai:.0f} dtk)", flush=True)
        for f in BAGIAN:
            # Tiap bagian memakai pasar yang sama; harga bagian sebelumnya bukan pembandingnya.
            sql("UPDATE entri_harga SET dicatat_pada = dicatat_pada - INTERVAL '2 days' WHERE status <> 'KONFLIK' "
                "AND dicatat_pada > NOW() - INTERVAL '1 day'")
            a = time.time()
            try:
                hasil = f()
                print(f"LULUS {f.__name__} ({time.time() - a:.0f} dtk): {hasil}", flush=True)
            except Exception as e:  # noqa: BLE001 - bagian lain tetap berjalan
                gagal += 1
                print(f"GAGAL {f.__name__}: {type(e).__name__}: {str(e)[:1500]}", flush=True)
        if gagal and os.environ.get("SIMPAN_LOG"):
            with open(os.environ["SIMPAN_LOG"], "w") as t:
                t.write(L.jalankan("docker", "logs", "uji-mobile-api-mobile") + "\n" + L.jalankan("docker", "logs", "uji-mobile-worker"))
    finally:
        if not os.environ.get("BIARKAN"):
            L.hapus()
    sys.exit(1 if gagal else 0)


if __name__ == "__main__":
    main()
