mod common;

use serde_json::{json, Value};

/// Helper: seed users and return (admin_id, james_id)
async fn seed_and_get_ids(server: &axum_test::TestServer) -> (String, String) {
    let res = server.post("/seed/users").await;
    res.assert_status_ok();
    let body: Value = res.json();
    (
        body["admin_id"].as_str().unwrap().to_string(),
        body["james_bond_id"].as_str().unwrap().to_string(),
    )
}

/// Helper: login and return login_challenge_id
async fn login(server: &axum_test::TestServer, email: &str, password: &str) -> String {
    let res = server
        .post("/auth/login")
        .json(&json!({ "email": email, "password": password }))
        .await;
    res.assert_status_ok();
    let body: Value = res.json();
    body["login_challenge_id"].as_str().unwrap().to_string()
}

/// Helper: get latest OTP from dev endpoint
async fn get_otp(server: &axum_test::TestServer) -> String {
    let res = server.get("/dev/email-logs/latest").await;
    res.assert_status_ok();
    let body: Value = res.json();
    body["otp_code"].as_str().unwrap().to_string()
}

/// Helper: verify 2FA and return JWT
async fn verify_2fa(server: &axum_test::TestServer, challenge_id: &str, otp: &str) -> String {
    let res = server
        .post("/auth/verify-2fa")
        .json(&json!({ "login_challenge_id": challenge_id, "code": otp }))
        .await;
    res.assert_status_ok();
    let body: Value = res.json();
    body["access_token"].as_str().unwrap().to_string()
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_seed_users() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;

    let res = server.post("/seed/users").await;
    res.assert_status_ok();
    let body: Value = res.json();
    assert!(body["admin_id"].is_string(), "admin_id should be present");
    assert!(body["james_bond_id"].is_string(), "james_bond_id should be present");

    // Idempotency: calling again should not fail
    let res2 = server.post("/seed/users").await;
    res2.assert_status_ok();
}

#[tokio::test]
async fn test_login_returns_challenge_not_jwt() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    seed_and_get_ids(&server).await;

    let res = server
        .post("/auth/login")
        .json(&json!({ "email": "admin@example.com", "password": "Admin@123!" }))
        .await;
    res.assert_status_ok();
    let body: Value = res.json();

    // Must NOT contain access_token
    assert!(body.get("access_token").is_none(), "Login must NOT return a JWT directly");
    // Must contain login_challenge_id
    assert!(body["login_challenge_id"].is_string(), "Login must return login_challenge_id");
}

#[tokio::test]
async fn test_login_wrong_password_rejected() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    seed_and_get_ids(&server).await;

    let res = server
        .post("/auth/login")
        .json(&json!({ "email": "admin@example.com", "password": "WrongPass!" }))
        .await;
    res.assert_status_unauthorized();
}

#[tokio::test]
async fn test_correct_2fa_returns_jwt() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    seed_and_get_ids(&server).await;

    let challenge_id = login(&server, "admin@example.com", "Admin@123!").await;
    let otp = get_otp(&server).await;
    let token = verify_2fa(&server, &challenge_id, &otp).await;

    assert!(!token.is_empty(), "JWT token should not be empty");
    // JWT format: three base64 parts separated by dots
    assert_eq!(token.split('.').count(), 3, "Token should be a valid JWT");
}

#[tokio::test]
async fn test_incorrect_2fa_rejected() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    seed_and_get_ids(&server).await;

    let challenge_id = login(&server, "admin@example.com", "Admin@123!").await;

    let res = server
        .post("/auth/verify-2fa")
        .json(&json!({ "login_challenge_id": challenge_id, "code": "000000" }))
        .await;
    res.assert_status_unauthorized();
}

#[tokio::test]
async fn test_reused_2fa_code_rejected() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    seed_and_get_ids(&server).await;

    let challenge_id = login(&server, "admin@example.com", "Admin@123!").await;
    let otp = get_otp(&server).await;

    // First use — should succeed
    verify_2fa(&server, &challenge_id, &otp).await;

    // Second use — should fail (one-time use)
    let res = server
        .post("/auth/verify-2fa")
        .json(&json!({ "login_challenge_id": challenge_id, "code": otp }))
        .await;
    res.assert_status_unauthorized();
}
