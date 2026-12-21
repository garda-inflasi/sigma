//! Pure field-survey (PWA) bounded context: task ownership, safe photo upload
//! magic-byte sniffing & path-traversal prevention, offline reference data, and ethics consent.

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_PHOTO_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusTugas {
    Ditugaskan,
    Berjalan,
    Selesai,
    Terlambat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TugasLapangan {
    pub id: Uuid,
    pub petugas_id: Uuid,
    pub pasar_kode: String,
    pub komoditas_kode: String,
    pub status: StatusTugas,
    pub tenggat: DateTime<Utc>,
}

impl TugasLapangan {
    pub fn ensure_can_access(&self, caller_id: Uuid, has_manage_perm: bool) -> Result<(), KernelError> {
        if has_manage_perm || self.petugas_id == caller_id {
            Ok(())
        } else {
            Err(KernelError::Forbidden(
                "tidak berhak mengakses tugas milik petugas lain".into(),
            ))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFormat {
    Jpeg,
    Png,
    Webp,
}

impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }
}

/// Sniff MIME strictly from file magic bytes (never trust `Content-Type` header or extension).
pub fn sniff_image_magic_bytes(bytes: &[u8]) -> Result<ImageFormat, KernelError> {
    if bytes.is_empty() {
        return Err(KernelError::Validation("berkas foto kosong".into()));
    }
    if bytes.len() > MAX_PHOTO_BYTES {
        return Err(KernelError::Validation(format!(
            "ukuran foto melebihi batas {MAX_PHOTO_BYTES} byte"
        )));
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(ImageFormat::Jpeg);
    }
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok(ImageFormat::Png);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(ImageFormat::Webp);
    }
    Err(KernelError::Validation(
        "format gambar tidak didukung (hanya JPEG, PNG, atau WebP asli)".into(),
    ))
}

/// Validate a relative photo storage key against path traversal attacks.
pub fn validate_storage_key(key: &str) -> Result<(), KernelError> {
    if key.is_empty()
        || key.contains("..")
        || key.contains('\\')
        || key.starts_with('/')
        || key.contains('\0')
    {
        return Err(KernelError::Forbidden(
            "nama berkas foto tidak aman (indikasi path traversal)".into(),
        ));
    }
    Ok(())
}

/// Build a safe random storage key using UUIDv4 + verified extension.
pub fn new_safe_photo_key(fmt: ImageFormat) -> String {
    format!("{}.{}", Uuid::new_v4(), fmt.ext())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KodeEtikStatus {
    pub versi: String,
    pub disetujui: bool,
    pub waktu_setuju: Option<DateTime<Utc>>,
}

/// Port for photo storage (local filesystem today, S3/MinIO ready with zero domain change).
pub trait PhotoStorage: Send + Sync {
    fn save(&self, key: &str, bytes: &[u8], mime: &str) -> Result<(), KernelError>;
    fn load(&self, key: &str) -> Result<Option<(Vec<u8>, String)>, KernelError>;
}

pub trait LapanganRepo: Send + Sync {
    fn get_task(&self, id: Uuid) -> Result<Option<TugasLapangan>, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_real_magic_bytes_and_rejects_spoofed_files() {
        assert_eq!(sniff_image_magic_bytes(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap(), ImageFormat::Jpeg);
        assert_eq!(
            sniff_image_magic_bytes(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]).unwrap(),
            ImageFormat::Png
        );
        assert_eq!(
            sniff_image_magic_bytes(b"RIFF\x00\x00\x00\x00WEBP").unwrap(),
            ImageFormat::Webp
        );
        // Spoofed SVG/HTML disguised as `.jpg` MUST be rejected.
        assert!(sniff_image_magic_bytes(b"<svg onload=alert(1)></svg>").is_err());
        assert!(sniff_image_magic_bytes(b"#!/bin/sh\necho pwned").is_err());
    }

    #[test]
    fn blocks_path_traversal_and_enforces_task_ownership() {
        assert!(validate_storage_key("../etc/passwd").is_err());
        assert!(validate_storage_key("/abs/path.jpg").is_err());
        assert!(validate_storage_key("sub\\evil.png").is_err());
        assert!(validate_storage_key(&new_safe_photo_key(ImageFormat::Jpeg)).is_ok());

        let owner = Uuid::new_v4();
        let other = Uuid::new_v4();
        let task = TugasLapangan {
            id: Uuid::new_v4(),
            petugas_id: owner,
            pasar_kode: "PSR-01".into(),
            komoditas_kode: "BRS-01".into(),
            status: StatusTugas::Ditugaskan,
            tenggat: Utc::now(),
        };
        assert!(task.ensure_can_access(owner, false).is_ok());
        assert!(task.ensure_can_access(other, false).is_err());
        assert!(task.ensure_can_access(other, true).is_ok());
    }
}
