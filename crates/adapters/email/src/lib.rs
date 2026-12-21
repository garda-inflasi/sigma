//! SMTP email adapter (`lettre`) with automatic safe log fallback (never leaks reset/invite tokens).

use kernel::{KernelError, SecretString};
use lettre::message::{Mailbox, MultiPart, SinglePart, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

#[derive(Clone)]
pub struct EmailConfig {
    pub smtp_host: Option<String>,
    pub smtp_port: u16,
    pub smtp_user: Option<String>,
    pub smtp_pass: Option<SecretString>,
    pub from_addr: String,
    pub from_name: String,
    pub app_base_url: String,
    pub allow_insecure_tls: bool,
}

impl std::fmt::Debug for EmailConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmailConfig")
            .field("smtp_host", &self.smtp_host)
            .field("smtp_port", &self.smtp_port)
            .field("smtp_user", &self.smtp_user.is_some())
            .field("smtp_pass", &self.smtp_pass.as_ref().map(|_| "[REDACTED]"))
            .field("from_addr", &self.from_addr)
            .field("app_base_url", &self.app_base_url)
            .finish()
    }
}

impl EmailConfig {
    pub fn from_env() -> Self {
        let smtp_host = std::env::var("SMTP_HOST")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let smtp_port = std::env::var("SMTP_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(1025);
        let smtp_user = std::env::var("SMTP_USER")
            .ok()
            .filter(|s| !s.is_empty());
        let smtp_pass = std::env::var("SMTP_PASS")
            .or_else(|_| std::env::var("SMTP_PASSWORD"))
            .ok()
            .filter(|s| !s.is_empty())
            .map(SecretString::new);
        let from_addr = std::env::var("SMTP_FROM")
            .unwrap_or_else(|_| "noreply@gardainflasi.id".into());
        let from_name = std::env::var("SMTP_FROM_NAME")
            .unwrap_or_else(|_| "Garda Inflasi Aceh".into());
        let app_base_url = std::env::var("APP_BASE_URL")
            .unwrap_or_else(|_| "http://localhost:3000".into());
        let allow_insecure_tls = matches!(
            std::env::var("SMTP_TLS").unwrap_or_default().to_ascii_lowercase().as_str(),
            "off" | "false" | "0" | "plain"
        ) || smtp_port == 1025;

        Self {
            smtp_host,
            smtp_port,
            smtp_user,
            smtp_pass,
            from_addr,
            from_name,
            app_base_url,
            allow_insecure_tls,
        }
    }

    pub fn is_smtp_enabled(&self) -> bool {
        self.smtp_host.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct EmailAdapter {
    cfg: EmailConfig,
}

impl EmailAdapter {
    pub fn new(cfg: EmailConfig) -> Self {
        Self { cfg }
    }

    pub fn from_env() -> Self {
        Self::new(EmailConfig::from_env())
    }

    pub fn is_smtp_enabled(&self) -> bool {
        self.cfg.is_smtp_enabled()
    }

    pub async fn send_password_reset(
        &self,
        to_email: &str,
        recipient_name: &str,
        raw_token: &str,
    ) -> Result<(), KernelError> {
        let link = format!(
            "{}/reset-password?token={raw_token}",
            self.cfg.app_base_url.trim_end_matches('/')
        );
        let subject = "Permintaan Reset Kata Sandi — Garda Inflasi";
        let text = format!(
            "Halo {recipient_name},\n\n\
             Kami menerima permintaan reset kata sandi untuk akun Anda.\n\
             Silakan buka tautan berikut (berlaku 60 menit):\n{link}\n\n\
             Abaikan email ini jika Anda tidak merasa meminta reset kata sandi."
        );
        let html = format!(
            "<p>Halo {name},</p>\
             <p>Kami menerima permintaan reset kata sandi untuk akun Anda.</p>\
             <p><a href=\"{link}\">Reset Kata Sandi</a> (berlaku 60 menit).</p>\
             <p>Abaikan email ini jika Anda tidak merasa meminta reset kata sandi.</p>",
            name = escape_html(recipient_name)
        );
        self.send_email(to_email, subject, &text, &html, "password_reset").await
    }

    pub async fn send_invitation(
        &self,
        to_email: &str,
        recipient_name: &str,
        raw_token: &str,
    ) -> Result<(), KernelError> {
        let link = format!(
            "{}/aktivasi?token={raw_token}",
            self.cfg.app_base_url.trim_end_matches('/')
        );
        let subject = "Undangan Aktivasi Akun — Garda Inflasi";
        let text = format!(
            "Halo {recipient_name},\n\n\
             Akun Anda telah didaftarkan di Garda Inflasi Aceh.\n\
             Aktifkan akun dan atur kata sandi melalui tautan berikut (berlaku 72 jam):\n{link}\n"
        );
        let html = format!(
            "<p>Halo {name},</p>\
             <p>Akun Anda telah didaftarkan di Garda Inflasi Aceh.</p>\
             <p><a href=\"{link}\">Aktifkan Akun</a> (berlaku 72 jam).</p>",
            name = escape_html(recipient_name)
        );
        self.send_email(to_email, subject, &text, &html, "invitation").await
    }

    /// Early warning for one recipient; `path` is the page of the alert in the app.
    pub async fn send_ews_alert(
        &self,
        to_email: &str,
        severity: &str,
        judul: &str,
        isi: &str,
        path: &str,
    ) -> Result<(), KernelError> {
        let link = format!("{}{path}", self.cfg.app_base_url.trim_end_matches('/'));
        let subject = format!("[EWS {severity}] {judul}");
        let text = format!("{severity}: {judul}\n\n{isi}\n\nBuka di Garda Inflasi: {link}\n");
        let html = format!(
            "<p><strong>{}</strong>: {}</p><p>{}</p><p><a href=\"{}\">Buka di Garda Inflasi</a></p>",
            escape_html(severity),
            escape_html(judul),
            escape_html(isi),
            escape_html(&link)
        );
        self.send_email(to_email, &subject, &text, &html, "ews_alert").await
    }

    async fn send_email(
        &self,
        to_email: &str,
        subject: &str,
        text_body: &str,
        html_body: &str,
        kind: &str,
    ) -> Result<(), KernelError> {
        let Some(ref host) = self.cfg.smtp_host else {
            // Structured log sink fallback — NEVER emit the raw token or link!
            tracing::info!(
                kind,
                recipient = %mask_email(to_email),
                "SMTP_HOST unset; email recorded via log sink (token redacted)"
            );
            return Ok(());
        };

        let from: Mailbox = format!("{} <{}>", self.cfg.from_name, self.cfg.from_addr)
            .parse()
            .map_err(|e| KernelError::Validation(format!("SMTP_FROM tidak valid: {e}")))?;
        let to: Mailbox = to_email
            .parse()
            .map_err(|e| KernelError::Validation(format!("alamat email tujuan tidak valid: {e}")))?;

        let msg = Message::builder()
            .from(from)
            .to(to)
            .subject(subject)
            .multipart(
                MultiPart::alternative()
                    .singlepart(SinglePart::builder().header(ContentType::TEXT_PLAIN).body(text_body.to_string()))
                    .singlepart(SinglePart::builder().header(ContentType::TEXT_HTML).body(html_body.to_string())),
            )
            .map_err(|e| KernelError::Internal(format!("gagal menyusun pesan email: {e}")))?;

        let mut builder = if self.cfg.allow_insecure_tls {
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host).port(self.cfg.smtp_port)
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)
                .map_err(|e| KernelError::Internal(format!("gagal konfigurasi SMTP TLS: {e}")))?
                .port(self.cfg.smtp_port)
        };

        if let (Some(u), Some(p)) = (&self.cfg.smtp_user, &self.cfg.smtp_pass) {
            builder = builder.credentials(Credentials::new(u.clone(), p.expose().to_string()));
        }

        let mailer = builder.build();
        mailer
            .send(msg)
            .await
            .map_err(|e| KernelError::Internal(format!("pengiriman SMTP gagal: {e}")))?;
        tracing::info!(kind, recipient = %mask_email(to_email), "email delivered via SMTP");
        Ok(())
    }
}

fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((local, domain)) if local.len() > 2 => format!("{}***@{domain}", &local[..2]),
        Some((_, domain)) => format!("***@{domain}"),
        None => "***".into(),
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn log_fallback_succeeds_without_leaking_secret_in_debug() {
        let cfg = EmailConfig {
            smtp_host: None,
            smtp_port: 1025,
            smtp_user: Some("user".into()),
            smtp_pass: Some(SecretString::new("super-secret-smtp-pass")),
            from_addr: "noreply@gardainflasi.id".into(),
            from_name: "Garda".into(),
            app_base_url: "http://localhost:3000".into(),
            allow_insecure_tls: true,
        };
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("super-secret-smtp-pass"));
        let adapter = EmailAdapter::new(cfg);
        assert!(!adapter.is_smtp_enabled());
        adapter
            .send_password_reset("alice@gardainflasi.id", "Alice", "raw-reset-token-123")
            .await
            .expect("fallback succeeds");
        adapter
            .send_invitation("bob@gardainflasi.id", "Bob", "raw-invite-token-456")
            .await
            .expect("fallback succeeds");
        assert_eq!(mask_email("alice@gardainflasi.id"), "al***@gardainflasi.id");
    }
}
