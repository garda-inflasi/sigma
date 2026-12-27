//! Satu `Inti` per proses, dipakai bersama oleh layar dan tugas latar. Brankas dititipkan per panggilan, karena callback
//! Dart milik isolate yang memanggil dan mati bersamanya.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};

use crate::simpanan::Simpanan;

pub trait Brankas: Send + Sync {
    fn baca(&self, kunci: &str) -> impl Future<Output = Option<String>> + Send;
    fn tulis(&self, kunci: &str, nilai: String) -> impl Future<Output = bool> + Send;
}

pub struct Inti {
    http: reqwest::Client,
    basis: String,
    pub platform: String,
    device_id: String,
    folder: PathBuf,
    db: Mutex<Option<Simpanan>>,
    akses: tokio::sync::Mutex<Option<String>>,
    sinkron: tokio::sync::Mutex<()>,
    refresh: AtomicU32,
}

static INTI: OnceLock<Arc<Inti>> = OnceLock::new();

/// Hanya akar Mozilla yang ditanam: CA yang dipasang pengguna di ponsel tidak pernah dipercaya.
fn klien() -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let akar = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().map(|c| reqwest::Certificate::from_der(c));
    let akar = akar.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    reqwest::Client::builder()
        .tls_certs_only(akar)
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

fn jenis_galat(e: &reqwest::Error) -> String {
    let mut teks = String::new();
    let mut asal: Option<&dyn std::error::Error> = std::error::Error::source(e);
    while let Some(s) = asal {
        teks = s.to_string();
        asal = s.source();
    }
    let jenis = if e.is_timeout() {
        "waktu habis"
    } else if e.is_builder() {
        "alamat ditolak"
    } else {
        "jaringan"
    };
    format!("{jenis}: {teks}")
}

impl Inti {
    pub fn bersama(basis: String, folder: String, platform: String, device_id: String) -> Result<Arc<Self>, String> {
        if let Some(ada) = INTI.get() {
            return Ok(ada.clone());
        }
        let baru = Arc::new(Self {
            http: klien()?,
            basis,
            platform,
            device_id,
            folder: folder.into(),
            db: Mutex::new(None),
            akses: tokio::sync::Mutex::new(None),
            sinkron: tokio::sync::Mutex::new(()),
            refresh: AtomicU32::new(0),
        });
        Ok(INTI.get_or_init(|| baru).clone())
    }

    pub fn alamat(self: &Arc<Self>) -> String {
        format!("{:p}", Arc::as_ptr(self))
    }

    pub fn jumlah_refresh(&self) -> u32 {
        self.refresh.load(Ordering::SeqCst)
    }

    async fn buka_db(&self, brankas: &impl Brankas) -> Result<(), String> {
        if self.db.lock().map_err(|e| e.to_string())?.is_some() {
            return Ok(());
        }
        let kunci = match brankas.baca("kunci_db").await {
            Some(k) => k,
            None => {
                let k = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
                if !brankas.tulis("kunci_db", k.clone()).await {
                    return Err("brankas menolak kunci DB".into());
                }
                k
            }
        };
        let baru = Simpanan::buka(&self.folder.join("garda.db"), &kunci)?;
        self.db.lock().map_err(|e| e.to_string())?.get_or_insert(baru);
        Ok(())
    }

    fn db<T>(&self, f: impl FnOnce(&Simpanan) -> Result<T, String>) -> Result<T, String> {
        let db = self.db.lock().map_err(|e| e.to_string())?;
        f(db.as_ref().ok_or("DB belum dibuka")?)
    }

    pub async fn versi_cipher(&self, brankas: &impl Brankas) -> Result<String, String> {
        self.buka_db(brankas).await?;
        self.db(|d| Ok(d.versi_cipher()))
    }

    async fn minta(
        &self,
        metode: reqwest::Method,
        path: &str,
        akses: Option<&str>,
        kunci: Option<&str>,
        isi: Option<&Value>,
    ) -> Result<(u16, Value), String> {
        let mut r = self
            .http
            .request(metode, format!("{}{path}", self.basis))
            .header("X-App-Version", "1.0.0")
            .header("X-Platform", &self.platform)
            .header("X-Device-Id", &self.device_id)
            .header("Accept-Language", "id");
        if let Some(t) = akses {
            r = r.bearer_auth(t);
        }
        if let Some(k) = kunci {
            r = r.header("Idempotency-Key", k);
        }
        if let Some(v) = isi {
            r = r.json(v);
        }
        let jawab = r.send().await.map_err(|e| jenis_galat(&e))?;
        let status = jawab.status().as_u16();
        Ok((status, jawab.json().await.unwrap_or(Value::Null)))
    }

    pub async fn cek_jaringan(&self) -> Result<u16, String> {
        let path = format!("/v1/app/version?platform={}", self.platform);
        self.minta(reqwest::Method::GET, &path, None, None, None).await.map(|(s, _)| s)
    }

    pub async fn masuk(&self, brankas: &impl Brankas, email: &str, sandi: &str) -> Result<(), String> {
        let isi = json!({ "email": email, "password": sandi, "device": "Pembuktian" });
        let mut akses = self.akses.lock().await;
        let (status, v) = self.minta(reqwest::Method::POST, "/v1/auth/login", None, None, Some(&isi)).await?;
        *akses = Some(self.terima_token(brankas, status, &v).await?);
        Ok(())
    }

    /// Token baru masuk brankas sebelum dipakai.
    async fn terima_token(&self, brankas: &impl Brankas, status: u16, v: &Value) -> Result<String, String> {
        let teks = |k: &str| v["data"][k].as_str().map(str::to_owned);
        if status != 200 {
            return Err(format!("{status} {}", v["error"]["code"].as_str().unwrap_or("-")));
        }
        let akses = teks("access_token").ok_or("perlu verifikasi 2 langkah")?;
        if let Some(r) = teks("refresh_token")
            && !brankas.tulis("refresh_token", r).await
        {
            return Err("brankas menolak token".into());
        }
        Ok(akses)
    }

    /// Access token yang berlaku. `lama` token yang baru ditolak server; pemanggil lain mungkin sudah menggantinya.
    async fn akses(&self, brankas: &impl Brankas, lama: Option<&str>) -> Result<String, String> {
        let mut akses = self.akses.lock().await;
        if let Some(a) = akses.as_ref().filter(|a| Some(a.as_str()) != lama) {
            return Ok(a.clone());
        }
        let r = brankas.baca("refresh_token").await.ok_or("belum masuk, atau brankas tidak terbaca")?;
        self.refresh.fetch_add(1, Ordering::SeqCst);
        let isi = json!({ "refresh_token": r });
        let (status, v) = self.minta(reqwest::Method::POST, "/v1/auth/refresh", None, None, Some(&isi)).await?;
        let baru = self.terima_token(brankas, status, &v).await?;
        *akses = Some(baru.clone());
        Ok(baru)
    }

    async fn bersesi(
        &self,
        brankas: &impl Brankas,
        metode: reqwest::Method,
        path: &str,
        kunci: Option<&str>,
        isi: Option<&Value>,
    ) -> Result<(u16, Value), String> {
        let akses = self.akses(brankas, None).await?;
        let jawab = self.minta(metode.clone(), path, Some(&akses), kunci, isi).await?;
        if jawab.0 != 401 {
            return Ok(jawab);
        }
        let akses = self.akses(brankas, Some(&akses)).await?;
        self.minta(metode, path, Some(&akses), kunci, isi).await
    }

    /// Lupakan access token, supaya panggilan berikutnya harus membaca brankas dan refresh (B2, B3).
    pub async fn lupakan_akses(&self) {
        *self.akses.lock().await = None;
    }

    /// Refresh sekarang juga, dengan antrean kosong sekalipun.
    pub async fn paksa_refresh(&self, brankas: &impl Brankas) -> Result<(), String> {
        self.lupakan_akses().await;
        self.akses(brankas, None).await.map(|_| ())
    }

    /// `n` permintaan bersamaan tanpa access token; mengembalikan jumlah refresh yang terjadi.
    pub async fn uji_serentak(&self, brankas: &impl Brankas, n: u32) -> Result<u32, String> {
        let awal = self.jumlah_refresh();
        self.lupakan_akses().await;
        let me = || self.bersesi(brankas, reqwest::Method::GET, "/v1/auth/me", None, None);
        let mut semua = Vec::new();
        for _ in 0..n {
            semua.push(Box::pin(me()));
        }
        for f in flutter_rust_bridge::for_generated::futures::future::join_all(semua).await {
            let (status, _) = f?;
            if status != 200 {
                return Err(format!("auth/me dijawab {status}"));
            }
        }
        Ok(self.jumlah_refresh() - awal)
    }

    pub async fn simpan_harga(&self, brankas: &impl Brankas, isi: Value) -> Result<String, String> {
        self.buka_db(brankas).await?;
        let id = isi["local_id"].as_str().ok_or("local_id kosong")?.to_owned();
        self.db(|d| d.simpan(&id, &isi.to_string()))?;
        Ok(id)
    }

    pub async fn jumlah_menunggu(&self, brankas: &impl Brankas) -> Result<u32, String> {
        self.buka_db(brankas).await?;
        self.db(|d| Ok(d.menunggu()?.len() as u32))
    }

    /// Mengembalikan ID harga di server untuk setiap entri yang terkirim.
    pub async fn sinkronkan(&self, brankas: &impl Brankas) -> Result<Vec<String>, String> {
        let _satu = self.sinkron.lock().await;
        self.buka_db(brankas).await?;
        let mut terkirim = Vec::new();
        for (id, isi) in self.db(|d| d.menunggu())? {
            let isi: Value = serde_json::from_str(&isi).map_err(|e| e.to_string())?;
            let path = "/v1/lapangan/harga";
            let mut jawab = self.bersesi(brankas, reqwest::Method::POST, path, Some(&id), Some(&isi)).await?;
            if jawab.1["error"]["code"] == "KODE_ETIK_BELUM" {
                self.setujui_kode_etik(brankas).await?;
                jawab = self.bersesi(brankas, reqwest::Method::POST, path, Some(&id), Some(&isi)).await?;
            }
            let (status, v) = jawab;
            match (status, v["data"]["id"].as_str().or(v["error"]["details"]["harga_id"].as_str())) {
                (_, Some(harga_id)) => {
                    self.db(|d| d.selesai(&id, Some(harga_id), None))?;
                    terkirim.push(harga_id.to_owned());
                }
                (429 | 500.., None) => return Err(format!("server menjawab {status}")),
                (_, None) => {
                    let kode = format!("{status} {}", v["error"]["code"].as_str().unwrap_or("-"));
                    self.db(|d| d.selesai(&id, None, Some(&kode)))?;
                    return Err(kode);
                }
            }
        }
        Ok(terkirim)
    }

    async fn setujui_kode_etik(&self, brankas: &impl Brankas) -> Result<(), String> {
        let (_, v) = self.bersesi(brankas, reqwest::Method::GET, "/v1/lapangan/kode-etik", None, None).await?;
        let isi = json!({ "versi": v["data"]["versi"] });
        let kunci = uuid::Uuid::new_v4().to_string();
        let path = "/v1/lapangan/kode-etik/setuju";
        let (s, _) = self.bersesi(brankas, reqwest::Method::POST, path, Some(&kunci), Some(&isi)).await?;
        if s == 200 { Ok(()) } else { Err(format!("kode etik dijawab {s}")) }
    }
}
