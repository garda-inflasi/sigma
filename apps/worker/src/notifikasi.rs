//! Delivery of queued early warning notifications (`ews_notifikasi`) by Web Push and email.
//!
//! A channel that is not configured on this server is recorded as `DICATAT` instead of being retried. Push
//! subscriptions the push service no longer knows (`404`/`410`) are deleted by the adapter.

use std::sync::OnceLock;

use async_trait::async_trait;
use chrono::Duration;
use email_adapter::EmailAdapter;
use kernel::KernelError;
use postgres_primary::{HasilKirim, PesanEws, PgOps0510};
use serde_json::{Value, json};
use webpush::{PushOutcome, PushSubscription, PushSubscriptionStore, WebPushAdapter};

const BATCH: i64 = 50;
/// Longer than a whole batch can take, so a second worker never sends the same row.
const SEWA_MENIT: i64 = 10;

struct Pengirim {
    push: WebPushAdapter,
    email: EmailAdapter,
}

/// Channels come from the environment, which does not change while the worker runs.
fn pengirim() -> &'static Pengirim {
    static PENGIRIM: OnceLock<Pengirim> = OnceLock::new();
    PENGIRIM.get_or_init(|| Pengirim { push: WebPushAdapter::from_env(), email: EmailAdapter::from_env() })
}

struct Langganan<'a>(&'a PgOps0510);

#[async_trait]
impl PushSubscriptionStore for Langganan<'_> {
    async fn delete_expired_subscription(&self, endpoint: &str) -> Result<(), KernelError> {
        self.0.delete_expired_push_subscription(endpoint).await.map(|_| ())
    }
}

/// One round: claim what is due, send it, and store the outcome of each row.
pub async fn kirim_antrean(ops: &PgOps0510) -> Result<Value, KernelError> {
    let p = pengirim();
    kirim_dengan(ops, &p.push, &p.email).await
}

pub async fn kirim_dengan(ops: &PgOps0510, push: &WebPushAdapter, email: &EmailAdapter) -> Result<Value, KernelError> {
    let (mut terkirim, mut dicatat, mut diulang, mut gagal) = (0, 0, 0, 0);
    for pesan in ops.klaim_notifikasi_ews(BATCH, Duration::minutes(SEWA_MENIT)).await? {
        let hasil = match pesan.kanal.as_str() {
            "PUSH" => kirim_push(ops, push, &pesan).await,
            "EMAIL" => kirim_email(email, &pesan).await,
            lain => HasilKirim::Dicatat(format!("kanal {lain} belum punya pengirim")),
        };
        if let HasilKirim::Gagal(galat) = &hasil {
            tracing::warn!(notifikasi = pesan.id, kanal = %pesan.kanal, error = %galat, "notifikasi EWS gagal dikirim");
        }
        match ops.tandai_notifikasi_ews(&pesan, &hasil).await? {
            "TERKIRIM" => terkirim += 1,
            "DICATAT" => dicatat += 1,
            "GAGAL" => gagal += 1,
            _ => diulang += 1,
        }
    }
    Ok(json!({ "terkirim": terkirim, "dicatat": dicatat, "diulang": diulang, "gagal": gagal }))
}

fn tautan(alert_id: i64) -> String {
    format!("/ews?id={alert_id}")
}

/// Sent when at least one device of the user received it.
async fn kirim_push(ops: &PgOps0510, push: &WebPushAdapter, p: &PesanEws) -> HasilKirim {
    if !push.is_configured() {
        return HasilKirim::Dicatat("kunci VAPID belum dikonfigurasi; hanya dicatat".into());
    }
    let langganan = match ops.list_push_subscriptions(p.pengguna_id).await {
        Ok(v) => v,
        Err(e) => return HasilKirim::Gagal(e.to_string()),
    };
    let isi = json!({
        "title": format!("EWS {}: {}", p.severity, p.judul), "body": p.isi, "url": tautan(p.alert_id),
        "tag": p.alert_id.to_string(),
    })
    .to_string();
    let (mut sampai, mut galat) = (false, None);
    for (endpoint, p256dh, auth) in langganan {
        let sub = PushSubscription { endpoint, p256dh, auth };
        match push.send_to_subscription(&sub, isi.as_bytes(), &Langganan(ops)).await {
            PushOutcome::Delivered => sampai = true,
            PushOutcome::ExpiredRemoved => {}
            PushOutcome::Failed(e) => galat = Some(e),
        }
    }
    match (sampai, galat) {
        (true, _) => HasilKirim::Terkirim,
        (false, Some(e)) => HasilKirim::Gagal(e),
        (false, None) => HasilKirim::Dicatat("pengguna belum memiliki langganan push aktif".into()),
    }
}

async fn kirim_email(email: &EmailAdapter, p: &PesanEws) -> HasilKirim {
    if !email.is_smtp_enabled() {
        return HasilKirim::Dicatat("SMTP belum dikonfigurasi; hanya dicatat".into());
    }
    match email.send_ews_alert(&p.tujuan, &p.severity, &p.judul, &p.isi, &tautan(p.alert_id)).await {
        Ok(()) => HasilKirim::Terkirim,
        Err(e) => HasilKirim::Gagal(e.to_string()),
    }
}
