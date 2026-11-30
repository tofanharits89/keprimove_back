use crate::config::Config;
use lettre::{
    message::{header::ContentType, Mailbox},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};

pub struct EmailService;

impl EmailService {
    /// Sends an email verification link to the newly registered athlete.
    /// Returns Ok(true) if sent via SMTP, or Ok(false) if SMTP is not configured (link logged to console).
    pub async fn send_verification_email(
        config: &Config,
        to_email: &str,
        full_name: &str,
        verification_token: &str,
    ) -> Result<bool, String> {
        let verify_url = format!(
            "{}/verify-email?token={}",
            config.frontend_url.trim_end_matches('/'),
            urlencoding::encode(verification_token)
        );

        let (smtp_host, smtp_user, smtp_pass) = match (
            &config.smtp_host,
            &config.smtp_username,
            &config.smtp_password,
        ) {
            (Some(h), Some(u), Some(p)) => (h.clone(), u.clone(), p.clone()),
            _ => {
                tracing::warn!(
                    "SMTP credentials not configured in .env! Verification email was NOT sent to {}.",
                    to_email
                );
                tracing::info!(
                    "=== [DEV MODE] VERIFICATION LINK FOR {} ({}) ===\n{}\n================================================",
                    full_name,
                    to_email,
                    verify_url
                );
                return Ok(false);
            }
        };

        let from_mailbox: Mailbox = config
            .smtp_from
            .parse()
            .map_err(|e| format!("Invalid SMTP_FROM address: {}", e))?;

        let to_mailbox: Mailbox = format!("{} <{}>", full_name, to_email)
            .parse()
            .or_else(|_| to_email.parse())
            .map_err(|e| format!("Invalid recipient email address: {}", e))?;

        let html_body = format!(
            r#"
            <div style="font-family: Arial, sans-serif; max-width: 560px; margin: 0 auto; padding: 24px; border: 1px solid #e2e8f0; border-radius: 12px;">
                <h2 style="color: #0f172a; margin-bottom: 8px;">Selamat Datang di KepriMove, {name}!</h2>
                <p style="color: #475569; font-size: 14px; line-height: 1.6;">
                    Terima kasih telah mendaftar sebagai peserta di <strong>KepriMove</strong>.
                    Untuk mengaktifkan akun Anda dan mulai masuk ke dashboard, silakan klik tombol verifikasi di bawah ini:
                </p>
                <div style="margin: 28px 0; text-align: center;">
                    <a href="{url}" style="background-color: #FC4C02; color: #ffffff; padding: 12px 24px; text-decoration: none; border-radius: 8px; font-weight: bold; display: inline-block;">
                        Verifikasi Email Saya
                    </a>
                </div>
                <p style="color: #64748b; font-size: 12px; line-height: 1.5;">
                    Atau salin dan tempel tautan berikut ke browser Anda:<br/>
                    <a href="{url}" style="color: #FC4C02;">{url}</a>
                </p>
                <hr style="border: none; border-top: 1px solid #e2e8f0; margin: 20px 0;" />
                <p style="color: #94a3b8; font-size: 11px;">
                    Jika Anda tidak merasa mendaftar di KepriMove, abaikan email ini.
                </p>
            </div>
            "#,
            name = full_name,
            url = verify_url
        );

        let email = Message::builder()
            .from(from_mailbox)
            .to(to_mailbox)
            .subject("Verifikasi Email Akun KepriMove Anda")
            .header(ContentType::TEXT_HTML)
            .body(html_body)
            .map_err(|e| format!("Failed to build email message: {}", e))?;

        let creds = Credentials::new(smtp_user, smtp_pass);

        let mailer = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp_host)
            .map_err(|e| format!("Failed to create SMTP transport: {}", e))?
            .port(config.smtp_port)
            .credentials(creds)
            .build();

        mailer
            .send(email)
            .await
            .map_err(|e| format!("Failed to send verification email via SMTP: {}", e))?;

        tracing::info!("Verification email sent successfully to {}", to_email);
        Ok(true)
    }
}
