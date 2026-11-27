use axum::{Json, extract::State, http::HeaderMap};
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{AuthUser, hash_password, verify_password},
    db::AppState,
    error::{AppError, AppResult},
    models::{
        ChangePasswordRequest, LoginRequest, LoginResponse, OtpRequestInput, OtpRequestResponse,
        OtpVerifyInput, OtpVerifyResponse, UserInfo,
    },
    services::{
        audit::{extract_ip, record_audit},
        banking::now_iso,
        rbac::get_effective_permissions,
    },
};

#[derive(FromRow)]
struct UserAuthRow {
    id: i64,
    username: String,
    password_hash: String,
    full_name: String,
    role: String,
    branch_id: i64,
    branch_name: String,
    customer_id: Option<i64>,
    is_active: i64,
    failed_login_attempts: i64,
    locked_until: Option<String>,
}

/// POST /api/auth/login
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LoginRequest>,
) -> AppResult<Json<LoginResponse>> {
    let row: Option<UserAuthRow> = sqlx::query_as(
        r#"
        SELECT u.id, u.username, u.password_hash, u.full_name, u.role, u.branch_id,
               b.name AS branch_name, u.customer_id, u.is_active,
               u.failed_login_attempts, u.locked_until
        FROM users u
        JOIN branches b ON b.id = u.branch_id
        WHERE u.username = ?
        "#,
    )
    .bind(req.username.trim())
    .fetch_optional(&state.pool)
    .await?;

    let user = row.ok_or_else(|| {
        AppError::Unauthorized("Tên đăng nhập hoặc mật khẩu không chính xác".into())
    })?;

    if user.is_active == 0 {
        return Err(AppError::Unauthorized(
            "Tài khoản đã bị vô hiệu hóa".into(),
        ));
    }

    if let Some(ref locked_str) = user.locked_until
        && let Ok(locked_dt) = DateTime::parse_from_rfc3339(locked_str)
        && locked_dt.with_timezone(&Utc) > Utc::now()
    {
        return Err(AppError::Unauthorized(
            "Tài khoản tạm khóa do nhập sai mật khẩu nhiều lần. Vui lòng thử lại sau 15 phút hoặc liên hệ Admin mở khóa.".into(),
        ));
    }

    if !verify_password(&req.password, &user.password_hash) {
        let next_attempts = user.failed_login_attempts + 1;
        if next_attempts >= 5 {
            let lock_until = (Utc::now() + Duration::minutes(15)).to_rfc3339();
            sqlx::query(
                "UPDATE users SET failed_login_attempts = ?, locked_until = ? WHERE id = ?",
            )
            .bind(next_attempts)
            .bind(&lock_until)
            .bind(user.id)
            .execute(&state.pool)
            .await?;
            return Err(AppError::Unauthorized(
                "Tài khoản tạm khóa 15 phút do nhập sai mật khẩu quá 5 lần.".into(),
            ));
        } else {
            sqlx::query("UPDATE users SET failed_login_attempts = ? WHERE id = ?")
                .bind(next_attempts)
                .bind(user.id)
                .execute(&state.pool)
                .await?;
            return Err(AppError::Unauthorized(
                "Tên đăng nhập hoặc mật khẩu không chính xác".into(),
            ));
        }
    }

    // Đăng nhập thành công: reset bộ đếm sai mật khẩu
    sqlx::query("UPDATE users SET failed_login_attempts = 0, locked_until = NULL WHERE id = ?")
        .bind(user.id)
        .execute(&state.pool)
        .await?;

    let token = Uuid::new_v4().to_string();
    let created_at = now_iso();

    sqlx::query("INSERT INTO sessions (token, user_id, created_at) VALUES (?, ?, ?)")
        .bind(&token)
        .bind(user.id)
        .bind(&created_at)
        .execute(&state.pool)
        .await?;

    let permissions = get_effective_permissions(&state.pool, user.id, &user.role).await?;
    let ip = extract_ip(&headers);

    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "AUTH_LOGIN",
        "SESSION",
        user.id,
        &ip,
        json!({ "role": user.role, "branch": user.branch_name }),
    )
    .await?;

    Ok(Json(LoginResponse {
        token,
        user: UserInfo {
            id: user.id,
            username: user.username,
            full_name: user.full_name,
            role: user.role,
            branch_id: user.branch_id,
            branch_name: user.branch_name,
            customer_id: user.customer_id,
            is_active: true,
            permissions,
        },
    }))
}

/// GET /api/auth/me
pub async fn me(user: AuthUser) -> AppResult<Json<UserInfo>> {
    Ok(Json(user.to_user_info()))
}

/// POST /api/auth/logout
pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
) -> AppResult<Json<Value>> {
    sqlx::query("DELETE FROM sessions WHERE token = ?")
        .bind(&user.token)
        .execute(&state.pool)
        .await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "AUTH_LOGOUT",
        "SESSION",
        user.id,
        &ip,
        json!({ "role": user.role }),
    )
    .await?;

    Ok(Json(json!({ "ok": true })))
}

/// POST /api/auth/change-password
pub async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: AuthUser,
    Json(req): Json<ChangePasswordRequest>,
) -> AppResult<Json<Value>> {
    if req.new_password.len() < 6 {
        return Err(AppError::BadRequest(
            "Mật khẩu mới phải có ít nhất 6 ký tự".into(),
        ));
    }

    let stored_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;

    if !verify_password(&req.old_password, &stored_hash) {
        return Err(AppError::BadRequest("Mật khẩu hiện tại không chính xác".into()));
    }

    let new_hash = hash_password(&req.new_password);
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(&new_hash)
        .bind(user.id)
        .execute(&state.pool)
        .await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "PASSWORD_CHANGE",
        "USER",
        user.id,
        &ip,
        json!({ "username": user.username }),
    )
    .await?;

    Ok(Json(json!({ "ok": true })))
}

/// POST /api/auth/otp/request
pub async fn otp_request(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<OtpRequestInput>,
) -> AppResult<Json<OtpRequestResponse>> {
    let challenge_id = Uuid::new_v4().to_string();
    let numeric = (Uuid::new_v4().as_u128() % 1_000_000) as u32;
    let code = format!("{:06}", numeric);
    let now = Utc::now();
    let created_at = now.to_rfc3339();
    let expires_at = (now + Duration::minutes(5)).to_rfc3339();

    sqlx::query(
        "INSERT INTO otp_challenges (id, user_id, purpose, amount, code, verified, expires_at, created_at) VALUES (?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&challenge_id)
    .bind(user.id)
    .bind(req.purpose.trim())
    .bind(req.amount)
    .bind(&code)
    .bind(&expires_at)
    .bind(&created_at)
    .execute(&state.pool)
    .await?;

    Ok(Json(OtpRequestResponse {
        challenge_id,
        demo_otp: code,
        expires_at,
    }))
}

#[derive(FromRow)]
struct OtpChallengeRow {
    code: String,
    verified: i64,
    expires_at: String,
}

/// POST /api/auth/otp/verify
pub async fn otp_verify(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<OtpVerifyInput>,
) -> AppResult<Json<OtpVerifyResponse>> {
    let row: Option<OtpChallengeRow> = sqlx::query_as(
        "SELECT code, verified, expires_at FROM otp_challenges WHERE id = ? AND user_id = ?",
    )
    .bind(req.challenge_id.trim())
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?;

    let challenge = row.ok_or_else(|| {
        AppError::NotFound("Không tìm thấy mã yêu cầu OTP".into())
    })?;

    if challenge.verified != 0 {
        return Err(AppError::BadRequest("Mã OTP này đã được sử dụng".into()));
    }

    let exp = DateTime::parse_from_rfc3339(&challenge.expires_at)
        .map_err(|e| AppError::Internal(format!("Lỗi parse expires_at: {}", e)))?;
    if exp.with_timezone(&Utc) < Utc::now() {
        return Err(AppError::BadRequest("Mã OTP đã hết hạn".into()));
    }

    if challenge.code != req.code.trim() {
        return Err(AppError::BadRequest("Mã OTP không chính xác".into()));
    }

    sqlx::query("UPDATE otp_challenges SET verified = 1 WHERE id = ?")
        .bind(req.challenge_id.trim())
        .execute(&state.pool)
        .await?;

    Ok(Json(OtpVerifyResponse { verified: true }))
}
