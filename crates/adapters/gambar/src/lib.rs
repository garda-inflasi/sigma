//! Thumbnails of photo evidence.
//!
//! The container has 256 MB, so one photo is opened at a time and a photo that would need too much is not opened at all.

use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use kernel::RepoError;
use lapangan::application::ports::outbound::PengolahGambar;
use tokio::sync::Semaphore;

pub const SISI_THUMB: u32 = 160;
const MUTU_JPEG: u8 = 80;
/// Opened pixels: 16 megapixels in RGB.
const MAKS_PIKSEL_BYTE: u64 = 48 * 1024 * 1024;
/// What a decoder may use besides, e.g. the coefficients of a progressive JPEG.
const MAKS_ALOKASI: u64 = 128 * 1024 * 1024;
const MAKS_TUNGGU: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct GambarAdapter {
    giliran: Arc<Semaphore>,
}

impl Default for GambarAdapter {
    fn default() -> Self {
        Self {
            giliran: Arc::new(Semaphore::new(1)),
        }
    }
}

/// `None` when the photo cannot be opened within the limits. The size is known before any pixel is read.
fn perkecil(foto: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(foto)).with_guessed_format().ok()?;
    let mut batas = Limits::default();
    batas.max_alloc = Some(MAKS_ALOKASI);
    reader.limits(batas);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MAKS_PIKSEL_BYTE {
        return None;
    }
    // The metadata is left behind, so the rotation it asks for has to be applied.
    let arah = decoder.orientation().ok()?;
    let mut gambar = DynamicImage::from_decoder(decoder).ok()?;
    if gambar.width().max(gambar.height()) > SISI_THUMB {
        gambar = gambar.thumbnail(SISI_THUMB, SISI_THUMB);
    }
    gambar.apply_orientation(arah);
    let mut hasil = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut hasil, MUTU_JPEG);
    gambar.to_rgb8().write_with_encoder(encoder).ok()?;
    Some(hasil)
}

#[async_trait]
impl PengolahGambar for GambarAdapter {
    async fn thumbnail(&self, foto: Arc<[u8]>) -> Result<Option<Vec<u8>>, RepoError> {
        let sibuk = |_| RepoError::Unavailable("terlalu banyak foto sedang diolah".into());
        let giliran = tokio::time::timeout(MAKS_TUNGGU, self.giliran.clone().acquire_owned());
        let izin = giliran.await.map_err(sibuk)?;
        let izin = izin.map_err(|e| RepoError::Internal(e.to_string()))?;
        let hasil = tokio::task::spawn_blocking(move || {
            // Held by the work itself: a caller that stops waiting does not make room for another photo.
            let _izin = izin;
            perkecil(&foto)
        })
        .await;
        match hasil {
            Ok(h) => Ok(h),
            // A decoder that panics has met a file it cannot open.
            Err(e) if e.is_panic() => {
                tracing::error!(galat = %e, "pembaca gambar berhenti mendadak");
                Ok(None)
            }
            Err(e) => Err(RepoError::Unavailable(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, Rgb, RgbImage};

    use super::*;

    fn foto(lebar: u32, tinggi: u32, format: ImageFormat) -> Vec<u8> {
        let gambar = RgbImage::from_fn(lebar, tinggi, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        let mut isi = Cursor::new(Vec::new());
        gambar.write_to(&mut isi, format).unwrap();
        isi.into_inner()
    }

    fn ukuran(isi: &[u8]) -> (u32, u32) {
        assert_eq!(image::guess_format(isi).unwrap(), ImageFormat::Jpeg);
        let g = image::load_from_memory(isi).unwrap();
        (g.width(), g.height())
    }

    #[test]
    fn every_accepted_format_becomes_a_small_jpeg() {
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let thumb = perkecil(&foto(800, 600, format)).unwrap();
            assert_eq!(ukuran(&thumb), (160, 120), "{format:?}");
        }
        let kecil = perkecil(&foto(40, 20, ImageFormat::Png)).unwrap();
        assert_eq!(ukuran(&kecil), (40, 20), "never enlarged");
    }

    #[test]
    fn metadata_stays_behind_but_its_rotation_is_applied() {
        // TIFF header, one entry: orientation 6 (turn a quarter). `RAHASIA` stands for coordinates.
        let mut exif =
            b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0RAHASIA".to_vec();
        let panjang = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
        let mut isi = vec![0xFF, 0xD8, 0xFF, 0xE1, panjang[0], panjang[1]];
        isi.append(&mut exif);
        isi.extend_from_slice(&foto(800, 600, ImageFormat::Jpeg)[2..]);
        let thumb = perkecil(&isi).unwrap();
        assert_eq!(ukuran(&thumb), (120, 160));
        for jejak in [&b"RAHASIA"[..], b"Exif"] {
            assert!(!thumb.windows(jejak.len()).any(|w| w == jejak));
        }
    }

    fn crc32(isi: &[u8]) -> u32 {
        !isi.iter().fold(!0, |crc, b| {
            (0..8).fold(crc ^ u32::from(*b), |c, _| {
                (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
            })
        })
    }

    #[tokio::test]
    async fn broken_and_gigantic_photos_are_not_opened() {
        let adapter = GambarAdapter::default();
        let mut raksasa = foto(8, 8, ImageFormat::Png);
        raksasa[16..20].copy_from_slice(&50_000u32.to_be_bytes());
        raksasa[20..24].copy_from_slice(&50_000u32.to_be_bytes());
        let crc = crc32(&raksasa[12..29]).to_be_bytes();
        raksasa[29..33].copy_from_slice(&crc);
        let utuh = foto(400, 300, ImageFormat::Png);
        for isi in [raksasa, utuh[..200].to_vec(), b"\x89PNG\r\n\x1a\nxxxx".to_vec()] {
            assert_eq!(adapter.thumbnail(isi.into()).await, Ok(None));
        }
        assert!(
            adapter.thumbnail(utuh.into()).await.unwrap().is_some(),
            "the turn is given back"
        );
    }
}
