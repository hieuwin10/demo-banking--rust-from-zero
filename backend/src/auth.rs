use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    db::AppState,
    error::{AppError, AppResult},
    models::UserInfo,
    services::rbac::get_effective_permissions,
};

/// Băm mật khẩu kèm salt ngẫu nhiên (SHA-256) để không lưu plain-text trong DB.
pub fn hash_password(password: &str) -> String {
    let salt = Uuid::new_v4().simple().to_string();
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!("{}:{}", salt, digest)
}

/// Kiểm tra mật khẩu nhập vào với chuỗi `salt:hash` đã lưu.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let Some((salt, expected_hex)) = stored_hash.split_once(':') else {
        return false;
    };
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b":");
    hasher.update(password.as_bytes());
    let actual_hex = hex::encode(hasher.finalize());
    actual_hex == expected_hex
}

/// Extractor `AuthUser` (Phase 4): tự động đọc `Authorization: Bearer <token>`,
/// kiểm tra `is_active` và nạp tập quyền RBAC hiệu lực cho mỗi request.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub full_name: String,
    pub role: String,
    pub branch_id: i64,
    pub branch_name: String,
    pub customer_id: Option<i64>,
    pub is_active: bool,
    pub permissions: Vec<String>,
    pub token: String,
}

impl AuthUser {
    pub fn to_user_info(&self) -> UserInfo {
        UserInfo {
            id: self.id,
            username: self.username.clone(),
            full_name: self.full_name.clone(),
            role: self.role.clone(),
            branch_id: self.branch_id,
            branch_name: self.branch_name.clone(),
            customer_id: self.customer_id,
            is_active: self.is_active,
            permissions: self.permissions.clone(),
        }
    }

    pub fn is_customer(&self) -> bool {
        self.role == "CUSTOMER"
    }

    pub fn is_staff(&self) -> bool {
        matches!(self.role.as_str(), "ADMIN" | "MAKER" | "CHECKER")
    }

    pub fn has_permission(&self, code: &str) -> bool {
        self.permissions.iter().any(|p| p == code)
    }
}

#[derive(FromRow)]
struct SessionUserRow {
    id: i64,
    username: String,
    full_name: String,
    role: String,
    branch_id: i64,
    branch_name: String,
    customer_id: Option<i64>,
    is_active: i64,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                AppError::Unauthorized("Thiếu header Authorization: Bearer <token>".into())
            })?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| AppError::Unauthorized("Định dạng Bearer token không hợp lệ".into()))?;

        let row: Option<SessionUserRow> = sqlx::query_as(
            r#"
            SELECT u.id, u.username, u.full_name, u.role, u.branch_id, b.name AS branch_name,
                   u.customer_id, u.is_active
            FROM sessions s
            JOIN users u ON u.id = s.user_id
            JOIN branches b ON b.id = u.branch_id
            WHERE s.token = ?
            "#,
        )
        .bind(token)
        .fetch_optional(&state.pool)
        .await?;

        let user = row.ok_or_else(|| {
            AppError::Unauthorized("Phiên đăng nhập hết hạn hoặc không hợp lệ".into())
        })?;

        if user.is_active == 0 {
            return Err(AppError::Unauthorized(
                "Tài khoản đã bị vô hiệu hóa".into(),
            ));
        }

        let permissions = get_effective_permissions(&state.pool, user.id, &user.role).await?;

        Ok(AuthUser {
            id: user.id,
            username: user.username,
            full_name: user.full_name,
            role: user.role,
            branch_id: user.branch_id,
            branch_name: user.branch_name,
            customer_id: user.customer_id,
            is_active: user.is_active != 0,
            permissions,
            token: token.to_string(),
        })
    }
}

/// Kiểm tra phân quyền chi tiết theo mã quyền RBAC (`403 Forbidden` nếu thiếu).
pub fn require_permission(user: &AuthUser, permission_code: &str) -> AppResult<()> {
    if user.has_permission(permission_code) {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "Tài khoản '{}' (vai trò {}) không có quyền '{}'",
            user.username, user.role, permission_code
        )))
    }
}

pub fn require_any_permission(user: &AuthUser, codes: &[&str]) -> AppResult<()> {
    if codes.iter().any(|c| user.has_permission(c)) {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "Tài khoản '{}' (vai trò {}) không có quyền truy cập chức năng này",
            user.username, user.role
        )))
    }
}

/// Kiểm tra phân quyền theo vai trò (dùng bổ sung cho phân tách Staff vs Customer).
pub fn require_roles(user: &AuthUser, allowed: &[&str]) -> AppResult<()> {
    if allowed.contains(&user.role.as_str()) {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!(
            "Vai trò '{}' không có quyền thực hiện thao tác này",
            user.role
        )))
    }
}
