mod config;
mod errors;
mod handlers;
mod middleware;
mod models;
mod services;

use axum::{
    routing::{get, post},
    Router,
};
use services::cache_service::{new_cache, TaskCache};
use sqlx::PgPool;
use std::sync::Arc;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use config::AppConfig;

// ─── Concrete AppState ────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct AppStateImpl {
    pub db: PgPool,
    pub config: Arc<AppConfig>,
    pub cache: TaskCache,
}

// ─── OpenAPI spec ─────────────────────────────────────────────────────────────

#[derive(OpenApi)]
#[openapi(
    paths(
        handlers::seed::seed_users,
        handlers::auth::login,
        handlers::auth::verify_2fa,
        handlers::dev::latest_email_log,
        handlers::tasks::create_task,
        handlers::tasks::assign_tasks,
        handlers::tasks::view_my_tasks,
    ),
    components(
        schemas(
            models::challenge::LoginRequest,
            models::challenge::LoginResponse,
            models::challenge::Verify2faRequest,
            models::challenge::Verify2faResponse,
            models::task::CreateTaskRequest,
            models::task::AssignTasksRequest,
            models::task::TaskResponse,
            models::email_log::EmailLog,
            handlers::seed::SeedResponse,
            handlers::tasks::CreateTaskResponse,
            handlers::tasks::AssignTasksResponse,
            handlers::tasks::ViewMyTasksResponse,
            handlers::tasks::UserInfo,
            handlers::tasks::TaskSummary,
            handlers::tasks::CacheInfo,
        )
    ),
    modifiers(&SecurityAddon),
    info(
        title = "Task Management API",
        version = "1.0.0",
        description = "Rust backend API with 2FA authentication, RBAC, task management, and caching."
    )
)]
struct ApiDoc;

struct SecurityAddon;

impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearer_auth",
                utoipa::openapi::security::SecurityScheme::Http(
                    utoipa::openapi::security::HttpBuilder::new()
                        .scheme(utoipa::openapi::security::HttpAuthScheme::Bearer)
                        .bearer_format("JWT")
                        .build(),
                ),
            );
        }
    }
}

// ─── Application router ───────────────────────────────────────────────────────

pub fn create_router(state: AppStateImpl) -> Router {
    let api_routes = Router::new()
        // Seed
        .route("/seed/users", post(handlers::seed::seed_users))
        // Auth
        .route("/auth/login", post(handlers::auth::login))
        .route("/auth/verify-2fa", post(handlers::auth::verify_2fa))
        // Dev
        .route("/dev/email-logs/latest", get(handlers::dev::latest_email_log))
        // Tasks
        .route("/tasks", post(handlers::tasks::create_task))
        .route("/tasks/assign", post(handlers::tasks::assign_tasks))
        .route("/tasks/view-my-tasks", get(handlers::tasks::view_my_tasks))
        .with_state(state);

    Router::new()
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .route("/health", get(health_check))
        .merge(api_routes)
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive())
}

async fn health_check() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({ "status": "ok", "service": "task-api" }))
}

// ─── Main ─────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize tracing
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "task_api=debug,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = AppConfig::from_env()?;
    tracing::info!("Connecting to database...");

    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;

    tracing::info!("Running migrations...");
    sqlx::migrate!("./migrations").run(&pool).await?;

    let state = AppStateImpl {
        db: pool,
        config: Arc::new(config.clone()),
        cache: new_cache(),
    };

    let addr = format!("{}:{}", config.server_host, config.server_port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    tracing::info!("🚀 Server running on http://{}", addr);
    tracing::info!("📚 Swagger UI available at http://{}/swagger-ui", addr);

    axum::serve(listener, create_router(state)).await?;
    Ok(())
}
