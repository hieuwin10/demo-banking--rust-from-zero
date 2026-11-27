use axum::http::HeaderMap;
use chrono::Utc;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    db::AppState,
    error::AppResult,
    models::{AuditLogView, AuditVerifyResponse},
};

/// Trích xuất IP client từ HTTP header (mặc định `127.0.0.1` nếu gọi nội bộ / test).
pub fn extract_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .or_else(|| headers.get("x-real-ip"))
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("127.0.0.1")
        .to_string()
}

pub fn compute_entry_hash(
    prev_hash: &str,
    actor_id: Option<i64>,
    action: &str,
    target_type: &str,
    target_id: &str,
    payload_json: &str,
    created_at: &str,
) -> String {
    let raw = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        prev_hash,
        actor_id.unwrap_or(0),
        action,
        target_type,
        target_id,
        payload_json,
        created_at
    );
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

/// Ghi một bản ghi Audit Log bất biến với chuỗi hash SHA-256 liên kết bản ghi liền trước.
pub async fn record_audit(
    state: &AppState,
    actor_id: Option<i64>,
    actor_username: &str,
    action: &str,
    target_type: &str,
    target_id: impl ToString,
    ip_address: &str,
    payload: Value,
) -> AppResult<()> {
    let _guard = state.audit_lock.lock().await;

    let prev_hash: String =
        sqlx::query_scalar("SELECT entry_hash FROM audit_logs ORDER BY id DESC LIMIT 1")
            .fetch_optional(&state.pool)
            .await?
            .unwrap_or_else(|| "GENESIS".to_string());

    let target_id_str = target_id.to_string();
    let payload_json = payload.to_string();
    let created_at = Utc::now().to_rfc3339();
    let entry_hash = compute_entry_hash(
        &prev_hash,
        actor_id,
        action,
        target_type,
        &target_id_str,
        &payload_json,
        &created_at,
    );

    sqlx::query(
        r#"
        INSERT INTO audit_logs
            (actor_id, actor_username, action, target_type, target_id, ip_address, payload_json, prev_hash, entry_hash, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(actor_id)
    .bind(actor_username)
    .bind(action)
    .bind(target_type)
    .bind(&target_id_str)
    .bind(ip_address)
    .bind(&payload_json)
    .bind(&prev_hash)
    .bind(&entry_hash)
    .bind(&created_at)
    .execute(&state.pool)
    .await?;

    Ok(())
}

pub async fn list_audit_logs(
    state: &AppState,
    action_filter: Option<&str>,
    username_filter: Option<&str>,
    limit: i64,
) -> AppResult<Vec<AuditLogView>> {
    let clamped_limit = limit.clamp(1, 500);
    let action_like = action_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_uppercase());
    let user_like = username_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s));

    let rows: Vec<AuditLogView> = sqlx::query_as(
        r#"
        SELECT id, actor_id, actor_username, action, target_type, target_id,
               ip_address, payload_json, prev_hash, entry_hash, created_at
        FROM audit_logs
        WHERE (? IS NULL OR action = ?)
          AND (? IS NULL OR actor_username LIKE ?)
        ORDER BY id DESC
        LIMIT ?
        "#,
    )
    .bind(&action_like)
    .bind(&action_like)
    .bind(&user_like)
    .bind(&user_like)
    .bind(clamped_limit)
    .fetch_all(&state.pool)
    .await?;

    Ok(rows)
}

/// Duyệt toàn bộ bảng `audit_logs` theo thứ tự thời gian (`id ASC`) để xác minh chuỗi hash SHA-256.
pub async fn verify_audit_chain(state: &AppState) -> AppResult<AuditVerifyResponse> {
    let rows: Vec<AuditLogView> = sqlx::query_as(
        r#"
        SELECT id, actor_id, actor_username, action, target_type, target_id,
               ip_address, payload_json, prev_hash, entry_hash, created_at
        FROM audit_logs
        ORDER BY id ASC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    let total_entries = rows.len();
    let mut expected_prev = "GENESIS".to_string();

    for row in rows {
        let computed = compute_entry_hash(
            &expected_prev,
            row.actor_id,
            &row.action,
            &row.target_type,
            &row.target_id,
            &row.payload_json,
            &row.created_at,
        );

        if row.prev_hash != expected_prev || row.entry_hash != computed {
            return Ok(AuditVerifyResponse {
                valid: false,
                total_entries,
                broken_at_id: Some(row.id),
                message: format!(
                    "CẢNH BÁO: Chuỗi hash SHA-256 bị sai lệch tại bản ghi #{} (hành động: {})",
                    row.id, row.action
                ),
            });
        }

        expected_prev = row.entry_hash;
    }

    Ok(AuditVerifyResponse {
        valid: true,
        total_entries,
        broken_at_id: None,
        message: format!(
            "Toàn vẹn 100%: {} bản ghi Audit Log khớp chuỗi SHA-256 liên hoàn",
            total_entries
        ),
    })
}
