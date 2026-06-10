use sqlx::PgPool;
use std::sync::Arc;
use task_api::{create_router, AppStateImpl, config::AppConfig, services::cache_service::new_cache};

pub async fn setup_test_app() -> (axum_test::TestServer, PgPool) {
    dotenvy::dotenv().ok();

    let config = AppConfig::from_env().expect("Failed to load config");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .connect(&config.database_url)
        .await
        .expect("Failed to connect to test database");

    // Run migrations
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("Failed to run migrations");

    let state = AppStateImpl {
        db: pool.clone(),
        config: Arc::new(config),
        cache: new_cache(),
    };

    let app = create_router(state);
    let server = axum_test::TestServer::new(app).expect("Failed to create test server");
    (server, pool)
}

pub async fn clean_db(pool: &PgPool) {
    sqlx::query!("DELETE FROM login_challenges").execute(pool).await.ok();
    sqlx::query!("DELETE FROM email_logs").execute(pool).await.ok();
    sqlx::query!("DELETE FROM tasks").execute(pool).await.ok();
    sqlx::query!("DELETE FROM users").execute(pool).await.ok();
}
