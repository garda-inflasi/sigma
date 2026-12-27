//! Meaning of an error answer of FCM.

use std::time::Duration;

use notifikasi::application::ports::outbound::GalatPush;
use serde_json::Value;

/// Only a verdict on the token itself makes a phone be forgotten: a mistake in the message or the project would
/// otherwise remove every phone.
pub(crate) fn galat(status: u16, tunggu: Option<Duration>, isi: &[u8]) -> GalatPush {
    let json: Value = serde_json::from_slice(isi).unwrap_or_default();
    let rincian = json["error"]["details"].as_array().map_or(&[][..], Vec::as_slice);
    let kode = rincian
        .iter()
        .find_map(|d| d["errorCode"].as_str())
        .unwrap_or_default();
    let is_token_salah = rincian
        .iter()
        .filter_map(|d| d["fieldViolations"].as_array())
        .flatten()
        .any(|v| v["field"] == "message.token");
    match (status, kode) {
        (_, "UNREGISTERED" | "SENDER_ID_MISMATCH") => GalatPush::TokenMati,
        (400, _) if is_token_salah => GalatPush::TokenMati,
        (400, _) => GalatPush::Tetap("FCM menolak isi pesan: HTTP 400".into()),
        _ => GalatPush::Sementara {
            sebab: format!("FCM menjawab HTTP {status}"),
            tunggu,
        },
    }
}
