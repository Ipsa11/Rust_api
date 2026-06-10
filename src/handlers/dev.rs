use axum::{extract::State, Json};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{errors::AppError, AppStateImpl};

/// GET /dev/email-logs/latest — Retrieve the latest email log entry
///
/// Development-only endpoint. In production, this should be disabled or
/// protected. Use this to retrieve the OTP code during local testing.
#[utoipa::path(
    get,
    path = "/dev/email-logs/latest",
    responses(
        (status = 200, description = "Latest email log entry"),
        (status = 404, description = "No email logs found"),
    ),
    tag = "Development"
)]
pub async fn latest_email_log(
    State(state): State<AppStateImpl>,
) -> Result<Json<Value>, AppError> {
    let row = sqlx::query_as::<_, (Uuid, String, String, String, DateTime<Utc>)>(
        "SELECT id, recipient, subject, body, sent_at FROM email_logs ORDER BY sent_at DESC LIMIT 1"
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("No email logs found".to_string()))?;

    let (id, recipient, subject, body, sent_at) = row;

    // Extract OTP from body for easy consumption
    // Body format: "...Your two-factor authentication code is: 123456\n..."
    let otp_code = body
        .lines()
        .find(|line| line.contains("code is:"))
        .and_then(|line| line.split("code is:").nth(1))
        .map(|s| s.trim().to_string());

    Ok(Json(json!({
        "id": id,
        "recipient": recipient,
        "subject": subject,
        "body": body,
        "sent_at": sent_at,
        "otp_code": otp_code
    })))
}
