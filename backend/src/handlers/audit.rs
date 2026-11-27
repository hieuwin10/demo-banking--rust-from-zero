use axum::{
    Json,
    extract::{Query, State},
};

use crate::{
    auth::{AuthUser, require_permission},
    db::AppState,
    error::AppResult,
    models::{AuditLogView, AuditQueryParams, AuditVerifyResponse},
    services::audit::{list_audit_logs, verify_audit_chain},
};

/// GET /api/audit-logs?action=&username=&limit=100
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Query(params): Query<AuditQueryParams>,
) -> AppResult<Json<Vec<AuditLogView>>> {
    require_permission(&user, "audit.read")?;
    let rows = list_audit_logs(
        &state,
        params.action.as_deref(),
        params.username.as_deref(),
        params.limit.unwrap_or(100),
    )
    .await?;
    Ok(Json(rows))
}

/// GET /api/audit-logs/verify
pub async fn verify(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<AuditVerifyResponse>> {
    require_permission(&user, "audit.verify")?;
    let res = verify_audit_chain(&state).await?;
    Ok(Json(res))
}
