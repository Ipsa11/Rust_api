use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Instant;
use uuid::Uuid;

use crate::models::task::TaskResponse;

/// A cached response for the view-my-tasks endpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedTaskData {
    pub tasks: Vec<TaskResponse>,
    #[serde(skip)]
    pub inserted_at: Option<Instant>,
}

impl CachedTaskData {
    pub fn new(tasks: Vec<TaskResponse>) -> Self {
        Self {
            tasks,
            inserted_at: Some(Instant::now()),
        }
    }

    pub fn is_expired(&self, ttl_seconds: u64) -> bool {
        match self.inserted_at {
            Some(t) => t.elapsed().as_secs() >= ttl_seconds,
            None => true,
        }
    }
}

/// In-memory cache keyed by user UUID
/// Limitation: process-local; not shared across instances.
/// For multi-instance deployments, replace with Redis.
pub type TaskCache = Arc<DashMap<Uuid, CachedTaskData>>;

pub fn new_cache() -> TaskCache {
    Arc::new(DashMap::new())
}

/// Retrieve cached task data for a user (returns None if missing or expired)
pub fn get_cached(cache: &TaskCache, user_id: Uuid, ttl_seconds: u64) -> Option<Vec<TaskResponse>> {
    if let Some(entry) = cache.get(&user_id) {
        if !entry.is_expired(ttl_seconds) {
            return Some(entry.tasks.clone());
        }
    }
    // Entry missing or expired — remove stale entry
    cache.remove(&user_id);
    None
}

/// Store task data in cache for a user
pub fn set_cache(cache: &TaskCache, user_id: Uuid, tasks: Vec<TaskResponse>) {
    cache.insert(user_id, CachedTaskData::new(tasks));
}

/// Invalidate cache entry for a specific user (call after task assignment changes)
pub fn invalidate_cache(cache: &TaskCache, user_id: Uuid) {
    cache.remove(&user_id);
    tracing::info!("🗑️  [CACHE] Invalidated cache for user {}", user_id);
}
