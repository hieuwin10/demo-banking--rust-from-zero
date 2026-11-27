use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::json;

use crate::{
    auth::{AuthUser, require_permission},
    db::AppState,
    error::AppResult,
    models::{
        CreateStaffRequest, PermissionItem, RolePermissionsPayload, StaffView,
        UpdateRolePermissionsRequest, UpdateStaffRequest,
    },
    services::{
        audit::{extract_ip, record_audit},
        rbac::{
            create_staff as create_staff_svc, get_role_permissions as get_role_perms_svc,
            list_permissions as list_perms_svc, list_staff as list_staff_svc,
            unlock_user as unlock_user_svc, update_role_permissions as update_role_perms_svc,
            update_staff as update_staff_svc,
        },
    },
};

/// GET /api/admin/staff
pub async fn list_staff(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<StaffView>>> {
    require_permission(&user, "staff.manage")?;
    let rows = list_staff_svc(&state.pool).await?;
    Ok(Json(rows))
}

/// POST /api/admin/staff
pub async fn create_staff(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(req): Json<CreateStaffRequest>,
) -> AppResult<Json<StaffView>> {
    require_permission(&user, "staff.manage")?;
    let created = create_staff_svc(&state.pool, req).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "STAFF_CREATE",
        "USER",
        created.id,
        &ip,
        json!({
            "username": created.username,
            "role": created.role,
            "branch_id": created.branch_id
        }),
    )
    .await?;

    Ok(Json(created))
}

/// PATCH /api/admin/staff/{id}
pub async fn update_staff(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UpdateStaffRequest>,
) -> AppResult<Json<StaffView>> {
    require_permission(&user, "staff.manage")?;
    let role_change = req.role.clone();
    let active_change = req.is_active;
    let updated = update_staff_svc(&state.pool, id, req).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "STAFF_UPDATE",
        "USER",
        updated.id,
        &ip,
        json!({
            "username": updated.username,
            "role": role_change.unwrap_or_else(|| updated.role.clone()),
            "is_active": active_change.unwrap_or(updated.is_active)
        }),
    )
    .await?;

    Ok(Json(updated))
}

/// GET /api/admin/permissions
pub async fn list_permissions(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<PermissionItem>>> {
    require_permission(&user, "staff.manage")?;
    let rows = list_perms_svc(&state.pool).await?;
    Ok(Json(rows))
}

/// GET /api/admin/roles/{role}/permissions
pub async fn get_role_permissions(
    State(state): State<AppState>,
    user: AuthUser,
    Path(role): Path<String>,
) -> AppResult<Json<RolePermissionsPayload>> {
    require_permission(&user, "staff.manage")?;
    let payload = get_role_perms_svc(&state.pool, &role).await?;
    Ok(Json(payload))
}

/// PUT /api/admin/roles/{role}/permissions
pub async fn update_role_permissions(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(role): Path<String>,
    Json(req): Json<UpdateRolePermissionsRequest>,
) -> AppResult<Json<RolePermissionsPayload>> {
    require_permission(&user, "staff.manage")?;
    let payload = update_role_perms_svc(&state.pool, &role, req.permissions).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "ROLE_PERMISSIONS_UPDATE",
        "ROLE",
        &payload.role,
        &ip,
        json!({ "permissions": payload.permissions }),
    )
    .await?;

    Ok(Json(payload))
}

/// POST /api/admin/users/{id}/unlock
pub async fn unlock_user(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Json<StaffView>> {
    require_permission(&user, "staff.manage")?;
    let unlocked = unlock_user_svc(&state.pool, id).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "USER_UNLOCK",
        "USER",
        id,
        &ip,
        json!({ "username": unlocked.username }),
    )
    .await?;

    Ok(Json(unlocked))
}
