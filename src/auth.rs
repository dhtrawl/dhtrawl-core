use crate::oidc::AuthSession;
use sqlx::{PgPool, Row};
use std::env;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid username or password")]
    InvalidCredentials,
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("already exists")]
    Conflict,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

pub fn env_flag(name: &str) -> bool {
    matches!(
        env::var(name).ok().as_deref().map(|v| v.trim().to_ascii_lowercase()),
        Some(v) if v == "1" || v == "true" || v == "yes" || v == "on"
    )
}

pub async fn load_or_create_session_secret(pool: &PgPool, oidc_secret: Option<&[u8]>) -> Vec<u8> {
    if let Ok(secret) = env::var("AUTH_SESSION_SECRET") {
        if !secret.trim().is_empty() {
            return secret.into_bytes();
        }
    }
    if let Some(secret) = oidc_secret {
        return secret.to_vec();
    }
    if let Ok(Some(value)) = sqlx::query_scalar::<_, String>(
        "SELECT value FROM key_values WHERE key = 'auth.session_secret'",
    )
    .fetch_optional(pool)
    .await
    {
        if !value.trim().is_empty() {
            return value.into_bytes();
        }
    }
    let secret = format!(
        "{}{}",
        crate::protocol::id::Id::random(),
        crate::protocol::id::Id::random()
    );
    let _ = sqlx::query(
        "INSERT INTO key_values (key, value, created_at, updated_at) VALUES ('auth.session_secret', $1, now(), now()) ON CONFLICT (key) DO NOTHING",
    )
    .bind(&secret)
    .execute(pool)
    .await;
    secret.into_bytes()
}

pub async fn count_users(pool: &PgPool) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM auth_users")
        .fetch_one(pool)
        .await
        .unwrap_or(0)
}

fn validate_username(username: &str) -> Result<String, AuthError> {
    let trimmed = username.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AuthError::InvalidInput(
            "username length is invalid".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '+' | '-'))
    {
        return Err(AuthError::InvalidInput(
            "username contains invalid characters".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_password(password: &str) -> Result<(), AuthError> {
    if password.len() < 8 || password.len() > 72 {
        return Err(AuthError::InvalidInput(
            "password must be between 8 and 72 characters".to_string(),
        ));
    }
    Ok(())
}

async fn hash_password(password: String) -> Result<String, AuthError> {
    tokio::task::spawn_blocking(move || bcrypt::hash(password, bcrypt::DEFAULT_COST))
        .await
        .map_err(|_| AuthError::InvalidInput("password hash task failed".to_string()))?
        .map_err(|e| AuthError::InvalidInput(e.to_string()))
}

async fn verify_password(password: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || bcrypt::verify(password, &hash).unwrap_or(false))
        .await
        .unwrap_or(false)
}

fn role_valid(role: &str) -> bool {
    role == "admin" || role == "read_only"
}

pub async fn local_login(
    pool: &PgPool,
    username: &str,
    password: &str,
) -> Result<AuthSession, AuthError> {
    let username = username.trim().to_ascii_lowercase();
    if username.is_empty() || password.is_empty() {
        return Err(AuthError::InvalidCredentials);
    }
    let row = sqlx::query(
        "SELECT id::text AS id, username, password_hash, role, enabled FROM auth_users WHERE lower(username) = $1 LIMIT 1",
    )
    .bind(&username)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        // Keep a small timing difference guard; bcrypt verify against a fixed hash.
        let _ = verify_password(
            password.to_string(),
            "$2b$12$C6UzMDM.H6dfI/f/IKcEeO7Xh5qH1x1k8F8F8F8F8F8F8F8F8F8F8".to_string(),
        )
        .await;
        return Err(AuthError::InvalidCredentials);
    };
    let enabled: bool = row.try_get("enabled").unwrap_or(false);
    let hash: String = row.try_get("password_hash").unwrap_or_default();
    if !enabled || !verify_password(password.to_string(), hash).await {
        return Err(AuthError::InvalidCredentials);
    }
    let id: String = row.try_get("id").unwrap_or_default();
    let username: String = row.try_get("username").unwrap_or_default();
    let role: String = row
        .try_get("role")
        .unwrap_or_else(|_| "read_only".to_string());
    Ok(AuthSession {
        sub: id,
        username,
        role,
        auth_method: "password".to_string(),
    })
}

pub async fn create_user(
    pool: &PgPool,
    username: &str,
    password: &str,
    role: &str,
) -> Result<AuthSession, AuthError> {
    let username = validate_username(username)?;
    validate_password(password)?;
    if !role_valid(role) {
        return Err(AuthError::InvalidInput("invalid role".to_string()));
    }
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT id::text FROM auth_users WHERE lower(username) = lower($1) LIMIT 1",
    )
    .bind(&username)
    .fetch_optional(pool)
    .await?;
    if existing.is_some() {
        return Err(AuthError::Conflict);
    }
    let hash = hash_password(password.to_string()).await?;
    let row = sqlx::query(
        r#"INSERT INTO auth_users (username, password_hash, role, enabled, created_at, updated_at)
           VALUES ($1, $2, $3, true, now(), now())
           RETURNING id::text AS id, username, role"#,
    )
    .bind(&username)
    .bind(hash)
    .bind(role)
    .fetch_one(pool)
    .await?;
    Ok(AuthSession {
        sub: row.try_get("id")?,
        username: row.try_get("username")?,
        role: row.try_get("role")?,
        auth_method: "password".to_string(),
    })
}

pub async fn setup_initial_admin(
    pool: &PgPool,
    username: &str,
    password: &str,
) -> Result<AuthSession, AuthError> {
    if count_users(pool).await > 0 {
        return Err(AuthError::Conflict);
    }
    create_user(pool, username, password, "admin").await
}

pub async fn ensure_initial_admin(pool: &PgPool) -> Result<(), AuthError> {
    let username = env::var("AUTH_INITIAL_ADMIN_USERNAME")
        .or_else(|_| env::var("INITIAL_ADMIN_USERNAME"))
        .unwrap_or_default();
    let password = env::var("AUTH_INITIAL_ADMIN_PASSWORD")
        .or_else(|_| env::var("INITIAL_ADMIN_PASSWORD"))
        .unwrap_or_default();
    if username.trim().is_empty() || password.is_empty() {
        return Ok(());
    }
    if count_users(pool).await > 0 {
        return Ok(());
    }
    match create_user(pool, &username, &password, "admin").await {
        Ok(_) | Err(AuthError::Conflict) => Ok(()),
        Err(err) => Err(err),
    }
}

pub fn user_json_from_session(session: &AuthSession) -> serde_json::Value {
    let now = chrono::Utc::now().to_rfc3339();
    serde_json::json!({
        "id": session.sub,
        "username": session.username,
        "role": session.role,
        "enabled": true,
        "createdAt": now,
        "updatedAt": now
    })
}

pub async fn list_users(pool: &PgPool) -> Vec<serde_json::Value> {
    sqlx::query(
        "SELECT id::text AS id, username, role, enabled, created_at, updated_at FROM auth_users ORDER BY username",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default()
    .into_iter()
    .filter_map(|row| {
        let id: String = row.try_get("id").ok()?;
        let username: String = row.try_get("username").ok()?;
        let role: String = row.try_get("role").ok()?;
        let enabled: bool = row.try_get("enabled").ok()?;
        let created_at: chrono::DateTime<chrono::Utc> = row.try_get("created_at").ok()?;
        let updated_at: chrono::DateTime<chrono::Utc> = row.try_get("updated_at").ok()?;
        Some(serde_json::json!({
            "id": id,
            "username": username,
            "role": role,
            "enabled": enabled,
            "createdAt": created_at.to_rfc3339(),
            "updatedAt": updated_at.to_rfc3339()
        }))
    })
    .collect()
}
