use std::collections::BTreeSet;

use sqlx::{FromRow, SqlitePool};

use crate::{
    auth::hash_password,
    error::{AppError, AppResult},
    models::{
        CreateStaffRequest, PermissionItem, RolePermissionsPayload, StaffView, UpdateStaffRequest,
    },
    services::banking::now_iso,
};

#[derive(FromRow)]
struct UserOverrideRow {
    permission_code: String,
    granted: i64,
}

#[derive(FromRow)]
struct StaffRow {
    id: i64,
    username: String,
    full_name: String,
    role: String,
    branch_id: i64,
    branch_name: String,
    is_active: i64,
    failed_login_attempts: i64,
    locked_until: Option<String>,
    created_at: String,
}

/// Tính tập quyền hiệu lực của một user = `role_permissions(role)` +/- `user_permissions(user_id)`.
pub async fn get_effective_permissions(
    pool: &SqlitePool,
    user_id: i64,
    role: &str,
) -> AppResult<Vec<String>> {
    let role_perms: Vec<String> = sqlx::query_scalar(
        "SELECT permission_code FROM role_permissions WHERE role = ? ORDER BY permission_code ASC",
    )
    .bind(role)
    .fetch_all(pool)
    .await?;

    let mut set: BTreeSet<String> = role_perms.into_iter().collect();

    let overrides: Vec<UserOverrideRow> = sqlx::query_as(
        "SELECT permission_code, granted FROM user_permissions WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    for ov in overrides {
        if ov.granted != 0 {
            set.insert(ov.permission_code);
        } else {
            set.remove(&ov.permission_code);
        }
    }

    Ok(set.into_iter().collect())
}

pub async fn list_permissions(pool: &SqlitePool) -> AppResult<Vec<PermissionItem>> {
    let rows: Vec<PermissionItem> = sqlx::query_as(
        "SELECT code, group_name, description FROM permissions ORDER BY group_name ASC, code ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn get_role_permissions(
    pool: &SqlitePool,
    role: &str,
) -> AppResult<RolePermissionsPayload> {
    let normalized = role.trim().to_uppercase();
    if !matches!(normalized.as_str(), "ADMIN" | "MAKER" | "CHECKER" | "CUSTOMER") {
        return Err(AppError::BadRequest(format!(
            "Vai trò '{}' không hợp lệ",
            role
        )));
    }
    let permissions: Vec<String> = sqlx::query_scalar(
        "SELECT permission_code FROM role_permissions WHERE role = ? ORDER BY permission_code ASC",
    )
    .bind(&normalized)
    .fetch_all(pool)
    .await?;

    Ok(RolePermissionsPayload {
        role: normalized,
        permissions,
    })
}

pub async fn update_role_permissions(
    pool: &SqlitePool,
    role: &str,
    permissions: Vec<String>,
) -> AppResult<RolePermissionsPayload> {
    let normalized = role.trim().to_uppercase();
    if !matches!(normalized.as_str(), "ADMIN" | "MAKER" | "CHECKER" | "CUSTOMER") {
        return Err(AppError::BadRequest(format!(
            "Vai trò '{}' không hợp lệ",
            role
        )));
    }

    let valid_codes: BTreeSet<String> =
        sqlx::query_scalar::<_, String>("SELECT code FROM permissions")
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();

    let mut clean_perms = BTreeSet::new();
    for p in permissions {
        let code = p.trim().to_string();
        if !valid_codes.contains(&code) {
            return Err(AppError::BadRequest(format!(
                "Mã quyền '{}' không tồn tại",
                code
            )));
        }
        clean_perms.insert(code);
    }

    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM role_permissions WHERE role = ?")
        .bind(&normalized)
        .execute(&mut *tx)
        .await?;

    for code in &clean_perms {
        sqlx::query("INSERT INTO role_permissions (role, permission_code) VALUES (?, ?)")
            .bind(&normalized)
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    Ok(RolePermissionsPayload {
        role: normalized,
        permissions: clean_perms.into_iter().collect(),
    })
}

pub async fn list_staff(pool: &SqlitePool) -> AppResult<Vec<StaffView>> {
    let rows: Vec<StaffRow> = sqlx::query_as(
        r#"
        SELECT u.id, u.username, u.full_name, u.role, u.branch_id, b.name AS branch_name,
               u.is_active, u.failed_login_attempts, u.locked_until, u.created_at
        FROM users u
        JOIN branches b ON b.id = u.branch_id
        WHERE u.role IN ('ADMIN', 'MAKER', 'CHECKER')
        ORDER BY u.id ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut result = Vec::with_capacity(rows.len());
    for r in rows {
        let permissions = get_effective_permissions(pool, r.id, &r.role).await?;
        result.push(StaffView {
            id: r.id,
            username: r.username,
            full_name: r.full_name,
            role: r.role,
            branch_id: r.branch_id,
            branch_name: r.branch_name,
            is_active: r.is_active != 0,
            failed_login_attempts: r.failed_login_attempts,
            locked_until: r.locked_until,
            permissions,
            created_at: r.created_at,
        });
    }
    Ok(result)
}

pub async fn fetch_staff_by_id(pool: &SqlitePool, id: i64) -> AppResult<StaffView> {
    let row: StaffRow = sqlx::query_as(
        r#"
        SELECT u.id, u.username, u.full_name, u.role, u.branch_id, b.name AS branch_name,
               u.is_active, u.failed_login_attempts, u.locked_until, u.created_at
        FROM users u
        JOIN branches b ON b.id = u.branch_id
        WHERE u.id = ?
        "#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy nhân viên #{}", id)))?;

    let permissions = get_effective_permissions(pool, row.id, &row.role).await?;
    Ok(StaffView {
        id: row.id,
        username: row.username,
        full_name: row.full_name,
        role: row.role,
        branch_id: row.branch_id,
        branch_name: row.branch_name,
        is_active: row.is_active != 0,
        failed_login_attempts: row.failed_login_attempts,
        locked_until: row.locked_until,
        permissions,
        created_at: row.created_at,
    })
}

pub async fn unlock_user(pool: &SqlitePool, id: i64) -> AppResult<StaffView> {
    let res = sqlx::query(
        "UPDATE users SET failed_login_attempts = 0, locked_until = NULL WHERE id = ?",
    )
    .bind(id)
    .execute(pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!(
            "Không tìm thấy người dùng #{}",
            id
        )));
    }
    fetch_staff_by_id(pool, id).await
}

pub async fn create_staff(pool: &SqlitePool, req: CreateStaffRequest) -> AppResult<StaffView> {
    let username = req.username.trim().to_string();
    if username.is_empty() || req.password.is_empty() || req.full_name.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Tên đăng nhập, mật khẩu và họ tên không được để trống".into(),
        ));
    }

    let role = req.role.trim().to_uppercase();
    if !matches!(role.as_str(), "ADMIN" | "MAKER" | "CHECKER") {
        return Err(AppError::BadRequest(
            "Vai trò nhân viên phải là ADMIN, MAKER hoặc CHECKER".into(),
        ));
    }

    let branch_exists: Option<i64> = sqlx::query_scalar("SELECT id FROM branches WHERE id = ?")
        .bind(req.branch_id)
        .fetch_optional(pool)
        .await?;
    if branch_exists.is_none() {
        return Err(AppError::NotFound(format!(
            "Không tìm thấy chi nhánh #{}",
            req.branch_id
        )));
    }

    let pw_hash = hash_password(&req.password);
    let created_at = now_iso();

    let id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO users (username, password_hash, full_name, role, branch_id, customer_id, is_active, created_at)
        VALUES (?, ?, ?, ?, ?, NULL, 1, ?)
        RETURNING id
        "#,
    )
    .bind(&username)
    .bind(&pw_hash)
    .bind(req.full_name.trim())
    .bind(&role)
    .bind(req.branch_id)
    .bind(&created_at)
    .fetch_one(pool)
    .await?;

    fetch_staff_by_id(pool, id).await
}

pub async fn update_staff(
    pool: &SqlitePool,
    id: i64,
    req: UpdateStaffRequest,
) -> AppResult<StaffView> {
    let current = fetch_staff_by_id(pool, id).await?;

    let new_full_name = req
        .full_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(current.full_name);

    let new_role = match req.role {
        Some(r) => {
            let upper = r.trim().to_uppercase();
            if !matches!(upper.as_str(), "ADMIN" | "MAKER" | "CHECKER") {
                return Err(AppError::BadRequest(
                    "Vai trò nhân viên phải là ADMIN, MAKER hoặc CHECKER".into(),
                ));
            }
            upper
        }
        None => current.role,
    };

    let new_branch_id = match req.branch_id {
        Some(bid) => {
            let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM branches WHERE id = ?")
                .bind(bid)
                .fetch_optional(pool)
                .await?;
            if exists.is_none() {
                return Err(AppError::NotFound(format!(
                    "Không tìm thấy chi nhánh #{}",
                    bid
                )));
            }
            bid
        }
        None => current.branch_id,
    };

    let new_is_active = req.is_active.unwrap_or(current.is_active);

    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE users SET full_name = ?, role = ?, branch_id = ?, is_active = ? WHERE id = ?",
    )
    .bind(&new_full_name)
    .bind(&new_role)
    .bind(new_branch_id)
    .bind(if new_is_active { 1_i64 } else { 0_i64 })
    .bind(id)
    .execute(&mut *tx)
    .await?;

    if !new_is_active {
        // Thu hồi ngay toàn bộ phiên đăng nhập khi vô hiệu hóa tài khoản
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }

    if let Some(overrides) = req.permission_overrides {
        let valid_codes: BTreeSet<String> =
            sqlx::query_scalar::<_, String>("SELECT code FROM permissions")
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .collect();

        for ov in overrides {
            if !valid_codes.contains(&ov.code) {
                return Err(AppError::BadRequest(format!(
                    "Mã quyền '{}' không tồn tại",
                    ov.code
                )));
            }
            sqlx::query(
                r#"
                INSERT INTO user_permissions (user_id, permission_code, granted)
                VALUES (?, ?, ?)
                ON CONFLICT(user_id, permission_code) DO UPDATE SET granted = excluded.granted
                "#,
            )
            .bind(id)
            .bind(&ov.code)
            .bind(if ov.granted { 1_i64 } else { 0_i64 })
            .execute(&mut *tx)
            .await?;
        }
    }

    tx.commit().await?;
    fetch_staff_by_id(pool, id).await
}
