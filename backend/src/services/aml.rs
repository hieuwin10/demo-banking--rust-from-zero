use chrono::Utc;
use sqlx::SqliteConnection;

use crate::{
    db::AppState,
    error::{AppError, AppResult},
    models::NotificationEvent,
    services::banking::now_iso,
};

/// Kiểm tra tài khoản hoặc CCCD có nằm trong danh sách đen AML trước khi thực hiện giao dịch.
pub async fn check_blacklist_conn(
    conn: &mut SqliteConnection,
    account_numbers: &[&str],
    customer_ids: &[i64],
) -> AppResult<()> {
    for &acc_num in account_numbers {
        let hit: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM blacklist_entries WHERE entry_type = 'ACCOUNT_NUMBER' AND value = ? LIMIT 1",
        )
        .bind(acc_num)
        .fetch_optional(&mut *conn)
        .await?;

        if hit.is_some() {
            return Err(AppError::Forbidden(
                "Tài khoản hoặc CCCD nằm trong danh sách đen AML".into(),
            ));
        }
    }

    for &cid in customer_ids {
        let nid: Option<String> =
            sqlx::query_scalar("SELECT national_id FROM customers WHERE id = ?")
                .bind(cid)
                .fetch_optional(&mut *conn)
                .await?;

        if let Some(national_id) = nid {
            let hit: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM blacklist_entries WHERE entry_type = 'NATIONAL_ID' AND value = ? LIMIT 1",
            )
            .bind(&national_id)
            .fetch_optional(&mut *conn)
            .await?;

            if hit.is_some() {
                return Err(AppError::Forbidden(
                    "Tài khoản hoặc CCCD nằm trong danh sách đen AML".into(),
                ));
            }
        }
    }

    Ok(())
}

/// Lưu thông báo vào SQLite và phát realtime qua broadcast channel tới WebSocket client.
pub async fn push_notification(
    state: &AppState,
    user_id: i64,
    title: &str,
    message: &str,
) -> AppResult<NotificationEvent> {
    let created_at = now_iso();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO notifications (user_id, title, message, is_read, created_at) VALUES (?, ?, ?, 0, ?) RETURNING id",
    )
    .bind(user_id)
    .bind(title)
    .bind(message)
    .bind(&created_at)
    .fetch_one(&state.pool)
    .await?;

    let evt = NotificationEvent {
        id,
        user_id,
        title: title.to_string(),
        message: message.to_string(),
        is_read: false,
        created_at,
    };

    let _ = state.notifier.send(evt.clone());
    Ok(evt)
}

/// Gửi thông báo realtime tới toàn bộ nhân viên kiểm soát / quản trị (ADMIN, CHECKER).
pub async fn notify_staff(state: &AppState, title: &str, message: &str) -> AppResult<()> {
    let staff_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM users WHERE role IN ('ADMIN', 'CHECKER') AND is_active = 1",
    )
    .fetch_all(&state.pool)
    .await?;

    for uid in staff_ids {
        push_notification(state, uid, title, message).await?;
    }
    Ok(())
}

/// Gửi thông báo realtime tới tài khoản Internet Banking (nếu khách hàng có user liên kết).
pub async fn notify_customer_by_account(
    state: &AppState,
    account_id: i64,
    title: &str,
    message: &str,
) -> AppResult<()> {
    let user_ids: Vec<i64> = sqlx::query_scalar(
        r#"
        SELECT u.id
        FROM users u
        JOIN accounts a ON a.customer_id = u.customer_id
        WHERE a.id = ? AND u.is_active = 1
        "#,
    )
    .bind(account_id)
    .fetch_all(&state.pool)
    .await?;

    for uid in user_ids {
        push_notification(state, uid, title, message).await?;
    }
    Ok(())
}

/// Đánh giá các quy tắc chống rửa tiền (AML) sau giao dịch:
/// - `LARGE_TX`: giao dịch đơn lẻ >= 200_000_000 VND
/// - `STRUCTURING`: >= 3 giao dịch chuyển khoản đi cùng ngày từ cùng tài khoản với tổng >= 50_000_000 VND
pub async fn evaluate_post_tx_aml(
    state: &AppState,
    account_id: i64,
    account_number: &str,
    amount_vnd: i64,
    is_outgoing_transfer: bool,
) -> AppResult<()> {
    let created_at = now_iso();

    if amount_vnd >= 200_000_000 {
        let details = format!(
            "Giao dịch giá trị lớn {} VND trên tài khoản {}",
            amount_vnd, account_number
        );
        sqlx::query(
            "INSERT INTO aml_alerts (account_id, rule_code, severity, amount, details, status, created_at) VALUES (?, 'LARGE_TX', 'HIGH', ?, ?, 'OPEN', ?)",
        )
        .bind(account_id)
        .bind(amount_vnd)
        .bind(&details)
        .bind(&created_at)
        .execute(&state.pool)
        .await?;

        notify_staff(
            state,
            "Cảnh báo AML: LARGE_TX",
            &format!("TK {} phát sinh giao dịch lớn {} VND", account_number, amount_vnd),
        )
        .await?;
    }

    if is_outgoing_transfer {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let (tx_count, total_amt): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(amount), 0) FROM transfers WHERE from_account_id = ? AND substr(created_at, 1, 10) = ?",
        )
        .bind(account_id)
        .bind(&today)
        .fetch_one(&state.pool)
        .await?;

        if tx_count >= 3 && total_amt >= 50_000_000 {
            let existing_open: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM aml_alerts WHERE account_id = ? AND rule_code = 'STRUCTURING' AND status = 'OPEN' AND substr(created_at, 1, 10) = ? LIMIT 1",
            )
            .bind(account_id)
            .bind(&today)
            .fetch_optional(&state.pool)
            .await?;

            if existing_open.is_none() {
                let details = format!(
                    "Nghi vấn chia nhỏ giao dịch (Structuring): {} lệnh chuyển khoản trong ngày, tổng {} VND trên TK {}",
                    tx_count, total_amt, account_number
                );
                sqlx::query(
                    "INSERT INTO aml_alerts (account_id, rule_code, severity, amount, details, status, created_at) VALUES (?, 'STRUCTURING', 'HIGH', ?, ?, 'OPEN', ?)",
                )
                .bind(account_id)
                .bind(total_amt)
                .bind(&details)
                .bind(&created_at)
                .execute(&state.pool)
                .await?;

                notify_staff(
                    state,
                    "Cảnh báo AML: STRUCTURING",
                    &format!(
                        "TK {} có {} lệnh chuyển khoản liên tiếp tổng {} VND",
                        account_number, tx_count, total_amt
                    ),
                )
                .await?;
            }
        }
    }

    Ok(())
}
