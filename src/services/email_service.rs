use anyhow::Result;
use sqlx::PgPool;
use tracing::info;
use uuid::Uuid;

/// Send (log) an OTP email. In development this:
/// 1. Logs to console/tracing output
/// 2. Persists to the email_logs table for inspection via GET /dev/email-logs/latest
pub async fn send_otp_email(
    pool: &PgPool,
    recipient: &str,
    otp_code: &str,
) -> Result<()> {
    let subject = "Your Verification Code";
    let body = format!(
        "Hello,\n\nYour two-factor authentication code is: {}\n\nThis code expires in 5 minutes.\n\nDo not share this code with anyone.",
        otp_code
    );

    // Console log for easy dev retrieval
    info!(
        "📧 [EMAIL LOG] To: {} | Subject: {} | OTP Code: {}",
        recipient, subject, otp_code
    );

    // Persist to DB for /dev/email-logs/latest endpoint
    let log_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO email_logs (id, recipient, subject, body) VALUES ($1, $2, $3, $4)"
    )
    .bind(log_id)
    .bind(recipient)
    .bind(subject)
    .bind(&body)
    .execute(pool)
    .await?;

    Ok(())
}
