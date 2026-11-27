use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use chrono::{Duration, NaiveDate};
use serde_json::json;
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::{AuthUser, require_permission, require_roles},
    db::AppState,
    error::{AppError, AppResult},
    models::{
        AccountView, BillPaymentView, CardSpendRequest, CardTransactionView, CardView,
        CreateCardRequest, CreateStandingOrderRequest, NplGroupSummary, NplSummaryResponse,
        PayBillRequest, PayrollBatchView, PayrollRequest, StandingOrderView,
        UpdateCardStatusRequest, UpdateOverdraftRequest,
    },
    services::{
        audit::{extract_ip, record_audit},
        banking::{
            fetch_account_row_by_id, fetch_fx_rate_pair, get_config_conn, insert_account_entry,
            min_allowed_balance, now_iso, to_account_view,
        },
        gl::post_journal,
    },
};

// ============================================================================
// Cards (Debit / Credit)
// ============================================================================

async fn fetch_card_view(pool: &sqlx::SqlitePool, id: i64) -> AppResult<CardView> {
    sqlx::query_as(
        r#"
        SELECT c.id, c.card_number, c.card_type, c.account_id, a.account_number,
               c.customer_id, cu.full_name AS customer_name,
               c.credit_limit, c.credit_used, c.status, c.created_at
        FROM cards c
        JOIN accounts a ON a.id = c.account_id
        JOIN customers cu ON cu.id = c.customer_id
        WHERE c.id = ?
        "#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy thẻ #{}", id)))
}

/// GET /api/cards
pub async fn list_cards(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<CardView>>> {
    let rows: Vec<CardView> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
        sqlx::query_as(
            r#"
            SELECT c.id, c.card_number, c.card_type, c.account_id, a.account_number,
                   c.customer_id, cu.full_name AS customer_name,
                   c.credit_limit, c.credit_used, c.status, c.created_at
            FROM cards c
            JOIN accounts a ON a.id = c.account_id
            JOIN customers cu ON cu.id = c.customer_id
            WHERE c.customer_id = ?
            ORDER BY c.id DESC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT c.id, c.card_number, c.card_type, c.account_id, a.account_number,
                   c.customer_id, cu.full_name AS customer_name,
                   c.credit_limit, c.credit_used, c.status, c.created_at
            FROM cards c
            JOIN accounts a ON a.id = c.account_id
            JOIN customers cu ON cu.id = c.customer_id
            ORDER BY c.id DESC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(rows))
}

/// POST /api/cards
pub async fn create_card(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateCardRequest>,
) -> AppResult<Json<CardView>> {
    if !user.is_customer() {
        require_roles(&user, &["ADMIN", "MAKER"])?;
    }

    let card_type = req.card_type.trim().to_uppercase();
    if card_type != "DEBIT" && card_type != "CREDIT" {
        return Err(AppError::BadRequest(
            "Loại thẻ phải là DEBIT hoặc CREDIT".into(),
        ));
    }

    let credit_limit = if card_type == "CREDIT" {
        let lim = req.credit_limit.unwrap_or(20_000_000);
        if lim <= 0 {
            return Err(AppError::BadRequest(
                "Hạn mức thẻ tín dụng phải > 0".into(),
            ));
        }
        lim
    } else {
        0
    };

    let mut tx = state.pool.begin().await?;
    let acc = fetch_account_row_by_id(&mut tx, req.account_id).await?;
    if user.is_customer() && Some(acc.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được phát hành thẻ cho tài khoản của chính mình".into(),
        ));
    }

    let raw = Uuid::new_v4().as_u128();
    let prefix = if card_type == "DEBIT" { "4111" } else { "5421" };
    let p1 = (raw % 10_000) as u32;
    let p2 = ((raw / 10_000) % 10_000) as u32;
    let p3 = ((raw / 100_000_000) % 10_000) as u32;
    let card_number = format!("{}-{:04}-{:04}-{:04}", prefix, p1, p2, p3);
    let created_at = now_iso();

    let card_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO cards (card_number, card_type, account_id, customer_id, credit_limit, credit_used, status, created_at)
        VALUES (?, ?, ?, ?, ?, 0, 'ACTIVE', ?)
        RETURNING id
        "#,
    )
    .bind(&card_number)
    .bind(&card_type)
    .bind(acc.id)
    .bind(acc.customer_id)
    .bind(credit_limit)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    let card = fetch_card_view(&state.pool, card_id).await?;
    Ok(Json(card))
}

/// PATCH /api/cards/{id}/status
pub async fn update_card_status(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateCardStatusRequest>,
) -> AppResult<Json<CardView>> {
    let status = req.status.trim().to_uppercase();
    if status != "ACTIVE" && status != "LOCKED" {
        return Err(AppError::BadRequest(
            "Trạng thái thẻ phải là ACTIVE hoặc LOCKED".into(),
        ));
    }

    let card = fetch_card_view(&state.pool, id).await?;
    if user.is_customer() && Some(card.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được thao tác trên thẻ của chính mình".into(),
        ));
    }

    sqlx::query("UPDATE cards SET status = ? WHERE id = ?")
        .bind(&status)
        .bind(id)
        .execute(&state.pool)
        .await?;

    let updated = fetch_card_view(&state.pool, id).await?;
    Ok(Json(updated))
}

/// POST /api/cards/{id}/spend
pub async fn spend_card(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<CardSpendRequest>,
) -> AppResult<Json<CardTransactionView>> {
    if req.amount <= 0 {
        return Err(AppError::BadRequest("Số tiền thanh toán thẻ phải > 0".into()));
    }
    let merchant = req.merchant.trim().to_string();
    if merchant.is_empty() {
        return Err(AppError::BadRequest("Tên đơn vị chấp nhận thẻ không được để trống".into()));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;

    let card: CardView = sqlx::query_as(
        r#"
        SELECT c.id, c.card_number, c.card_type, c.account_id, a.account_number,
               c.customer_id, cu.full_name AS customer_name,
               c.credit_limit, c.credit_used, c.status, c.created_at
        FROM cards c
        JOIN accounts a ON a.id = c.account_id
        JOIN customers cu ON cu.id = c.customer_id
        WHERE c.id = ?
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy thẻ #{}", id)))?;

    if user.is_customer() && Some(card.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được chi tiêu trên thẻ của chính mình".into(),
        ));
    }
    if card.status != "ACTIVE" {
        return Err(AppError::BadRequest(format!(
            "Thẻ {} đang ở trạng thái '{}' — không thể giao dịch",
            card.card_number, card.status
        )));
    }

    let mut debit_ram: Option<(i64, i64)> = None;

    if card.card_type == "DEBIT" {
        let acc = fetch_account_row_by_id(&mut tx, card.account_id).await?;
        let min_req = min_allowed_balance(&acc, cfg.min_balance);
        if acc.balance - req.amount < min_req {
            return Err(AppError::BadRequest(format!(
                "Số dư tài khoản liên kết không đủ (giới hạn cho phép: {} {})",
                min_req, acc.currency
            )));
        }

        let new_balance = acc.balance - req.amount;
        sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
            .bind(new_balance)
            .bind(acc.id)
            .execute(&mut *tx)
            .await?;

        insert_account_entry(
            &mut tx,
            acc.id,
            "DEBIT",
            req.amount,
            new_balance,
            &format!("Thanh toán thẻ DEBIT {} tại {}", card.card_number, merchant),
        )
        .await?;

        let rate = fetch_fx_rate_pair(&mut tx, &acc.currency).await?;
        let gl_vnd = if acc.currency == "VND" {
            req.amount
        } else {
            req.amount * rate.buy_rate
        };

        post_journal(
            &mut tx,
            &format!("CARD-DEB-{}", card.id),
            &format!("Chi tiêu thẻ DEBIT {} tại {}", card.card_number, merchant),
            &cfg.business_date,
            &[("2000", gl_vnd, 0), ("1000", 0, gl_vnd)],
        )
        .await?;

        debit_ram = Some((acc.id, req.amount));
    } else {
        if card.credit_used + req.amount > card.credit_limit {
            return Err(AppError::BadRequest(format!(
                "Vượt hạn mức thẻ tín dụng (còn lại: {} VND)",
                card.credit_limit - card.credit_used
            )));
        }

        sqlx::query("UPDATE cards SET credit_used = credit_used + ? WHERE id = ?")
            .bind(req.amount)
            .bind(card.id)
            .execute(&mut *tx)
            .await?;

        post_journal(
            &mut tx,
            &format!("CARD-CRD-{}", card.id),
            &format!("Chi tiêu thẻ CREDIT {} tại {}", card.card_number, merchant),
            &cfg.business_date,
            &[("1210", req.amount, 0), ("1000", 0, req.amount)],
        )
        .await?;
    }

    let created_at = now_iso();
    let tx_row: CardTransactionView = sqlx::query_as(
        r#"
        INSERT INTO card_transactions (card_id, amount, merchant, created_at)
        VALUES (?, ?, ?, ?)
        RETURNING id, card_id, amount, merchant, created_at
        "#,
    )
    .bind(card.id)
    .bind(req.amount)
    .bind(&merchant)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    if let Some((acc_id, amt)) = debit_ram {
        state.engine.record_withdraw(acc_id, amt);
    }

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "CARD_SPEND",
        "CARD",
        card.id,
        &ip,
        json!({
            "card_number": card.card_number,
            "card_type": card.card_type,
            "amount": req.amount,
            "merchant": merchant
        }),
    )
    .await?;

    Ok(Json(tx_row))
}

/// GET /api/cards/{id}/transactions
pub async fn list_card_transactions(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<Vec<CardTransactionView>>> {
    let card = fetch_card_view(&state.pool, id).await?;
    if user.is_customer() && Some(card.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được xem giao dịch thẻ của chính mình".into(),
        ));
    }

    let rows: Vec<CardTransactionView> = sqlx::query_as(
        "SELECT id, card_id, amount, merchant, created_at FROM card_transactions WHERE card_id = ? ORDER BY id DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

// ============================================================================
// Overdraft Limit
// ============================================================================

/// PATCH /api/accounts/{id}/overdraft
pub async fn update_overdraft(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UpdateOverdraftRequest>,
) -> AppResult<Json<AccountView>> {
    require_roles(&user, &["ADMIN", "CHECKER"])?;
    if req.overdraft_limit < 0 {
        return Err(AppError::BadRequest("Hạn mức thấu chi phải >= 0".into()));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let res = sqlx::query("UPDATE accounts SET overdraft_limit = ? WHERE id = ?")
        .bind(req.overdraft_limit)
        .bind(id)
        .execute(&mut *tx)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Không tìm thấy tài khoản #{}", id)));
    }

    let row = fetch_account_row_by_id(&mut tx, id).await?;
    tx.commit().await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "OVERDRAFT_UPDATE",
        "ACCOUNT",
        id,
        &ip,
        json!({ "account_number": row.account_number, "overdraft_limit": req.overdraft_limit }),
    )
    .await?;

    Ok(Json(to_account_view(row, cfg.min_balance)))
}

// ============================================================================
// NPL Summary (Debt Groups 1..5 & Provisioning)
// ============================================================================

#[derive(FromRow)]
struct NplRow {
    debt_group: i64,
    loan_count: i64,
    total_outstanding: i64,
    total_provision: i64,
}

/// GET /api/loans/npl-summary
pub async fn npl_summary(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<NplSummaryResponse>> {
    if user.is_customer() {
        return Err(AppError::Forbidden(
            "Chỉ nhân viên ngân hàng mới được xem báo cáo phân loại nợ NPL".into(),
        ));
    }
    require_permission(&user, "loans.manage")?;

    let rows: Vec<NplRow> = sqlx::query_as(
        r#"
        SELECT debt_group,
               COUNT(*) AS loan_count,
               COALESCE(SUM(outstanding_principal), 0) AS total_outstanding,
               COALESCE(SUM(provision_amount), 0) AS total_provision
        FROM loans
        WHERE status = 'ACTIVE'
        GROUP BY debt_group
        ORDER BY debt_group ASC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    let labels = [
        (1, "Nhóm 1 - Nợ đủ tiêu chuẩn (0%)"),
        (2, "Nhóm 2 - Nợ cần chú ý (5%)"),
        (3, "Nhóm 3 - Nợ dưới tiêu chuẩn (20%)"),
        (4, "Nhóm 4 - Nợ nghi ngờ (50%)"),
        (5, "Nhóm 5 - Nợ có khả năng mất vốn (100%)"),
    ];

    let mut groups = Vec::with_capacity(5);
    let mut total_outstanding = 0_i64;
    let mut total_provision = 0_i64;
    let mut npl_outstanding = 0_i64;

    for (g, label) in labels {
        let found = rows.iter().find(|r| r.debt_group == g);
        let (cnt, out, prov) = match found {
            Some(r) => (r.loan_count, r.total_outstanding, r.total_provision),
            None => (0, 0, 0),
        };
        total_outstanding += out;
        total_provision += prov;
        if g >= 3 {
            npl_outstanding += out;
        }
        groups.push(NplGroupSummary {
            debt_group: g,
            label: label.to_string(),
            loan_count: cnt,
            total_outstanding: out,
            total_provision: prov,
        });
    }

    let npl_ratio_pct = if total_outstanding > 0 {
        (npl_outstanding as f64) * 100.0 / (total_outstanding as f64)
    } else {
        0.0
    };

    Ok(Json(NplSummaryResponse {
        groups,
        total_outstanding,
        total_provision,
        npl_outstanding,
        npl_ratio_pct,
    }))
}

// ============================================================================
// Standing Orders, Bill Payments, Corporate CSV Payroll
// ============================================================================

/// GET /api/standing-orders
pub async fn list_standing_orders(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<StandingOrderView>>> {
    let rows: Vec<StandingOrderView> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
        sqlx::query_as(
            r#"
            SELECT s.id, s.from_account_id, a.account_number AS from_account_number,
                   s.to_account_number, s.amount, s.frequency_days, s.next_run_date,
                   s.description, s.status, s.created_at
            FROM standing_orders s
            JOIN accounts a ON a.id = s.from_account_id
            WHERE a.customer_id = ?
            ORDER BY s.id DESC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT s.id, s.from_account_id, a.account_number AS from_account_number,
                   s.to_account_number, s.amount, s.frequency_days, s.next_run_date,
                   s.description, s.status, s.created_at
            FROM standing_orders s
            JOIN accounts a ON a.id = s.from_account_id
            ORDER BY s.id DESC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(rows))
}

/// POST /api/standing-orders
pub async fn create_standing_order(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateStandingOrderRequest>,
) -> AppResult<Json<StandingOrderView>> {
    if req.amount <= 0 {
        return Err(AppError::BadRequest("Số tiền định kỳ phải > 0".into()));
    }
    if req.frequency_days <= 0 {
        return Err(AppError::BadRequest("Chu kỳ lặp (ngày) phải > 0".into()));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let from_acc = fetch_account_row_by_id(&mut tx, req.from_account_id).await?;
    if user.is_customer() && Some(from_acc.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được tạo lệnh chi định kỳ cho tài khoản của chính mình".into(),
        ));
    }

    let to_acc_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM accounts WHERE account_number = ? AND status = 'ACTIVE'")
            .bind(req.to_account_number.trim())
            .fetch_optional(&mut *tx)
            .await?;
    let Some(to_id) = to_acc_id else {
        return Err(AppError::NotFound(format!(
            "Không tìm thấy tài khoản thụ hưởng '{}'",
            req.to_account_number
        )));
    };
    if to_id == from_acc.id {
        return Err(AppError::BadRequest("Tài khoản nhận phải khác tài khoản nguồn".into()));
    }

    let next_run_date = match req.next_run_date.filter(|s| !s.trim().is_empty()) {
        Some(d) => {
            NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d")
                .map_err(|_| AppError::BadRequest("next_run_date phải đúng định dạng YYYY-MM-DD".into()))?;
            d.trim().to_string()
        }
        None => {
            let base = NaiveDate::parse_from_str(&cfg.business_date, "%Y-%m-%d")
                .map_err(|e| AppError::Internal(e.to_string()))?;
            (base + Duration::days(req.frequency_days))
                .format("%Y-%m-%d")
                .to_string()
        }
    };

    let desc = req
        .description
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Chuyển khoản định kỳ".to_string());
    let created_at = now_iso();

    let id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO standing_orders (from_account_id, to_account_number, amount, frequency_days, next_run_date, description, status, created_at)
        VALUES (?, ?, ?, ?, ?, ?, 'ACTIVE', ?)
        RETURNING id
        "#,
    )
    .bind(from_acc.id)
    .bind(req.to_account_number.trim())
    .bind(req.amount)
    .bind(req.frequency_days)
    .bind(&next_run_date)
    .bind(&desc)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    let view: StandingOrderView = sqlx::query_as(
        r#"
        SELECT s.id, s.from_account_id, a.account_number AS from_account_number,
               s.to_account_number, s.amount, s.frequency_days, s.next_run_date,
               s.description, s.status, s.created_at
        FROM standing_orders s
        JOIN accounts a ON a.id = s.from_account_id
        WHERE s.id = ?
        "#,
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(Json(view))
}

/// DELETE /api/standing-orders/{id}
pub async fn delete_standing_order(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<serde_json::Value>> {
    let owner_id: Option<i64> = sqlx::query_scalar(
        "SELECT a.customer_id FROM standing_orders s JOIN accounts a ON a.id = s.from_account_id WHERE s.id = ?",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;

    let Some(cust_id) = owner_id else {
        return Err(AppError::NotFound(format!("Không tìm thấy lệnh chi định kỳ #{}", id)));
    };
    if user.is_customer() && Some(cust_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Không có quyền hủy lệnh chi định kỳ của khách hàng khác".into(),
        ));
    }

    sqlx::query("UPDATE standing_orders SET status = 'CANCELLED' WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({ "ok": true })))
}

/// GET /api/bills
pub async fn list_bills(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<BillPaymentView>>> {
    let rows: Vec<BillPaymentView> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
        sqlx::query_as(
            r#"
            SELECT b.id, b.account_id, a.account_number, b.provider, b.bill_code, b.amount, b.created_at
            FROM bill_payments b
            JOIN accounts a ON a.id = b.account_id
            WHERE a.customer_id = ?
            ORDER BY b.id DESC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT b.id, b.account_id, a.account_number, b.provider, b.bill_code, b.amount, b.created_at
            FROM bill_payments b
            JOIN accounts a ON a.id = b.account_id
            ORDER BY b.id DESC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(rows))
}

/// POST /api/bills/pay
pub async fn pay_bill(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(req): Json<PayBillRequest>,
) -> AppResult<Json<BillPaymentView>> {
    if req.amount <= 0 {
        return Err(AppError::BadRequest("Số tiền hóa đơn phải > 0".into()));
    }
    if req.provider.trim().is_empty() || req.bill_code.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Nhà cung cấp và mã hóa đơn không được để trống".into(),
        ));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let acc = fetch_account_row_by_id(&mut tx, req.account_id).await?;

    if user.is_customer() && Some(acc.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được thanh toán hóa đơn từ tài khoản của chính mình".into(),
        ));
    }

    let min_req = min_allowed_balance(&acc, cfg.min_balance);
    if acc.balance - req.amount < min_req {
        return Err(AppError::BadRequest(format!(
            "Số dư không đủ để thanh toán hóa đơn (giới hạn tối thiểu {} {})",
            min_req, acc.currency
        )));
    }

    let new_balance = acc.balance - req.amount;
    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(new_balance)
        .bind(acc.id)
        .execute(&mut *tx)
        .await?;

    insert_account_entry(
        &mut tx,
        acc.id,
        "DEBIT",
        req.amount,
        new_balance,
        &format!("Thanh toán hóa đơn {} ({})", req.provider.trim(), req.bill_code.trim()),
    )
    .await?;

    let created_at = now_iso();
    let bill_id: i64 = sqlx::query_scalar(
        "INSERT INTO bill_payments (account_id, provider, bill_code, amount, created_at) VALUES (?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(acc.id)
    .bind(req.provider.trim())
    .bind(req.bill_code.trim())
    .bind(req.amount)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    let rate = fetch_fx_rate_pair(&mut tx, &acc.currency).await?;
    let gl_vnd = if acc.currency == "VND" {
        req.amount
    } else {
        req.amount * rate.buy_rate
    };
    post_journal(
        &mut tx,
        &format!("BILL-{}", bill_id),
        &format!("Thanh toán hóa đơn {} mã {} từ TK {}", req.provider.trim(), req.bill_code.trim(), acc.account_number),
        &cfg.business_date,
        &[("2000", gl_vnd, 0), ("1000", 0, gl_vnd)],
    )
    .await?;

    let view: BillPaymentView = sqlx::query_as(
        r#"
        SELECT b.id, b.account_id, a.account_number, b.provider, b.bill_code, b.amount, b.created_at
        FROM bill_payments b
        JOIN accounts a ON a.id = b.account_id
        WHERE b.id = ?
        "#,
    )
    .bind(bill_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    state.engine.record_withdraw(acc.id, req.amount);

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "BILL_PAY",
        "BILL_PAYMENT",
        bill_id,
        &ip,
        json!({ "provider": view.provider, "bill_code": view.bill_code, "amount": view.amount }),
    )
    .await?;

    Ok(Json(view))
}

/// GET /api/corporate/payroll
pub async fn list_payroll(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<PayrollBatchView>>> {
    if user.is_customer() {
        return Err(AppError::Forbidden("Chỉ nhân viên mới được xem lô chi lương".into()));
    }

    let rows: Vec<PayrollBatchView> = sqlx::query_as(
        r#"
        SELECT p.id, p.source_account_id, a.account_number AS source_account_number,
               p.batch_name, p.total_count, p.total_amount, p.created_at
        FROM payroll_batches p
        JOIN accounts a ON a.id = p.source_account_id
        ORDER BY p.id DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

/// POST /api/corporate/payroll
pub async fn execute_payroll(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(req): Json<PayrollRequest>,
) -> AppResult<Json<PayrollBatchView>> {
    require_roles(&user, &["ADMIN", "MAKER"])?;
    if req.batch_name.trim().is_empty() {
        return Err(AppError::BadRequest("Tên lô chi lương không được để trống".into()));
    }

    struct PayrollItem {
        account_number: String,
        amount: i64,
        note: String,
    }

    let mut items = Vec::new();
    for (idx, raw_line) in req.csv_content.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        if idx == 0 && lower.starts_with("account_number") {
            continue;
        }
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 2 {
            return Err(AppError::BadRequest(format!(
                "Dòng CSV #{} sai định dạng (cần: account_number,amount,note)",
                idx + 1
            )));
        }
        let acc_num = parts[0].trim().to_string();
        let amount: i64 = parts[1].trim().parse().map_err(|_| {
            AppError::BadRequest(format!("Số tiền không hợp lệ tại dòng CSV #{}", idx + 1))
        })?;
        if amount <= 0 {
            return Err(AppError::BadRequest(format!(
                "Số tiền phải > 0 tại dòng CSV #{}",
                idx + 1
            )));
        }
        let note = parts
            .get(2)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Chi lương {}", req.batch_name.trim()));
        items.push(PayrollItem {
            account_number: acc_num,
            amount,
            note,
        });
    }

    if items.is_empty() {
        return Err(AppError::BadRequest("Danh sách CSV chi lương đang trống".into()));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let source_acc = fetch_account_row_by_id(&mut tx, req.source_account_id).await?;
    if source_acc.status != "ACTIVE" {
        return Err(AppError::BadRequest("Tài khoản chi lương không hoạt động".into()));
    }

    // Validate toàn bộ tài khoản nhận trước khi ghi nhận biến động
    let mut resolved_targets: Vec<(i64, String, i64, String)> = Vec::with_capacity(items.len());
    let mut total_amount: i64 = 0;

    for item in items {
        if item.account_number == source_acc.account_number {
            return Err(AppError::BadRequest(
                "Tài khoản nhận lương không được trùng tài khoản nguồn".into(),
            ));
        }
        let target_id: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM accounts WHERE account_number = ? AND status = 'ACTIVE' AND currency = ?",
        )
        .bind(&item.account_number)
        .bind(&source_acc.currency)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(tid) = target_id else {
            return Err(AppError::NotFound(format!(
                "Không tìm thấy tài khoản nhận '{}' (hoặc khác loại tiền tệ)",
                item.account_number
            )));
        };
        total_amount += item.amount;
        resolved_targets.push((tid, item.account_number, item.amount, item.note));
    }

    let min_req = min_allowed_balance(&source_acc, cfg.min_balance);
    if source_acc.balance - total_amount < min_req {
        return Err(AppError::BadRequest(format!(
            "Số dư tài khoản chi lương không đủ (cần tổng {} {})",
            total_amount, source_acc.currency
        )));
    }

    // Ghi nợ tài khoản nguồn một lần cho cả lô
    let source_new = source_acc.balance - total_amount;
    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(source_new)
        .bind(source_acc.id)
        .execute(&mut *tx)
        .await?;

    insert_account_entry(
        &mut tx,
        source_acc.id,
        "DEBIT",
        total_amount,
        source_new,
        &format!(
            "Chi lương hàng loạt '{}' ({} nhân viên)",
            req.batch_name.trim(),
            resolved_targets.len()
        ),
    )
    .await?;

    // Ghi có từng tài khoản nhận trong cùng 1 ACID transaction
    for (tid, _tnum, amt, note) in &resolved_targets {
        let cur_bal: i64 = sqlx::query_scalar("SELECT balance FROM accounts WHERE id = ?")
            .bind(*tid)
            .fetch_one(&mut *tx)
            .await?;
        let next_bal = cur_bal + *amt;
        sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
            .bind(next_bal)
            .bind(*tid)
            .execute(&mut *tx)
            .await?;

        insert_account_entry(
            &mut tx,
            *tid,
            "CREDIT",
            *amt,
            next_bal,
            &format!("Nhận lương từ {}: {}", source_acc.account_number, note),
        )
        .await?;
    }

    let created_at = now_iso();
    let total_count = resolved_targets.len() as i64;
    let batch_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO payroll_batches (source_account_id, batch_name, total_count, total_amount, created_at)
        VALUES (?, ?, ?, ?, ?)
        RETURNING id
        "#,
    )
    .bind(source_acc.id)
    .bind(req.batch_name.trim())
    .bind(total_count)
    .bind(total_amount)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    let rate = fetch_fx_rate_pair(&mut tx, &source_acc.currency).await?;
    let gl_vnd = if source_acc.currency == "VND" {
        total_amount
    } else {
        total_amount * rate.buy_rate
    };
    post_journal(
        &mut tx,
        &format!("PAYROLL-{}", batch_id),
        &format!("Chi lương hàng loạt '{}' ({} người)", req.batch_name.trim(), total_count),
        &cfg.business_date,
        &[("2000", gl_vnd, 0), ("2000", 0, gl_vnd)],
    )
    .await?;

    let view: PayrollBatchView = sqlx::query_as(
        r#"
        SELECT p.id, p.source_account_id, a.account_number AS source_account_number,
               p.batch_name, p.total_count, p.total_amount, p.created_at
        FROM payroll_batches p
        JOIN accounts a ON a.id = p.source_account_id
        WHERE p.id = ?
        "#,
    )
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    // Đồng bộ RAM ledger sau khi SQLite commit
    state.engine.record_withdraw(source_acc.id, total_amount);
    for (tid, _, amt, _) in resolved_targets {
        state.engine.record_deposit(tid, amt);
    }

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "PAYROLL_BATCH",
        "PAYROLL",
        batch_id,
        &ip,
        json!({
            "batch_name": view.batch_name,
            "total_count": view.total_count,
            "total_amount": view.total_amount
        }),
    )
    .await?;

    Ok(Json(view))
}
