#![allow(clippy::unwrap_used, deprecated)]
//! `/v1/lapangan/harga/{id}/foto`: acceptance criteria P1 to P9 of task 06. Needs `TEST_DATABASE_URL`; skipped without
//! it.

#[path = "bantu/lapangan.rs"]
#[allow(dead_code)]
mod bantu;

use std::io::Cursor;
use std::path::PathBuf;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request};
use bantu::*;
use image::{ImageFormat, Rgb, RgbImage};
use postgres_primary::sesi_ops::Klien;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const MB: usize = 1024 * 1024;

fn foto(format: ImageFormat, warna: u8) -> Vec<u8> {
    let gambar = RgbImage::from_fn(640, 480, |x, _| Rgb([(x % 256) as u8, warna, 9]));
    let mut isi = Cursor::new(Vec::new());
    gambar.write_to(&mut isi, format).unwrap();
    isi.into_inner()
}

fn formulir(field: &[(&str, &[u8])]) -> Vec<u8> {
    let mut isi = Vec::new();
    for (nama, data) in field {
        let kepala = format!(
            "--batas\r\nContent-Disposition: form-data; name=\"{nama}\"; filename=\"../../etc/bukti.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n"
        );
        isi.extend_from_slice(kepala.as_bytes());
        isi.extend_from_slice(data);
        isi.extend_from_slice(b"\r\n");
    }
    isi.extend_from_slice(b"--batas--\r\n");
    isi
}

async fn panggil(app: &Router, req: Request<Body>) -> (u16, HeaderMap, Vec<u8>) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (resp.status().as_u16(), resp.headers().clone());
    let isi = to_bytes(resp.into_body(), 8 * MB).await.unwrap();
    (status, headers, isi.to_vec())
}

fn permintaan(metode: Method, path: &str, token: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(metode)
        .uri(path)
        .header("authorization", format!("Bearer {token}"))
        .header("x-app-version", "1.4.0")
        .header("x-platform", "android")
}

async fn kirim_badan(app: &Router, token: &str, entri: &str, badan: Body) -> Balasan {
    let req = permintaan(Method::POST, &format!("/v1/lapangan/harga/{entri}/foto"), token)
        .header("content-type", "multipart/form-data; boundary=batas")
        .header("idempotency-key", format!("{}:foto", Uuid::new_v4()));
    let (status, headers, isi) = panggil(app, req.body(badan).unwrap()).await;
    Balasan {
        status,
        headers,
        isi: serde_json::from_slice(&isi).unwrap_or(Value::Null),
    }
}

async fn unggah(app: &Router, token: &str, entri: &str, isi: &[u8]) -> Balasan {
    kirim_badan(app, token, entri, Body::from(formulir(&[("foto", isi)]))).await
}

async fn unduh(app: &Router, token: &str, entri: &str, kueri: &str) -> (u16, HeaderMap, Vec<u8>) {
    let req = permintaan(
        Method::GET,
        &format!("/v1/lapangan/harga/{entri}/foto{kueri}"),
        token,
    );
    panggil(app, req.body(Body::empty()).unwrap()).await
}

/// Officer with one price, and an application that keeps its photos in a folder of its own.
struct Uji {
    app: Router,
    dir: PathBuf,
    petugas: Uuid,
    token: String,
    entri: String,
    kiriman: Value,
}

async fn siapkan(pool: &PgPool) -> Uji {
    let dir = dir_foto().join(Uuid::new_v4().to_string());
    let app = mobile_foto(pool, dir.clone());
    let ((petugas, token), t) = (petugas(pool).await, tempat(pool).await);
    let kiriman = harga(&t, 60_000, 0);
    let b = kirim(&app, &token, &kiriman).await;
    assert_eq!(b.status, 201, "{b:?}");
    let entri = b.isi["data"]["id"].as_str().unwrap().to_owned();
    Uji {
        app,
        dir,
        petugas,
        token,
        entri,
        kiriman,
    }
}

impl Uji {
    fn berkas(&self) -> usize {
        std::fs::read_dir(&self.dir).map_or(0, Iterator::count)
    }

    /// Attachments, audit rows and version of the entry.
    async fn jejak(&self, pool: &PgPool) -> (i64, i64, i32) {
        sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM lampiran_entri WHERE entri_id = $1),
                    (SELECT COUNT(*) FROM audit_log WHERE aktor_id = $2 AND aksi = 'UPLOAD_FOTO_HARGA'),
                    (SELECT MAX(versi) FROM entri_harga_versi WHERE entri_id = $1)",
        )
        .bind(self.entri.parse::<i64>().unwrap())
        .bind(self.petugas)
        .fetch_one(pool)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn p1_p2_p7_only_real_photos_of_a_sensible_size_are_kept() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    let jpeg = foto(ImageFormat::Jpeg, 1);
    let mut raksasa = foto(ImageFormat::Png, 1);
    raksasa[16..24].copy_from_slice(&[0, 0, 0xC3, 0x50, 0, 0, 0xC3, 0x50]);
    let besar = [&jpeg[..], &vec![0; 5 * MB]].concat();
    for (isi, status, kode) in [
        (&b"<svg onload=alert(1)></svg>"[..], 415, "FOTO_FORMAT"),
        (b"bukan foto", 415, "FOTO_FORMAT"),
        (&jpeg[..300], 422, "FOTO_RUSAK"),
        (&raksasa, 422, "FOTO_RUSAK"),
        (&besar, 413, "FOTO_TERLALU_BESAR"),
    ] {
        let b = unggah(&u.app, &u.token, &u.entri, isi).await;
        assert_eq!((b.status, b.kode()), (status, kode));
    }
    let dua = formulir(&[("foto", &jpeg), ("foto", &jpeg)]);
    let lain = formulir(&[("berkas", &jpeg)]);
    for badan in [dua, lain, formulir(&[]), formulir(&[("foto", b"")])] {
        let b = kirim_badan(&u.app, &u.token, &u.entri, Body::from(badan)).await;
        assert_eq!(
            (b.status, &b.isi["error"]["details"]["field"]),
            (400, &json!("foto")),
            "{b:?}"
        );
    }
    assert_eq!((u.berkas(), u.jejak(&pool).await), (0, (0, 0, 1)));

    for (n, format) in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP]
        .into_iter()
        .enumerate()
    {
        let isi = foto(format, 7);
        let b = unggah(&u.app, &u.token, &u.entri, &isi).await;
        assert_eq!((b.status, u.berkas()), (201, 2 * (n + 1)), "{b:?}");
        let d = &b.isi["data"];
        assert_eq!(
            (&d["ukuran_byte"], &d["mime"]),
            (&json!(isi.len()), &json!(format.to_mime_type()))
        );
        let (status, h, asli) = unduh(&u.app, &u.token, &u.entri, "").await;
        assert_eq!(
            (status, h["content-type"].to_str().unwrap()),
            (200, format.to_mime_type())
        );
        assert!(asli == isi, "the evidence is kept as it was sent");
    }
}

/// The length is not announced, so only counting while reading can stop it.
#[tokio::test]
async fn an_endless_upload_is_cut_off_at_the_limit() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    let (kirim, terima) = tokio::sync::mpsc::channel::<Vec<u8>>(1);
    let pengirim = tokio::spawn(async move {
        let kepala = formulir(&[("foto", &foto(ImageFormat::Jpeg, 1))]);
        let mut n = 0;
        let mut potong = kepala[..200].to_vec();
        while kirim.send(potong).await.is_ok() && n < 64 {
            potong = vec![0; MB];
            n += 1;
        }
        n
    });
    let aliran = Aliran(terima);
    let b = kirim_badan(&u.app, &u.token, &u.entri, Body::new(aliran)).await;
    assert_eq!((b.status, b.kode()), (413, "FOTO_TERLALU_BESAR"));
    assert!(pengirim.await.unwrap() < 9, "reading stopped");
    assert_eq!(u.berkas(), 0);
}

struct Aliran(tokio::sync::mpsc::Receiver<Vec<u8>>);

impl axum::body::HttpBody for Aliran {
    type Data = axum::body::Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        let bingkai = |isi: Vec<u8>| Ok(http_body::Frame::data(isi.into()));
        self.0.poll_recv(cx).map(|p| p.map(bingkai))
    }
}

#[tokio::test]
async fn p3_p5_a_repeated_photo_is_stored_once_and_the_entry_keeps_its_version() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    let saya = async || ambil(&u.app, &u.token, "/v1/harga/saya").await.isi["data"][0].clone();
    let s = saya().await;
    assert_eq!(
        (&s["ada_foto"], &s["foto_thumb_url"]),
        (&json!(false), &Value::Null)
    );

    let isi = foto(ImageFormat::Jpeg, 1);
    let kirim = || unggah(&u.app, &u.token, &u.entri, &isi);
    let (a, b, c, d) = tokio::join!(kirim(), kirim(), kirim(), kirim());
    let mut status = [a.status, b.status, c.status, d.status];
    status.sort_unstable();
    assert_eq!(status, [200, 200, 200, 201]);
    assert_eq!(a.isi["data"], b.isi["data"]);
    assert_eq!((kirim().await.status, u.berkas()), (200, 2));
    assert_eq!(u.jejak(&pool).await, (1, 1, 1));

    let s = saya().await;
    assert_eq!((&s["ada_foto"], &s["versi"]), (&json!(true), &json!(1)));
    let thumb = s["foto_thumb_url"].as_str().unwrap();
    assert_eq!(a.isi["data"]["foto_thumb_url"], thumb);
    let (status, _, _) = panggil(
        &u.app,
        permintaan(Method::GET, thumb, &u.token)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn p4_p8_photos_stay_with_the_owner_and_the_validators_of_the_regency() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    let lain = petugas(&pool).await.1;
    let isi = foto(ImageFormat::Jpeg, 1);
    for (token, entri) in [
        (&lain, u.entri.as_str()),
        (&u.token, "9223372036854775807"),
        (&u.token, "abc"),
    ] {
        assert_eq!(unggah(&u.app, token, entri, &isi).await.status, 404, "{entri}");
    }
    assert_eq!(u.berkas(), 0);
    assert_eq!(unduh(&u.app, &u.token, &u.entri, "").await.0, 404);
    assert_eq!(unggah(&u.app, &u.token, &u.entri, &isi).await.status, 201);

    let akun = async |peran: &str, kabupaten: Option<&str>, izin: &[&str]| {
        let id = petugas_baru(&pool).await.0;
        sqlx::query("UPDATE pengguna SET peran = $2::peran, kabupaten_kode = $3 WHERE id = $1")
            .bind(id)
            .bind(peran)
            .bind(kabupaten)
            .execute(&pool)
            .await
            .unwrap();
        token(Klien::Mobile, id, peran, izin)
    };
    let validasi = &["harga.validasi"][..];
    for (token, status) in [
        (lain, 404),
        (akun("OPS_KOORDINATOR", Some("1171"), validasi).await, 200),
        (akun("OPS_KOORDINATOR", Some("1101"), validasi).await, 404),
        (akun("OPS_KOORDINATOR", None, validasi).await, 404),
        (akun("OPS_KOORDINATOR", Some("1171"), &["harga.lihat"]).await, 404),
        (akun("MANAJER_DATA", None, validasi).await, 200),
        (akun("OPS_MAHASISWA", Some("1171"), &["tugas.kelola"]).await, 403),
    ] {
        for kueri in ["", "?ukuran=thumb"] {
            assert_eq!(unduh(&u.app, &token, &u.entri, kueri).await.0, status, "{kueri}");
        }
    }
}

#[tokio::test]
async fn p6_a_dead_storage_answers_503_and_the_upload_can_be_repeated() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    let berkas = dir_foto().join(format!("{}.txt", Uuid::new_v4()));
    std::fs::create_dir_all(dir_foto()).unwrap();
    std::fs::write(&berkas, b"x").unwrap();
    let mati = mobile_foto(&pool, berkas);
    let isi = foto(ImageFormat::Jpeg, 1);
    let b = unggah(&mati, &u.token, &u.entri, &isi).await;
    assert_eq!(b.status, 503, "{b:?}");
    assert_eq!(
        (u.jejak(&pool).await, jumlah_entri(&pool, u.petugas).await),
        ((0, 0, 1), 1)
    );
    assert_eq!(unggah(&u.app, &u.token, &u.entri, &isi).await.status, 201);
    assert_eq!(unduh(&mati, &u.token, &u.entri, "").await.0, 503);
}

#[tokio::test]
async fn a_validated_price_takes_its_first_photo_but_keeps_it() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    sqlx::query("UPDATE entri_harga SET status = 'DIVALIDASI' WHERE id = $1")
        .bind(u.entri.parse::<i64>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let (a, b) = (foto(ImageFormat::Jpeg, 1), foto(ImageFormat::Jpeg, 200));
    assert_eq!(unggah(&u.app, &u.token, &u.entri, &a).await.status, 201);
    assert_eq!(unggah(&u.app, &u.token, &u.entri, &a).await.status, 200);
    let ganti = unggah(&u.app, &u.token, &u.entri, &b).await;
    assert_eq!(
        (ganti.status, ganti.kode(), u.berkas()),
        (409, "ENTRI_TERKUNCI", 2)
    );
}

#[tokio::test]
async fn the_thumbnail_is_small_private_and_made_for_old_photos_too() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    let kirim = async |warna| {
        let b = unggah(&u.app, &u.token, &u.entri, &foto(ImageFormat::Png, warna)).await;
        assert_eq!(b.status, 201);
    };
    kirim(1).await;
    for berkas in std::fs::read_dir(&u.dir).unwrap().map(|b| b.unwrap().path()) {
        if berkas.to_str().unwrap().ends_with(".thumb.jpg") {
            std::fs::remove_file(berkas).unwrap();
        }
    }
    assert_eq!(u.berkas(), 1);
    let (status, h, isi) = unduh(&u.app, &u.token, &u.entri, "?ukuran=thumb").await;
    assert_eq!((status, u.berkas()), (200, 2));
    let g = image::load_from_memory_with_format(&isi, ImageFormat::Jpeg).unwrap();
    assert_eq!((g.width(), g.height()), (160, 120));
    for (nama, nilai) in [
        ("content-type", "image/jpeg"),
        ("cache-control", "private, max-age=86400"),
        ("x-content-type-options", "nosniff"),
    ] {
        assert_eq!(h[nama], nilai, "{nama}");
    }
    let bersyarat = async |kueri: &str| {
        let req = permintaan(
            Method::GET,
            &format!("/v1/lapangan/harga/{}/foto{kueri}", u.entri),
            &u.token,
        );
        let req = req.header("if-none-match", &h["etag"]);
        let (status, h, isi) = panggil(&u.app, req.body(Body::empty()).unwrap()).await;
        (
            status,
            h["cache-control"].to_str().unwrap().to_owned(),
            isi.is_empty(),
        )
    };
    let privat = "private, max-age=86400".to_owned();
    assert_eq!(bersyarat("?ukuran=thumb").await, (304, privat.clone(), true));
    assert_eq!(
        bersyarat("").await,
        (200, privat.clone(), false),
        "another size is another file"
    );
    kirim(2).await;
    assert_eq!(bersyarat("?ukuran=thumb").await, (200, privat, false), "replaced");
    let (status, h, _) = unduh(&u.app, &u.token, &u.entri, "?ukuran=besar").await;
    assert_eq!(
        (status, h["cache-control"].to_str().unwrap()),
        (400, "no-store, no-cache, must-revalidate")
    );
}

#[tokio::test]
async fn the_upload_needs_a_key_and_a_form() {
    let Some(pool) = pool().await else { return };
    let u = siapkan(&pool).await;
    let path = format!("/v1/lapangan/harga/{}/foto", u.entri);
    let local = u.kiriman["local_id"].as_str().unwrap();
    let kirim = async |kunci: &str, jenis: &str| {
        let req = permintaan(Method::POST, &path, &u.token)
            .header("content-type", jenis)
            .header("idempotency-key", kunci);
        let badan = formulir(&[("foto", &foto(ImageFormat::Jpeg, 1))]);
        panggil(&u.app, req.body(Body::from(badan)).unwrap()).await.0
    };
    let form = "multipart/form-data; boundary=batas";
    assert_eq!(kirim(local, form).await, 400);
    assert_eq!(kirim(":foto", form).await, 400);
    assert_eq!(kirim(&format!("{local}:foto"), "image/jpeg").await, 415);
    assert_eq!(kirim(&format!("{local}:foto"), form).await, 201);
}

/// The web sends the bytes themselves and reads the photo from the path in the detail of the entry.
#[tokio::test]
async fn p9_the_web_sees_what_it_always_saw() {
    let Some(pool) = pool().await else { return };
    let (web, t) = (web(&pool), tempat(&pool).await);
    let (id, _) = petugas(&pool).await;
    sqlx::query("UPDATE pengguna SET peran = 'MANAJER_DATA' WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let token = token(Klien::Web, id, "MANAJER_DATA", &["harga.input", "harga.lihat"]);
    let isi = json!({ "komoditas_kode": t.1, "pasar_id": t.0, "harga": 60_000, "lat": LAT, "lng": LNG });
    let b = minta(&web, Method::POST, "/v1/harga", Some(&token), &[], Some(isi)).await;
    let entri = b.isi["data"]["id"].to_string().trim_matches('"').to_owned();
    let path = format!("/v1/lapangan/harga/{entri}/foto");
    let detail = async || ambil(&web, &token, &format!("/v1/harga/{entri}")).await.isi["data"].clone();
    assert_eq!(detail().await["foto_url"], Value::Null);

    // It never looked further than the first bytes.
    let png = [&b"\x89PNG\r\n\x1a\n"[..], &[1; 64]].concat();
    let kirim = async |isi: &[u8]| {
        let req = permintaan(Method::POST, &path, &token)
            .body(Body::from(isi.to_vec()))
            .unwrap();
        let (status, _, isi) = panggil(&web, req).await;
        (
            status,
            serde_json::from_slice::<Value>(&isi).unwrap_or(Value::Null),
        )
    };
    let (status, pertama) = kirim(&png).await;
    assert_eq!(status, 201, "{pertama}");
    let d = &pertama["data"];
    let mut nama: Vec<_> = d.as_object().unwrap().keys().map(String::as_str).collect();
    nama.sort_unstable();
    assert_eq!(nama, ["checksum", "id", "mime", "storage", "ukuran"]);
    assert_eq!(
        (&d["mime"], &d["ukuran"], &d["storage"]),
        (&json!("image/png"), &json!(72), &json!("local"))
    );
    assert!(d["id"].is_number());
    assert_eq!(kirim(&png).await, (200, pertama.clone()));
    assert_eq!(kirim(b"<svg/>").await.0, 415);

    let e = detail().await;
    assert_eq!((&e["foto_url"], &e["ada_foto"]), (&json!(path), &json!(true)));
    let req = permintaan(Method::GET, &path, &token)
        .body(Body::empty())
        .unwrap();
    let (status, h, isi) = panggil(&web, req).await;
    assert_eq!((status, isi == png), (200, true));
    for (nama, nilai) in [
        ("content-type", "image/png"),
        ("cache-control", "private, no-cache"),
        ("content-disposition", "inline; filename=\"bukti-lapangan\""),
    ] {
        assert_eq!(h[nama], nilai, "{nama}");
    }
    // The browser may keep the photo, but asks again every time.
    let req = permintaan(Method::GET, &path, &token)
        .header("if-none-match", &h["etag"])
        .body(Body::empty())
        .unwrap();
    let (status, _, isi) = panggil(&web, req).await;
    assert_eq!((status, isi.is_empty()), (304, true));
}
