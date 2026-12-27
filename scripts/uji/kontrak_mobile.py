#!/usr/bin/env python3
"""Bandingkan openapi/mobile.json dengan kontrak yang sudah dirilis (openapi/mobile-rilis.json).

  scripts/uji/kontrak_mobile.py            gagal bila aplikasi yang sudah terpasang bisa rusak
  scripts/uji/kontrak_mobile.py rilis      catat kontrak sekarang sebagai yang dirilis (setelah rilis ke pengguna)
  scripts/uji/kontrak_mobile.py uji        tes pemeriksanya sendiri

Yang terdeteksi: rute, status, parameter, atau field yang hilang; tipe, format, atau nilai tetap yang berubah; field balasan
yang menjadi boleh kosong; field kiriman yang menjadi wajib; izin yang berubah; kode galat yang hilang. Arti field yang
berubah tanpa mengubah tipenya tidak terdeteksi: beri field itu nama baru.
"""
import copy
import json
import pathlib
import sys

AKAR = pathlib.Path(__file__).resolve().parents[2] / "openapi"
BARU, RILIS = AKAR / "mobile.json", AKAR / "mobile-rilis.json"
METODE = ("get", "post", "patch", "put", "delete")


def buka(doc, skema):
    while isinstance(skema, dict) and "$ref" in skema:
        skema = doc["components"]["schemas"][skema["$ref"].rsplit("/", 1)[1]]
    return skema or {}


def tipe(skema):
    t = skema.get("type")
    return set(t) if isinstance(t, list) else {t} if t else set()


def cabang(doc, skema):
    """Isi skema, dengan `null` di oneOf/anyOf dibaca sebagai boleh kosong."""
    skema = buka(doc, skema)
    pilihan = skema.get("oneOf") or skema.get("anyOf")
    if not pilihan:
        return skema, "null" in tipe(skema)
    isi = [buka(doc, p) for p in pilihan]
    bukan_null = [p for p in isi if tipe(p) != {"null"}]
    return (bukan_null[0] if len(bukan_null) == 1 else {"oneOf": bukan_null}), len(bukan_null) < len(isi)


def banding(lama, baru, a, b, di, balasan, salah, dilihat=frozenset()):
    kunci = (json.dumps(a, sort_keys=True), json.dumps(b, sort_keys=True))
    if kunci in dilihat:
        return
    dilihat |= {kunci}
    (a, null_a), (b, null_b) = cabang(lama, a), cabang(baru, b)
    if "allOf" in a or "oneOf" in a:
        gabung = "allOf" if "allOf" in a else "oneOf"
        bagian_b = b.get(gabung, [])
        if len(bagian_b) < len(a[gabung]):
            salah.append(f"{di}: bentuknya berubah")
        for x, y in zip(a[gabung], bagian_b):
            banding(lama, baru, x, y, di, balasan, salah, dilihat)
    if tipe(a) - {"null"} != tipe(b) - {"null"}:
        salah.append(f"{di}: tipe {sorted(tipe(a))} menjadi {sorted(tipe(b))}")
        return
    if a.get("format") != b.get("format"):
        salah.append(f"{di}: format {a.get('format')} menjadi {b.get('format')}")
    if balasan and null_b and not null_a:
        salah.append(f"{di}: sekarang bisa null")
    if not balasan and null_a and not null_b:
        salah.append(f"{di}: null tidak lagi diterima")
    hilang = set(a.get("enum", [])) - set(b.get("enum", []))
    if "enum" in a and hilang or not balasan and "enum" in b and "enum" not in a:
        salah.append(f"{di}: nilai {sorted(map(str, hilang))} tidak ada lagi")
    wajib_a, wajib_b = set(a.get("required", [])), set(b.get("required", []))
    for nama, isi in a.get("properties", {}).items():
        if nama not in b.get("properties", {}):
            salah.append(f"{di}.{nama}: hilang")
            continue
        banding(lama, baru, isi, b["properties"][nama], f"{di}.{nama}", balasan, salah, dilihat)
        if balasan and nama in wajib_a - wajib_b:
            salah.append(f"{di}.{nama}: tidak lagi selalu ada")
    if not balasan:
        salah += [f"{di}.{n}: sekarang wajib" for n in sorted(wajib_b - wajib_a)]
    if "items" in a:
        banding(lama, baru, a["items"], b.get("items", {}), f"{di}[]", balasan, salah, dilihat)


def skema_isi(wadah):
    return {jenis: isi.get("schema", {}) for jenis, isi in (wadah or {}).get("content", {}).items()}


def periksa(lama, baru):
    salah = []
    for path, item in lama["paths"].items():
        for metode in METODE:
            a = item.get(metode)
            if not a:
                continue
            di = f"{metode.upper()} {path}"
            b = baru["paths"].get(path, {}).get(metode)
            if not b:
                salah.append(f"{di}: rute hilang")
                continue
            if a.get("x-izin") != b.get("x-izin") or a.get("security") != b.get("security"):
                salah.append(f"{di}: izin berubah")
            par_a = {(p["in"], p["name"]): p for p in a.get("parameters", [])}
            par_b = {(p["in"], p["name"]): p for p in b.get("parameters", [])}
            for k, p in par_a.items():
                if k not in par_b:
                    salah.append(f"{di}: parameter {k[1]} hilang")
                else:
                    banding(lama, baru, p.get("schema", {}), par_b[k].get("schema", {}), f"{di} ?{k[1]}", False, salah)
            for k, p in par_b.items():
                if p.get("required") and not par_a.get(k, {}).get("required"):
                    salah.append(f"{di}: parameter {k[1]} sekarang wajib")
            kirim_a, kirim_b = skema_isi(a.get("requestBody")), skema_isi(b.get("requestBody"))
            if not kirim_a and (b.get("requestBody") or {}).get("required"):
                salah.append(f"{di}: isi kiriman sekarang wajib")
            for jenis, skema in kirim_a.items():
                if jenis not in kirim_b:
                    salah.append(f"{di}: kiriman {jenis} tidak lagi diterima")
                else:
                    banding(lama, baru, skema, kirim_b[jenis], f"{di} kiriman", False, salah)
            for status, resp in a["responses"].items():
                if status not in b["responses"]:
                    salah.append(f"{di}: balasan {status} hilang")
                    continue
                isi_b = skema_isi(b["responses"][status])
                for jenis, skema in skema_isi(resp).items():
                    if jenis not in isi_b:
                        salah.append(f"{di} {status}: isi {jenis} hilang")
                    else:
                        banding(lama, baru, skema, isi_b[jenis], f"{di} {status}", True, salah)
    kode = lambda d: {k["code"] for k in d["components"].get("x-kode-galat", [])}
    return salah + [f"kode galat {k} hilang" for k in sorted(kode(lama) - kode(baru))]


def uji():
    asal = json.loads(BARU.read_text())
    assert periksa(asal, asal) == []

    def ubah(fungsi):
        doc = copy.deepcopy(asal)
        fungsi(doc)
        return doc

    skema = lambda d, nama: d["components"]["schemas"][nama]
    # Balasan memuat salinan isi DTO-nya, bukan rujukan ke sana.
    kinerja = lambda d: skema(d, "Data_KinerjaDto")["properties"]["data"]["properties"]
    merusak = {
        "rute": lambda d: d["paths"].pop("/v1/lapangan/kinerja"),
        "field balasan": lambda d: kinerja(d).pop("entri_terkirim"),
        "tipe balasan": lambda d: kinerja(d)["entri_terkirim"].update(type="string"),
        "balasan null": lambda d: kinerja(d)["periode"].update(type=["string", "null"]),
        "wajib di kiriman": lambda d: skema(d, "KirimHargaReq")["required"].append("ada_foto"),
        "field kiriman": lambda d: skema(d, "KirimHargaReq")["properties"].pop("tugas_id"),
        "nilai tetap": lambda d: skema(d, "TipeDto")["enum"].remove("PRODUSEN"),
        "status": lambda d: d["paths"]["/v1/lapangan/harga"]["post"]["responses"].pop("409"),
        "kode": lambda d: d["components"]["x-kode-galat"].pop(),
    }
    for nama, fungsi in merusak.items():
        assert periksa(asal, ubah(fungsi)), f"{nama}: perubahan yang merusak tidak ditemukan"

    def aman(d):
        kinerja(d)["baru"] = {"type": "string"}
        skema(d, "KirimHargaReq")["properties"]["baru"] = {"type": ["string", "null"]}
        d["paths"]["/v1/baru"] = {"get": {"responses": {}}}

    assert periksa(asal, ubah(aman)) == []
    print(f"pemeriksa kontrak: {len(merusak)} perubahan merusak ditemukan, penambahan dibiarkan")


def main():
    perintah = sys.argv[1] if len(sys.argv) > 1 else "periksa"
    if perintah == "uji":
        return uji()
    if perintah == "rilis":
        RILIS.write_text(BARU.read_text())
        return print(f"{RILIS.name} diperbarui; commit bersama tag rilis")
    if not RILIS.exists():
        return print("belum ada kontrak yang dirilis; tidak ada pembanding")
    salah = periksa(json.loads(RILIS.read_text()), json.loads(BARU.read_text()))
    if salah:
        sys.exit("Kontrak mobile rusak untuk aplikasi yang sudah terpasang:\n- " + "\n- ".join(sorted(set(salah))))
    print("kontrak mobile cocok dengan yang dirilis")


if __name__ == "__main__":
    main()
