mod common;

use serde_json::{json, Value};

async fn full_login(server: &axum_test::TestServer, email: &str, password: &str) -> String {
    // Login
    let res = server
        .post("/auth/login")
        .json(&json!({ "email": email, "password": password }))
        .await;
    res.assert_status_ok();
    let body: Value = res.json();
    let challenge_id = body["login_challenge_id"].as_str().unwrap().to_string();

    // Get OTP
    let log_res = server.get("/dev/email-logs/latest").await;
    log_res.assert_status_ok();
    let log_body: Value = log_res.json();
    let otp = log_body["otp_code"].as_str().unwrap().to_string();

    // Verify 2FA
    let verify_res = server
        .post("/auth/verify-2fa")
        .json(&json!({ "login_challenge_id": challenge_id, "code": otp }))
        .await;
    verify_res.assert_status_ok();
    let verify_body: Value = verify_res.json();
    verify_body["access_token"].as_str().unwrap().to_string()
}

async fn create_task(server: &axum_test::TestServer, token: &str, title: &str, priority: &str) -> String {
    let res = server
        .post("/tasks")
        .add_header("Authorization", &format!("Bearer {}", token))
        .json(&json!({ "title": title, "priority": priority }))
        .await;
    res.assert_status(axum::http::StatusCode::CREATED);
    let body: Value = res.json();
    body["id"].as_str().unwrap().to_string()
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn test_admin_can_create_5_tasks() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    server.post("/seed/users").await.assert_status_ok();

    let admin_token = full_login(&server, "admin@example.com", "Admin@123!").await;

    let priorities = ["high", "high", "medium", "medium", "low"];
    let mut ids = vec![];
    for (i, priority) in priorities.iter().enumerate() {
        let id = create_task(&server, &admin_token, &format!("Task {}", i + 1), priority).await;
        ids.push(id);
    }
    assert_eq!(ids.len(), 5, "Should have created exactly 5 tasks");
}

#[tokio::test]
async fn test_admin_can_assign_3_tasks_to_james() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    let res: Value = server.post("/seed/users").await.json();
    let james_id = res["james_bond_id"].as_str().unwrap().to_string();

    let admin_token = full_login(&server, "admin@example.com", "Admin@123!").await;

    // Create 5 tasks
    let mut task_ids = vec![];
    let priorities = ["high", "medium", "low", "medium", "high"];
    for (i, priority) in priorities.iter().enumerate() {
        let id = create_task(&server, &admin_token, &format!("Task {}", i + 1), priority).await;
        task_ids.push(id);
    }

    // Assign exactly 3 to James Bond
    let assign_res = server
        .post("/tasks/assign")
        .add_header("Authorization", &format!("Bearer {}", admin_token))
        .json(&json!({
            "task_ids": &task_ids[..3],
            "assigned_to_id": james_id
        }))
        .await;
    assign_res.assert_status_ok();
    let assign_body: Value = assign_res.json();
    assert_eq!(assign_body["assigned_count"].as_u64().unwrap(), 3);
}

#[tokio::test]
async fn test_james_bond_cannot_create_task() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    server.post("/seed/users").await.assert_status_ok();

    let james_token = full_login(&server, "jamesbond@example.com", "Bond@007!").await;

    let res = server
        .post("/tasks")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .json(&json!({ "title": "Unauthorized Task", "priority": "high" }))
        .await;

    res.assert_status(axum::http::StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_james_bond_sees_exactly_3_tasks() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    let seed_res: Value = server.post("/seed/users").await.json();
    let james_id = seed_res["james_bond_id"].as_str().unwrap().to_string();

    let admin_token = full_login(&server, "admin@example.com", "Admin@123!").await;

    // Create 5 tasks
    let mut task_ids = vec![];
    let tasks = [
        ("Infiltrate the base", "high"),
        ("Decode the cipher", "medium"),
        ("Extract the asset", "low"),
        ("Write mission report", "medium"),
        ("Return to HQ", "high"),
    ];
    for (title, priority) in tasks.iter() {
        let id = create_task(&server, &admin_token, title, priority).await;
        task_ids.push(id);
    }

    // Assign exactly 3 to James Bond
    server
        .post("/tasks/assign")
        .add_header("Authorization", &format!("Bearer {}", admin_token))
        .json(&json!({
            "task_ids": &task_ids[..3],
            "assigned_to_id": james_id
        }))
        .await
        .assert_status_ok();

    // Login as James Bond
    let james_token = full_login(&server, "jamesbond@example.com", "Bond@007!").await;

    // Call view-my-tasks
    let res = server
        .get("/tasks/view-my-tasks")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .await;
    res.assert_status_ok();

    let body: Value = res.json();
    let tasks_arr = body["tasks"].as_array().unwrap();
    assert_eq!(tasks_arr.len(), 3, "James Bond should see exactly 3 tasks");

    // Verify user info
    assert_eq!(body["user"]["email"].as_str().unwrap(), "jamesbond@example.com");
    assert_eq!(body["user"]["role"].as_str().unwrap(), "staff");

    // Verify summary
    assert_eq!(body["summary"]["total_assigned_tasks"].as_u64().unwrap(), 3);

    // First call: cache.hit should be false
    assert_eq!(body["cache"]["hit"].as_bool().unwrap(), false, "First call cache.hit must be false");
}

#[tokio::test]
async fn test_view_my_tasks_cache_hit_true_on_second_call() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    let seed_res: Value = server.post("/seed/users").await.json();
    let james_id = seed_res["james_bond_id"].as_str().unwrap().to_string();

    let admin_token = full_login(&server, "admin@example.com", "Admin@123!").await;

    // Create 5 tasks
    let mut task_ids = vec![];
    let tasks = [
        ("Task Alpha", "high"),
        ("Task Beta", "medium"),
        ("Task Gamma", "low"),
        ("Task Delta", "medium"),
        ("Task Epsilon", "high"),
    ];
    for (title, priority) in tasks.iter() {
        let id = create_task(&server, &admin_token, title, priority).await;
        task_ids.push(id);
    }

    // Assign 3
    server
        .post("/tasks/assign")
        .add_header("Authorization", &format!("Bearer {}", admin_token))
        .json(&json!({
            "task_ids": &task_ids[..3],
            "assigned_to_id": james_id
        }))
        .await
        .assert_status_ok();

    let james_token = full_login(&server, "jamesbond@example.com", "Bond@007!").await;

    // First call — cache.hit = false
    let first = server
        .get("/tasks/view-my-tasks")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .await;
    first.assert_status_ok();
    let first_body: Value = first.json();
    assert_eq!(
        first_body["cache"]["hit"].as_bool().unwrap(),
        false,
        "First call cache.hit must be false"
    );

    // Second call — cache.hit = true
    let second = server
        .get("/tasks/view-my-tasks")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .await;
    second.assert_status_ok();
    let second_body: Value = second.json();
    assert_eq!(
        second_body["cache"]["hit"].as_bool().unwrap(),
        true,
        "Second call cache.hit must be true"
    );

    // Data should be identical
    assert_eq!(first_body["tasks"], second_body["tasks"]);
}

#[tokio::test]
async fn test_cache_invalidated_after_assign() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    let seed_res: Value = server.post("/seed/users").await.json();
    let james_id = seed_res["james_bond_id"].as_str().unwrap().to_string();

    let admin_token = full_login(&server, "admin@example.com", "Admin@123!").await;

    // Create 5 tasks
    let mut task_ids = vec![];
    for i in 0..5 {
        let id = create_task(&server, &admin_token, &format!("Invalidation Task {}", i), "medium").await;
        task_ids.push(id);
    }

    // Assign 2 initially
    server
        .post("/tasks/assign")
        .add_header("Authorization", &format!("Bearer {}", admin_token))
        .json(&json!({ "task_ids": &task_ids[..2], "assigned_to_id": james_id }))
        .await
        .assert_status_ok();

    let james_token = full_login(&server, "jamesbond@example.com", "Bond@007!").await;

    // Warm the cache (first call)
    let warm = server
        .get("/tasks/view-my-tasks")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .await;
    warm.assert_status_ok();
    let warm_body: Value = warm.json();
    assert_eq!(warm_body["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(warm_body["cache"]["hit"].as_bool().unwrap(), false);

    // Second call — should hit cache
    let cached = server
        .get("/tasks/view-my-tasks")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .await;
    let cached_body: Value = cached.json();
    assert_eq!(cached_body["cache"]["hit"].as_bool().unwrap(), true);

    // Admin assigns 1 more task to James Bond (invalidates cache)
    server
        .post("/tasks/assign")
        .add_header("Authorization", &format!("Bearer {}", admin_token))
        .json(&json!({ "task_ids": [&task_ids[2]], "assigned_to_id": james_id }))
        .await
        .assert_status_ok();

    // Call again — cache should be invalidated, cache.hit = false, 3 tasks now
    let after_invalidation = server
        .get("/tasks/view-my-tasks")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .await;
    after_invalidation.assert_status_ok();
    let after_body: Value = after_invalidation.json();
    assert_eq!(
        after_body["cache"]["hit"].as_bool().unwrap(),
        false,
        "Cache should be invalidated after new assignment"
    );
    assert_eq!(
        after_body["tasks"].as_array().unwrap().len(),
        3,
        "Should now see 3 tasks after invalidation"
    );
}

#[tokio::test]
async fn test_unauthenticated_cannot_access_tasks() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;

    // No auth header
    let res = server.get("/tasks/view-my-tasks").await;
    res.assert_status_unauthorized();

    let res2 = server
        .post("/tasks")
        .json(&json!({ "title": "Test", "priority": "high" }))
        .await;
    res2.assert_status_unauthorized();
}

#[tokio::test]
async fn test_staff_cannot_assign_tasks() {
    let (server, pool) = common::setup_test_app().await;
    common::clean_db(&pool).await;
    let seed_res: Value = server.post("/seed/users").await.json();
    let james_id = seed_res["james_bond_id"].as_str().unwrap().to_string();

    let james_token = full_login(&server, "jamesbond@example.com", "Bond@007!").await;

    let res = server
        .post("/tasks/assign")
        .add_header("Authorization", &format!("Bearer {}", james_token))
        .json(&json!({
            "task_ids": [],
            "assigned_to_id": james_id
        }))
        .await;
    res.assert_status(axum::http::StatusCode::FORBIDDEN);
}
