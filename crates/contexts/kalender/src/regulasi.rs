//! Legal basis of an event: checked content of one regulation.

use chrono::NaiveDate;
use kernel::{
    KernelError, normalize_multiline, normalize_single_line, validate_bounded_int, validate_enum,
    validate_safe_url,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const JENIS: &[&str] = &[
    "SKB_MENTERI",
    "QANUN",
    "PERGUB",
    "KEPGUB",
    "SE_GUBERNUR",
    "PERBUP_PERWAL",
    "KEPBUP_KEPWAL",
    "LAINNYA",
];
pub const STATUS_REGULASI: &[&str] = &["BERLAKU", "DIUBAH", "DICABUT"];

/// Complete content of a regulation; a change sends all of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IsianRegulasi {
    pub jenis: String,
    pub nomor: String,
    pub tahun: i64,
    pub tentang: String,
    #[serde(default)]
    pub tanggal_penetapan: Option<NaiveDate>,
    #[serde(default)]
    pub tanggal_berlaku: Option<NaiveDate>,
    #[serde(default)]
    pub url_sumber: Option<String>,
    #[serde(default = "berlaku")]
    pub status: String,
    #[serde(default)]
    pub pengganti_id: Option<Uuid>,
    #[serde(default)]
    pub catatan: String,
}

fn berlaku() -> String {
    "BERLAKU".into()
}

impl IsianRegulasi {
    pub fn periksa(self) -> Result<Self, KernelError> {
        let url = self
            .url_sumber
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty());
        Ok(Self {
            jenis: validate_enum("jenis regulasi", &self.jenis, JENIS)?.into(),
            nomor: normalize_single_line("nomor", &self.nomor, 1, 120)?,
            tahun: validate_bounded_int("tahun", self.tahun, 1945, 2100)?,
            tentang: normalize_multiline("tentang", &self.tentang, 3, 1000, false)?,
            url_sumber: url
                .map(|u| validate_safe_url("url_sumber", u, false))
                .transpose()?,
            status: validate_enum("status regulasi", &self.status, STATUS_REGULASI)?.into(),
            catatan: normalize_multiline("catatan", &self.catatan, 0, 4000, false)?,
            ..self
        })
    }
}
