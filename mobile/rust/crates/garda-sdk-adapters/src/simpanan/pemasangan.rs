use std::path::Path;

use garda_sdk::domain::galat::{Galat, Jenis};
use uuid::Uuid;

/// UUID acak per pemasangan, dikirim sebagai `X-Device-Id`. Disimpan di folder aplikasi, bukan di brankas, karena isi
/// Keychain bertahan saat aplikasi dihapus. Bukan rahasia.
pub fn id_pemasangan(folder: &Path) -> Result<Uuid, Galat> {
    let berkas = folder.join("pemasangan");
    if let Some(ada) = std::fs::read_to_string(&berkas)
        .ok()
        .and_then(|t| t.trim().parse().ok())
    {
        return Ok(ada);
    }
    let baru = Uuid::new_v4();
    let tulis = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&berkas, baru.to_string()));
    tulis.map(|()| baru).map_err(|e| {
        let penuh = e.kind() == std::io::ErrorKind::StorageFull;
        Galat::lokal(if penuh {
            Jenis::PenyimpananPenuh
        } else {
            Jenis::Penyimpanan
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::Sementara;
    use super::*;

    #[test]
    fn the_id_stays_the_same_until_the_folder_is_gone() {
        let (a, b) = (Sementara::baru(), Sementara::baru());
        let id = id_pemasangan(&a.0.join("x")).unwrap();
        assert_eq!(id_pemasangan(&a.0.join("x")).unwrap(), id);
        assert_ne!(id_pemasangan(&b.0).unwrap(), id);
        std::fs::write(a.0.join("x/pemasangan"), "rusak").unwrap();
        assert_ne!(id_pemasangan(&a.0.join("x")).unwrap(), id);
    }
}
