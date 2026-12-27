use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{BrankasToken, PembuatId, PembukaSimpanan, Simpanan};
use crate::domain::galat::{Galat, Jenis};

/// Membuka penyimpanan akun dengan kunci dari brankas. Kuncinya dibuat di ponsel, satu per akun.
pub struct BukaSimpanan {
    pub pembuka: Arc<dyn PembukaSimpanan>,
    pub id: Arc<dyn PembuatId>,
}

impl std::fmt::Debug for BukaSimpanan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BukaSimpanan")
    }
}

impl BukaSimpanan {
    pub async fn jalankan(&self, brankas: &dyn BrankasToken, akun: Uuid) -> Result<Arc<dyn Simpanan>, Galat> {
        let nama = format!("kunci_db.{akun}");
        let kunci = match brankas.baca(&nama).await? {
            Some(k) => k,
            // Kunci baru tidak akan membuka berkas lama, dan isinya bisa memuat harga yang belum terkirim.
            None if self.pembuka.ada(akun) => return Err(Galat::lokal(Jenis::KunciHilang)),
            None => {
                let k = self.id.kunci()?;
                brankas.tulis(&nama, &k).await?;
                k
            }
        };
        self.pembuka.buka(akun, &kunci)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::usecases::tiruan::{BrankasTiruan, IdTiruan, PembukaTiruan};

    fn uc(pembuka: &Arc<PembukaTiruan>) -> BukaSimpanan {
        BukaSimpanan {
            pembuka: pembuka.clone(),
            id: Arc::new(IdTiruan),
        }
    }

    #[tokio::test]
    async fn each_account_gets_one_key_that_is_stored_before_use() {
        let (p, b) = (Arc::new(PembukaTiruan::default()), BrankasTiruan::default());
        let (satu, dua) = (Uuid::from_u128(1), Uuid::from_u128(2));
        for akun in [satu, dua, satu] {
            uc(&p).jalankan(&b, akun).await.unwrap();
        }
        assert_eq!(b.jumlah_tulis(), 2);

        b.tolak_tulis();
        assert!(uc(&p).jalankan(&b, Uuid::from_u128(3)).await.is_err());
        assert!(!p.ada(Uuid::from_u128(3)), "no file without a stored key");
    }

    #[tokio::test]
    async fn a_lost_key_never_replaces_an_existing_file() {
        let p = Arc::new(PembukaTiruan::default());
        let akun = Uuid::from_u128(1);
        uc(&p).jalankan(&BrankasTiruan::default(), akun).await.unwrap();
        let kosong = BrankasTiruan::default();
        assert_eq!(
            uc(&p).jalankan(&kosong, akun).await.err().unwrap().jenis,
            Jenis::KunciHilang
        );
        assert_eq!(kosong.jumlah_tulis(), 0);
    }
}
