use axum::{extract::State, Json};
use chrono::{Duration, Utc};
use uuid::Uuid;

use crate::{
    errors::AppError,
    models::challenge::{LoginRequest, LoginResponse, Verify2faRequest, Verify2faResponse},
    services::{auth_service, email_service},
    AppStateImpl,
};

/// POST /auth/login
/// Validates email+password, creates a 2FA challenge, sends OTP email.
/// Returns login_challenge_id (NOT a JWT).
#[utoipa::path(
    post,
    path = "/auth/login",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "2FA challenge created", body = LoginResponse),
        (status = 401, description = "Invalid credentials"),
    ),
    tag = "Authentication"
)]
pub async fn login(
    State(state): State<AppStateImpl>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, AppError> {
    let pool = &state.db;

    // 1. Look up user by email
    let user = sqlx::query_as::<_, (uuid::Uuid, String, String, String)>(
        "SELECT id, email, hashed_password, role FROM users WHERE email = $1"
    )
    .bind(&body.email)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Invalid email or password".to_string()))?;

    let (user_id, user_email, hashed_password, _role) = user;

    // 2. Verify password
    let valid = auth_service::verify_password(&body.password, &hashed_password)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    if !valid {
        return Err(AppError::Unauthorized("Invalid email or password".to_string()));
    }

    // 3. Generate OTP and hash it
    let otp = auth_service::generate_otp();
    let hashed_code = auth_service::hash_otp(&otp);
    let expires_at = Utc::now() + Duration::seconds(state.config.otp_expiry_seconds);

    // 4. Store login challenge (hashed OTP, not plain text)
    // Generate UUID in Rust since there's no server-side default
    let challenge_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO login_challenges (id, user_id, hashed_code, expires_at) VALUES ($1, $2, $3, $4)"
    )
    .bind(challenge_id)
    .bind(user_id)
    .bind(&hashed_code)
    .bind(expires_at)
    .execute(pool)
    .await?;

    // 5. Send OTP email (logs to console + email_logs table)
    email_service::send_otp_email(pool, &user_email, &otp)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok(Json(LoginResponse {
        login_challenge_id: challenge_id,
        message: "A verification code has been sent to your email. Use GET /dev/email-logs/latest to retrieve the code.".to_string(),
    }))
}

/// POST /auth/verify-2fa
/// Verifies the OTP code and returns a JWT access token.
#[utoipa::path(
    post,
    path = "/auth/verify-2fa",
    request_body = Verify2faRequest,
    responses(
        (status = 200, description = "JWT token issued", body = Verify2faResponse),
        (status = 401, description = "Invalid, expired, or already-used code"),
    ),
    tag = "Authentication"
)]
pub async fn verify_2fa(
    State(state): State<AppStateImpl>,
    Json(body): Json<Verify2faRequest>,
) -> Result<Json<Verify2faResponse>, AppError> {
    let pool = &state.db;

    // 1. Fetch the challenge
    let challenge = sqlx::query_as::<_, (uuid::Uuid, uuid::Uuid, String, chrono::DateTime<chrono::Utc>, bool)>(
        "SELECT id, user_id, hashed_code, expires_at, used FROM login_challenges WHERE id = $1"
    )
    .bind(body.login_challenge_id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Invalid challenge ID".to_string()))?;

    let (challenge_id, user_id, hashed_code, expires_at, used) = challenge;

    // 2. Check if already used
    if used {
        return Err(AppError::Unauthorized(
            "This verification code has already been used".to_string(),
        ));
    }

    // 3. Check expiry
    if Utc::now() > expires_at {
        return Err(AppError::Unauthorized(
            "Verification code has expired".to_string(),
        ));
    }

    // 4. Verify the code (compare SHA-256 hashes)
    let provided_hash = auth_service::hash_otp(&body.code);
    if provided_hash != hashed_code {
        return Err(AppError::Unauthorized(
            "Invalid verification code".to_string(),
        ));
    }

    // 5. Mark challenge as used (one-time use enforcement)
    sqlx::query("UPDATE login_challenges SET used = TRUE WHERE id = $1")
        .bind(challenge_id)
        .execute(pool)
        .await?;

    // 6. Fetch user for JWT claims
    let user = sqlx::query_as::<_, (uuid::Uuid, String, String)>(
        "SELECT id, email, role FROM users WHERE id = $1"
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    let (uid, email, role) = user;

    // 7. Sign and return JWT
    let token = auth_service::sign_jwt(
        uid,
        &email,
        &role,
        &state.config.jwt_secret,
        state.config.jwt_expiry_seconds,
    )
    .map_err(|e| AppError::Internal(e.to_string()))?;

    Ok(Json(Verify2faResponse {
        access_token: token,
        token_type: "Bearer".to_string(),
    }))
}
