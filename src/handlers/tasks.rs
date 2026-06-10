use axum::{extract::State, Json};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    errors::AppError,
    middleware::auth::AuthUser,
    models::task::{AssignTasksRequest, CreateTaskRequest, TaskResponse},
    services::cache_service,
    AppStateImpl,
};

// ─── Create Task ──────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, ToSchema)]
pub struct CreateTaskResponse {
    pub id: Uuid,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub created_by: String,
    pub message: String,
}

/// POST /tasks — Create a new task (Admin only)
#[utoipa::path(
    post,
    path = "/tasks",
    request_body = CreateTaskRequest,
    responses(
        (status = 201, description = "Task created", body = CreateTaskResponse),
        (status = 403, description = "Forbidden: Admin only"),
        (status = 401, description = "Unauthorized"),
    ),
    security(("bearer_auth" = [])),
    tag = "Tasks"
)]
pub async fn create_task(
    State(state): State<AppStateImpl>,
    auth_user: AuthUser,
    Json(body): Json<CreateTaskRequest>,
) -> Result<(axum::http::StatusCode, Json<CreateTaskResponse>), AppError> {
    // Role check: Admin only
    if !auth_user.is_admin() {
        return Err(AppError::Forbidden(
            "Only administrators can create tasks".to_string(),
        ));
    }

    let priority = body.priority.as_deref().unwrap_or("medium");
    // Validate priority value
    match priority {
        "high" | "medium" | "low" => {}
        _ => return Err(AppError::BadRequest("Priority must be 'high', 'medium', or 'low'".to_string())),
    }

    let task_id = Uuid::new_v4();
    let row = sqlx::query_as::<_, (Uuid, String, String, String)>(
        "INSERT INTO tasks (id, title, description, priority, created_by_id) VALUES ($1, $2, $3, $4, $5) RETURNING id, title, status, priority"
    )
    .bind(task_id)
    .bind(&body.title)
    .bind(&body.description)
    .bind(priority)
    .bind(auth_user.user_id)
    .fetch_one(&state.db)
    .await?;

    let (id, title, status, task_priority) = row;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(CreateTaskResponse {
            id,
            title,
            status,
            priority: task_priority,
            created_by: auth_user.email.clone(),
            message: "Task created successfully".to_string(),
        }),
    ))
}

// ─── Assign Tasks ─────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, ToSchema)]
pub struct AssignTasksResponse {
    pub assigned_count: usize,
    pub task_ids: Vec<Uuid>,
    pub assigned_to: String,
    pub message: String,
}

/// POST /tasks/assign — Assign tasks to a user (Admin only)
#[utoipa::path(
    post,
    path = "/tasks/assign",
    request_body = AssignTasksRequest,
    responses(
        (status = 200, description = "Tasks assigned", body = AssignTasksResponse),
        (status = 403, description = "Forbidden: Admin only"),
        (status = 404, description = "Target user not found"),
        (status = 401, description = "Unauthorized"),
    ),
    security(("bearer_auth" = [])),
    tag = "Tasks"
)]
pub async fn assign_tasks(
    State(state): State<AppStateImpl>,
    auth_user: AuthUser,
    Json(body): Json<AssignTasksRequest>,
) -> Result<Json<AssignTasksResponse>, AppError> {
    // Role check: Admin only
    if !auth_user.is_admin() {
        return Err(AppError::Forbidden(
            "Only administrators can assign tasks".to_string(),
        ));
    }

    // Verify target user exists
    let target_user = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, email FROM users WHERE id = $1"
    )
    .bind(body.assigned_to_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("User {} not found", body.assigned_to_id)))?;

    let (_, target_email) = target_user;

    // Assign each task
    let mut assigned_count = 0usize;
    for task_id in &body.task_ids {
        let result = sqlx::query(
            "UPDATE tasks SET assigned_to_id = $1, updated_at = NOW() WHERE id = $2 RETURNING id"
        )
        .bind(body.assigned_to_id)
        .bind(task_id)
        .execute(&state.db)
        .await?;

        if result.rows_affected() > 0 {
            assigned_count += 1;
        }
    }

    // Invalidate cache for the target user after assignment
    cache_service::invalidate_cache(&state.cache, body.assigned_to_id);

    Ok(Json(AssignTasksResponse {
        assigned_count,
        task_ids: body.task_ids.clone(),
        assigned_to: target_email,
        message: format!("{} task(s) assigned successfully", assigned_count),
    }))
}

// ─── View My Tasks ────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, ToSchema)]
pub struct UserInfo {
    pub email: String,
    pub role: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TaskSummary {
    pub total_assigned_tasks: usize,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CacheInfo {
    pub hit: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ViewMyTasksResponse {
    pub user: UserInfo,
    pub tasks: Vec<TaskResponse>,
    pub summary: TaskSummary,
    pub cache: CacheInfo,
}

/// GET /tasks/view-my-tasks — Get tasks assigned to the current user (cached)
#[utoipa::path(
    get,
    path = "/tasks/view-my-tasks",
    responses(
        (status = 200, description = "Assigned tasks with cache metadata", body = ViewMyTasksResponse),
        (status = 401, description = "Unauthorized"),
    ),
    security(("bearer_auth" = [])),
    tag = "Tasks"
)]
pub async fn view_my_tasks(
    State(state): State<AppStateImpl>,
    auth_user: AuthUser,
) -> Result<Json<ViewMyTasksResponse>, AppError> {
    let cache_ttl = 300u64; // 5-minute cache TTL

    // Check cache first
    if let Some(cached_tasks) =
        cache_service::get_cached(&state.cache, auth_user.user_id, cache_ttl)
    {
        tracing::info!("✅ [CACHE HIT] user={}", auth_user.user_id);
        let total = cached_tasks.len();
        return Ok(Json(ViewMyTasksResponse {
            user: UserInfo {
                email: auth_user.email.clone(),
                role: auth_user.role.clone(),
            },
            tasks: cached_tasks,
            summary: TaskSummary {
                total_assigned_tasks: total,
            },
            cache: CacheInfo { hit: true },
        }));
    }

    tracing::info!("🔍 [CACHE MISS] user={} — loading from DB", auth_user.user_id);

    // Load from DB with a join to get assigned_to email
    let rows = sqlx::query_as::<_, (Uuid, String, String, String, Option<String>)>(
        r#"
        SELECT
            t.id,
            t.title,
            t.status,
            t.priority,
            u.email AS assigned_to_email
        FROM tasks t
        LEFT JOIN users u ON u.id = t.assigned_to_id
        WHERE t.assigned_to_id = $1
        ORDER BY t.created_at ASC
        "#
    )
    .bind(auth_user.user_id)
    .fetch_all(&state.db)
    .await?;

    let tasks: Vec<TaskResponse> = rows
        .into_iter()
        .map(|(id, title, status, priority, assigned_to)| TaskResponse {
            id,
            title,
            status,
            priority,
            assigned_to,
        })
        .collect();

    // Store in cache
    cache_service::set_cache(&state.cache, auth_user.user_id, tasks.clone());

    let total = tasks.len();
    Ok(Json(ViewMyTasksResponse {
        user: UserInfo {
            email: auth_user.email.clone(),
            role: auth_user.role.clone(),
        },
        tasks,
        summary: TaskSummary {
            total_assigned_tasks: total,
        },
        cache: CacheInfo { hit: false },
    }))
}
