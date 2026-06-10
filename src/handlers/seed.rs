use axum::{extract::State, Json};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{errors::AppError, services::auth_service, AppStateImpl};

#[derive(Debug, Serialize, ToSchema)]
pub struct SeedResponse {
    pub message: String,
    pub admin_id: Uuid,
    pub james_bond_id: Uuid,
}

/// POST /seed/users — Create Admin and James Bond users (idempotent)
///
/// This endpoint is safe to call multiple times. If users already exist,
/// it will return their existing IDs without creating duplicates.
#[utoipa::path(
    post,
    path = "/seed/users",
    responses(
        (status = 200, description = "Users seeded successfully", body = SeedResponse),
    ),
    tag = "Development"
)]
pub async fn seed_users(
    State(state): State<AppStateImpl>,
) -> Result<Json<SeedResponse>, AppError> {
    let pool = &state.db;

    let admin_password = auth_service::hash_password("Admin@123!")
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let james_password = auth_service::hash_password("Bond@007!")
        .map_err(|e| AppError::Internal(e.to_string()))?;

    // Upsert Admin — generate UUID in Rust
    let admin_id = Uuid::new_v4();
    let actual_admin_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, full_name, email, hashed_password, role)
         VALUES ($1, 'Admin', 'admin@example.com', $2, 'admin')
         ON CONFLICT (email) DO UPDATE SET updated_at = NOW()
         RETURNING id"
    )
    .bind(admin_id)
    .bind(&admin_password)
    .fetch_one(pool)
    .await?;

    // Upsert James Bond — generate UUID in Rust
    let james_id = Uuid::new_v4();
    let actual_james_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, full_name, email, hashed_password, role)
         VALUES ($1, 'James Bond', 'jamesbond@example.com', $2, 'staff')
         ON CONFLICT (email) DO UPDATE SET updated_at = NOW()
         RETURNING id"
    )
    .bind(james_id)
    .bind(&james_password)
    .fetch_one(pool)
    .await?;

    tracing::info!(
        "✅ [SEED] Admin ({}) and James Bond ({}) seeded",
        actual_admin_id,
        actual_james_id
    );

    Ok(Json(SeedResponse {
        message: "Users seeded. Admin: admin@example.com / Admin@123! | James Bond: jamesbond@example.com / Bond@007!".to_string(),
        admin_id: actual_admin_id,
        james_bond_id: actual_james_id,
    }))
}
