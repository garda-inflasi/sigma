//! `garda-audit-v1` chained SHA-256 hash & verifier matching Go `apps/api/internal/audit/domain/rantai.go`
//! byte-for-byte.
//!
//! Encoding:
//! `sha256("garda-audit-v1" || B(hash_sebelumnya) || T(id) || T(waktu.unix_micro) || T(kode)
//!   || T(aktor_nama) || T(aktor_email) || T(aktor_peran) || T(aksi) || T(entitas) || T(entitas_id)
//!   || T(hasil) || T(ip) || T(user_agent) || T(correlation_id) || T(sebelum) || T(sesudah) || T(metadata))`
//! where `B(None) = [0x00]`, `B(Some(b)) = [0x01] || u32_be(len(b)) || b`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const AUDIT_CHAIN_VERSION: &str = "garda-audit-v1";
pub const MAX_ISSUES_RECORDED: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLogRow {
    pub id: i64,
    pub waktu: DateTime<Utc>,
    pub kode: Option<String>,
    pub aktor_nama: Option<String>,
    pub aktor_email: Option<String>,
    pub aktor_peran: Option<String>,
    pub aksi: String,
    pub entitas: String,
    pub entitas_id: String,
    pub hasil: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub correlation_id: Option<String>,
    pub sebelum: Option<String>,
    pub sesudah: Option<String>,
    pub metadata: Option<String>,
    pub hash_sebelumnya: Option<Vec<u8>>,
    pub hash: Vec<u8>,
}

/// Archived contiguous ID segment connecting hash chain gaps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmenArsip {
    pub arsip_id: i64,
    pub id_awal: i64,
    pub id_akhir: i64,
    pub jumlah_baris: i64,
    pub hash_masuk: Option<Vec<u8>>,
    pub hash_keluar: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuditIssueKind {
    #[serde(rename = "ISI_BERUBAH")]
    IsiBerubah,
    #[serde(rename = "RANTAI_PUTUS")]
    RantaiPutus,
    #[serde(rename = "ARSIP_TIDAK_COCOK")]
    ArsipTidakCocok,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditIssue {
    pub id: i64,
    pub jenis: AuditIssueKind,
    pub keterangan: String,
}

fn write_field(buf: &mut Vec<u8>, bytes: Option<&[u8]>) {
    match bytes {
        None => buf.push(0),
        Some(b) => {
            buf.push(1);
            let len: u32 = b.len().try_into().expect("audit field fits in u32");
            buf.extend_from_slice(&len.to_be_bytes());
            buf.extend_from_slice(b);
        }
    }
}

fn write_text(buf: &mut Vec<u8>, s: Option<&str>) {
    write_field(buf, s.map(str::as_bytes));
}

/// Compute exact `garda-audit-v1` SHA-256 hash for an audit row.
pub fn compute_hash(prev_hash: Option<&[u8]>, row: &AuditLogRow) -> [u8; 32] {
    let mut buf = Vec::with_capacity(256);
    buf.extend_from_slice(AUDIT_CHAIN_VERSION.as_bytes());
    write_field(&mut buf, prev_hash);
    write_text(&mut buf, Some(&row.id.to_string()));
    write_text(&mut buf, Some(&row.waktu.timestamp_micros().to_string()));

    for opt in [
        row.kode.as_deref(),
        row.aktor_nama.as_deref(),
        row.aktor_email.as_deref(),
        row.aktor_peran.as_deref(),
        Some(row.aksi.as_str()),
        Some(row.entitas.as_str()),
        Some(row.entitas_id.as_str()),
        Some(row.hasil.as_str()),
        row.ip.as_deref(),
        row.user_agent.as_deref(),
        row.correlation_id.as_deref(),
        row.sebelum.as_deref(),
        row.sesudah.as_deref(),
        row.metadata.as_deref(),
    ] {
        write_text(&mut buf, opt);
    }

    let mut hasher = Sha256::new();
    hasher.update(&buf);
    hasher.finalize().into()
}

/// Streaming chain verifier matching Go `domain.Verifikator`.
#[derive(Debug, Default)]
pub struct AuditVerifier {
    segmen: Vec<SegmenArsip>,
    seg_idx: usize,
    prev_hash: Option<Vec<u8>>,
    last_id: i64,
    started: bool,

    pub jumlah_baris: i64,
    pub jumlah_segmen: i64,
    pub jumlah_masalah: i64,
    pub masalah: Vec<AuditIssue>,
    pub id_awal: i64,
    pub id_akhir: i64,
}

impl AuditVerifier {
    pub fn new(segmen: Vec<SegmenArsip>) -> Self {
        Self {
            segmen,
            ..Self::default()
        }
    }

    pub fn verify_row(&mut self, row: &AuditLogRow) -> Result<(), String> {
        if self.started && row.id <= self.last_id {
            return Err(format!(
                "baris audit tidak urut: id {} sesudah {}",
                row.id, self.last_id
            ));
        }
        self.skip_segments_before(Some(row.id));

        if row.hash_sebelumnya.as_deref() != self.prev_hash.as_deref() {
            self.record_issue(
                row.id,
                AuditIssueKind::RantaiPutus,
                format!(
                    "hash_sebelumnya {}, seharusnya {}",
                    short_hex(row.hash_sebelumnya.as_deref()),
                    short_hex(self.prev_hash.as_deref())
                ),
            );
        }

        let expected = compute_hash(row.hash_sebelumnya.as_deref(), row);
        if row.hash.as_slice() != expected.as_slice() {
            self.record_issue(
                row.id,
                AuditIssueKind::IsiBerubah,
                "isi baris tidak cocok dengan hash yang tersimpan".into(),
            );
        }

        if !self.started {
            self.id_awal = row.id;
        }
        self.started = true;
        self.prev_hash = Some(row.hash.clone());
        self.last_id = row.id;
        self.id_akhir = row.id;
        self.jumlah_baris += 1;
        Ok(())
    }

    pub fn finish(&mut self) -> Option<Vec<u8>> {
        self.skip_segments_before(None);
        self.prev_hash.clone()
    }

    fn skip_segments_before(&mut self, id: Option<i64>) {
        while self.seg_idx < self.segmen.len()
            && id.is_none_or(|cur| self.segmen[self.seg_idx].id_akhir < cur)
        {
            let s = self.segmen[self.seg_idx].clone();
            if self.started && s.id_awal <= self.last_id {
                self.record_issue(
                    s.id_awal,
                    AuditIssueKind::ArsipTidakCocok,
                    format!(
                        "segmen arsip {}-{} bertumpang tindih dengan baris {}",
                        s.id_awal, s.id_akhir, self.last_id
                    ),
                );
            } else if s.hash_masuk.as_deref() != self.prev_hash.as_deref() {
                self.record_issue(
                    s.id_awal,
                    AuditIssueKind::ArsipTidakCocok,
                    format!(
                        "segmen arsip {}-{} berawal dari {}, seharusnya {}",
                        s.id_awal,
                        s.id_akhir,
                        short_hex(s.hash_masuk.as_deref()),
                        short_hex(self.prev_hash.as_deref())
                    ),
                );
            }
            self.prev_hash = Some(s.hash_keluar);
            if s.id_akhir > self.last_id {
                self.last_id = s.id_akhir;
            }
            self.started = true;
            self.jumlah_segmen += 1;
            self.seg_idx += 1;
        }
    }

    fn record_issue(&mut self, id: i64, jenis: AuditIssueKind, keterangan: String) {
        self.jumlah_masalah += 1;
        if self.masalah.len() < MAX_ISSUES_RECORDED {
            self.masalah.push(AuditIssue {
                id,
                jenis,
                keterangan,
            });
        }
    }
}

fn short_hex(bytes: Option<&[u8]>) -> String {
    match bytes {
        None => "kosong".into(),
        Some(b) => {
            let s = hex::encode(b);
            if s.len() > 12 {
                format!("{}…", &s[..12])
            } else {
                s
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn make_row(id: i64, prev: Option<Vec<u8>>, aksi: &str) -> AuditLogRow {
        let mut r = AuditLogRow {
            id,
            waktu: Utc.with_ymd_and_hms(2026, 12, 20, 10, 0, id as u32).unwrap(),
            kode: Some("AUTH_LOGIN".into()),
            aktor_nama: Some("Admin".into()),
            aktor_email: Some("admin@garda.id".into()),
            aktor_peran: Some("ADMIN_SISTEM".into()),
            aksi: aksi.into(),
            entitas: "pengguna".into(),
            entitas_id: "u-1".into(),
            hasil: "BERHASIL".into(),
            ip: Some("127.0.0.1".into()),
            user_agent: None,
            correlation_id: Some("req-1".into()),
            sebelum: None,
            sesudah: None,
            metadata: None,
            hash_sebelumnya: prev.clone(),
            hash: Vec::new(),
        };
        r.hash = compute_hash(prev.as_deref(), &r).to_vec();
        r
    }

    #[test]
    fn verifier_accepts_valid_chain_and_catches_tampering_and_gaps() {
        let r1 = make_row(1, None, "LOGIN");
        let r2 = make_row(2, Some(r1.hash.clone()), "UPDATE_ROLE");
        let r3 = make_row(3, Some(r2.hash.clone()), "LOGOUT");

        let mut ok_v = AuditVerifier::new(vec![]);
        ok_v.verify_row(&r1).unwrap();
        ok_v.verify_row(&r2).unwrap();
        ok_v.verify_row(&r3).unwrap();
        assert_eq!(ok_v.jumlah_baris, 3);
        assert_eq!(ok_v.jumlah_masalah, 0);
        assert_eq!(ok_v.finish().as_deref(), Some(r3.hash.as_slice()));

        // Tampered row content -> ISI_BERUBAH.
        let mut tampered = r2.clone();
        tampered.aksi = "DELETE_ALL".into();
        let mut v2 = AuditVerifier::new(vec![]);
        v2.verify_row(&r1).unwrap();
        v2.verify_row(&tampered).unwrap();
        v2.verify_row(&r3).unwrap();
        assert_eq!(v2.jumlah_masalah, 1);
        assert_eq!(v2.masalah[0].jenis, AuditIssueKind::IsiBerubah);

        // Missing link (r2 deleted) -> RANTAI_PUTUS on r3.
        let mut v3 = AuditVerifier::new(vec![]);
        v3.verify_row(&r1).unwrap();
        v3.verify_row(&r3).unwrap();
        assert_eq!(v3.jumlah_masalah, 1);
        assert_eq!(v3.masalah[0].jenis, AuditIssueKind::RantaiPutus);
    }
}
