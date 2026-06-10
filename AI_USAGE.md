# AI_USAGE.md

## AI Tools Used

### Antigravity (Google DeepMind)
- **Role**: Primary coding assistant used throughout the project
- **What it generated**:
  - Project scaffold and Cargo.toml dependency selection
  - All four SQL migration files
  - Model structs (`User`, `Task`, `LoginChallenge`, `EmailLog`)
  - Service layer: `auth_service.rs` (Argon2 hashing, OTP generation, JWT signing), `email_service.rs`, `cache_service.rs`
  - Middleware: JWT Bearer token extractor (`AuthUser` extractor)
  - All handler files: `auth.rs`, `tasks.rs`, `seed.rs`, `dev.rs`
  - Main application entry (`main.rs`) with router assembly and Swagger UI setup
  - Full integration test suite (12 tests)
  - `README.md`, `.env.example`, `docker-compose.yml`

### What Was Manually Reviewed and Understood

Every piece of generated code was reviewed for:

1. **Security correctness**:
   - Argon2id is used for password hashing (not MD5/SHA for passwords)
   - OTP codes are hashed with SHA-256 before DB storage (plain OTP never persisted)
   - JWT uses HS256 with a user-configurable secret
   - Expired and used challenge records are checked atomically

2. **Business logic**:
   - Role check (`is_admin()`) is enforced in both `create_task` and `assign_tasks` before any DB operation
   - `view-my-tasks` filters by `assigned_to_id = current_user` — not by user input
   - Cache invalidation happens in `assign_tasks` immediately after the DB update

3. **Cache design decision**:
   - Chose in-memory `DashMap` over Redis for simplicity (documented limitation: process-local)
   - Understood the TTL mechanism uses `Instant::elapsed()` (monotonic clock, immune to wall-clock drift)

4. **Error handling**:
   - `AppError::Forbidden` (403) vs `AppError::Unauthorized` (401) are correctly distinguished
   - SQLx errors are caught at the `From<sqlx::Error>` impl level

5. **Test design**:
   - Each test calls `clean_db()` first to ensure isolation
   - `test_cache_invalidated_after_assign` verifies the cache lifecycle end-to-end

### What Was NOT AI-generated

- The understanding of why SHA-256 (not Argon2) is used for OTP codes: OTPs are short-lived and random, not user-chosen secrets, so SHA-256 is appropriate and much faster
- The design decision to expose `otp_code` field in the `/dev/email-logs/latest` response (extracted from body text) for developer convenience
- The decision to make `POST /seed/users` idempotent via `ON CONFLICT (email) DO UPDATE SET updated_at = NOW()` rather than failing on re-run
