use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::json;

use crate::{
    auth::{AuthUser, require_any_permission, require_permission},
    db::AppState,
    error::{AppError, AppResult},
    models::{
        AccountView, CreateAccountRequest, CustomerView, FeeScheduleView, FxExchangeRequest,
        FxRateView, FxTradeView, TransactionLimitView, UpdateCustomerTierRequest,
        UpdateFeeScheduleRequest, UpdateFxRateRequest, UpdateLimitRequest,
    },
    services::{
        audit::{extract_ip, record_audit},
        banking::{
            fetch_account_row_by_id, fetch_fx_rate_pair, get_config_conn, now_iso,
            to_account_view,
        },
        gl::post_journal,
    },
};

/// GET /api/fx/rates
pub async fn list_rates(
    State(state): State<AppState>,
    _user: AuthUser,
) -> AppResult<Json<Vec<FxRateView>>> {
    let rows: Vec<FxRateView> = sqlx::query_as(
        "SELECT code, name, buy_rate, sell_rate, updated_at FROM fx_rates ORDER BY code ASC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

/// PUT /api/fx/rates/{code}
pub async fn update_rate(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(code): Path<String>,
    Json(req): Json<UpdateFxRateRequest>,
) -> AppResult<Json<FxRateView>> {
    require_permission(&user, "config.manage")?;
    let upper = code.trim().to_uppercase();
    if req.buy_rate <= 0 || req.sell_rate < req.buy_rate {
        return Err(AppError::BadRequest(
            "Tỷ giá phải > 0 và sell_rate >= buy_rate".into(),
        ));
    }

    let updated_at = now_iso();
    let res = sqlx::query(
        "UPDATE fx_rates SET buy_rate = ?, sell_rate = ?, updated_at = ? WHERE code = ?",
    )
    .bind(req.buy_rate)
    .bind(req.sell_rate)
    .bind(&updated_at)
    .bind(&upper)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Không tìm thấy tiền tệ '{}'", upper)));
    }

    let rate: FxRateView = sqlx::query_as(
        "SELECT code, name, buy_rate, sell_rate, updated_at FROM fx_rates WHERE code = ?",
    )
    .bind(&upper)
    .fetch_one(&state.pool)
    .await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "FX_RATE_UPDATE",
        "FX_RATE",
        &upper,
        &ip,
        json!({ "buy_rate": req.buy_rate, "sell_rate": req.sell_rate }),
    )
    .await?;

    Ok(Json(rate))
}

/// POST /api/accounts (Mở tài khoản thanh toán đa tiền tệ VND/USD/EUR)
pub async fn create_account(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateAccountRequest>,
) -> AppResult<Json<AccountView>> {
    require_any_permission(&user, &["accounts.deposit", "customers.manage"])?;

    let currency = req
        .currency
        .unwrap_or_else(|| "VND".to_string())
        .trim()
        .to_uppercase();
    let initial_deposit = req.initial_deposit.unwrap_or(0);
    if initial_deposit < 0 {
        return Err(AppError::BadRequest("Số tiền nộp ban đầu phải >= 0".into()));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let rate = fetch_fx_rate_pair(&mut tx, &currency).await?;

    let branch_id: Option<i64> = sqlx::query_scalar("SELECT branch_id FROM customers WHERE id = ?")
        .bind(req.customer_id)
        .fetch_optional(&mut *tx)
        .await?;
    let branch_id = branch_id.ok_or_else(|| {
        AppError::NotFound(format!("Không tìm thấy khách hàng #{}", req.customer_id))
    })?;

    let next_seq: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) + 1 FROM accounts")
        .fetch_one(&mut *tx)
        .await?;
    let account_number = format!("{}", 100_000 + next_seq);
    let created_at = now_iso();

    let account_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO accounts (account_number, customer_id, branch_id, account_type, currency, balance, status, created_at)
        VALUES (?, ?, ?, 'CHECKING', ?, ?, 'ACTIVE', ?)
        RETURNING id
        "#,
    )
    .bind(&account_number)
    .bind(req.customer_id)
    .bind(branch_id)
    .bind(&currency)
    .bind(initial_deposit)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    if initial_deposit > 0 {
        sqlx::query(
            "INSERT INTO account_entries (account_id, direction, amount, balance_after, description, created_at) VALUES (?, 'CREDIT', ?, ?, ?, ?)",
        )
        .bind(account_id)
        .bind(initial_deposit)
        .bind(initial_deposit)
        .bind(format!("Nộp tiền mở tài khoản {}", currency))
        .bind(&created_at)
        .execute(&mut *tx)
        .await?;

        let gl_vnd = if currency == "VND" {
            initial_deposit
        } else {
            initial_deposit * rate.buy_rate
        };
        post_journal(
            &mut tx,
            &format!("OPEN-ACC-{}", account_number),
            &format!("Mở TK {} ({}) với số dư đầu kỳ", account_number, currency),
            &cfg.business_date,
            &[("1000", gl_vnd, 0), ("2000", 0, gl_vnd)],
        )
        .await?;
    }

    let row = fetch_account_row_by_id(&mut tx, account_id).await?;
    tx.commit().await?;

    state.engine.sync_account(account_id, initial_deposit);

    Ok(Json(to_account_view(row, cfg.min_balance)))
}

/// POST /api/fx/exchange
pub async fn exchange(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(req): Json<FxExchangeRequest>,
) -> AppResult<Json<FxTradeView>> {
    if req.from_amount <= 0 {
        return Err(AppError::BadRequest("Số tiền quy đổi phải > 0".into()));
    }
    if req.from_account_id == req.to_account_id {
        return Err(AppError::BadRequest(
            "Tài khoản nguồn và tài khoản đích phải khác nhau".into(),
        ));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let from_acc = fetch_account_row_by_id(&mut tx, req.from_account_id).await?;
    let to_acc = fetch_account_row_by_id(&mut tx, req.to_account_id).await?;

    if user.is_customer()
        && (Some(from_acc.customer_id) != user.customer_id
            || Some(to_acc.customer_id) != user.customer_id)
    {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được quy đổi giữa các tài khoản của chính mình".into(),
        ));
    }

    if from_acc.status != "ACTIVE" || to_acc.status != "ACTIVE" {
        return Err(AppError::BadRequest(
            "Một trong hai tài khoản không hoạt động".into(),
        ));
    }
    if from_acc.currency == to_acc.currency {
        return Err(AppError::BadRequest(
            "Hai tài khoản cùng loại tiền tệ — hãy dùng Chuyển khoản".into(),
        ));
    }

    let kyc: String = sqlx::query_scalar("SELECT kyc_status FROM customers WHERE id = ?")
        .bind(from_acc.customer_id)
        .fetch_one(&mut *tx)
        .await?;
    if kyc != "VERIFIED" {
        return Err(AppError::BadRequest("Khách hàng chưa xác thực KYC".into()));
    }

    let min_req = if from_acc.currency == "VND" { cfg.min_balance } else { 0 };
    if from_acc.balance - req.from_amount < min_req {
        return Err(AppError::BadRequest(format!(
            "Số dư không đủ để quy đổi (tối thiểu duy trì {} {})",
            min_req, from_acc.currency
        )));
    }

    let from_rate = fetch_fx_rate_pair(&mut tx, &from_acc.currency).await?;
    let to_rate = fetch_fx_rate_pair(&mut tx, &to_acc.currency).await?;

    // Tính toán quy đổi bằng số nguyên (VND làm đồng tiền hạch toán trung tâm)
    let (to_amount, rate_used, from_vnd_gl, to_vnd_gl, spread_vnd): (i64, i64, i64, i64, i64) =
        if from_acc.currency == "VND" {
            // Mua ngoại tệ: chia cho sell_rate
            let out = req.from_amount / to_rate.sell_rate;
            if out <= 0 {
                return Err(AppError::BadRequest("Số tiền VND quá nhỏ để quy đổi".into()));
            }
            let carry_vnd = out * to_rate.buy_rate;
            let spread = req.from_amount - carry_vnd;
            (out, to_rate.sell_rate, req.from_amount, carry_vnd, spread)
        } else if to_acc.currency == "VND" {
            // Bán ngoại tệ: nhân buy_rate
            let out = req.from_amount * from_rate.buy_rate;
            (out, from_rate.buy_rate, out, out, 0)
        } else {
            // Quy đổi chéo giữa hai ngoại tệ qua VND
            let vnd_gross = req.from_amount * from_rate.buy_rate;
            let out = vnd_gross / to_rate.sell_rate;
            if out <= 0 {
                return Err(AppError::BadRequest("Số tiền quy đổi quá nhỏ".into()));
            }
            let carry_vnd = out * to_rate.buy_rate;
            let spread = vnd_gross - carry_vnd;
            (out, to_rate.sell_rate, vnd_gross, carry_vnd, spread)
        };

    let from_new = from_acc.balance - req.from_amount;
    let to_new = to_acc.balance + to_amount;

    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(from_new)
        .bind(from_acc.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(to_new)
        .bind(to_acc.id)
        .execute(&mut *tx)
        .await?;

    let created_at = now_iso();
    sqlx::query(
        "INSERT INTO account_entries (account_id, direction, amount, balance_after, description, created_at) VALUES (?, 'DEBIT', ?, ?, ?, ?)",
    )
    .bind(from_acc.id)
    .bind(req.from_amount)
    .bind(from_new)
    .bind(format!(
        "Quy đổi ngoại tệ {} -> {} (tỷ giá {})",
        from_acc.currency, to_acc.currency, rate_used
    ))
    .bind(&created_at)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO account_entries (account_id, direction, amount, balance_after, description, created_at) VALUES (?, 'CREDIT', ?, ?, ?, ?)",
    )
    .bind(to_acc.id)
    .bind(to_amount)
    .bind(to_new)
    .bind(format!(
        "Nhận quy đổi ngoại tệ từ {} ({} {})",
        from_acc.account_number, req.from_amount, from_acc.currency
    ))
    .bind(&created_at)
    .execute(&mut *tx)
    .await?;

    let trade_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO fx_trades
            (customer_id, from_account_id, to_account_id, from_currency, to_currency,
             from_amount, to_amount, rate_used, spread_vnd, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        RETURNING id
        "#,
    )
    .bind(from_acc.customer_id)
    .bind(from_acc.id)
    .bind(to_acc.id)
    .bind(&from_acc.currency)
    .bind(&to_acc.currency)
    .bind(req.from_amount)
    .bind(to_amount)
    .bind(rate_used)
    .bind(spread_vnd)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    // GL cân đối tuyệt đối: DR 2000 (from_vnd_gl) = CR 2000 (to_vnd_gl) + spread (4200/5200)
    let mut gl_lines: Vec<(&str, i64, i64)> = vec![
        ("2000", from_vnd_gl, 0),
        ("2000", 0, to_vnd_gl),
    ];
    if spread_vnd > 0 {
        gl_lines.push(("4200", 0, spread_vnd));
    } else if spread_vnd < 0 {
        gl_lines.push(("5200", -spread_vnd, 0));
    }

    post_journal(
        &mut tx,
        &format!("FX-{}", trade_id),
        &format!(
            "Quy đổi {} {} -> {} {} (TK {} -> {})",
            req.from_amount,
            from_acc.currency,
            to_amount,
            to_acc.currency,
            from_acc.account_number,
            to_acc.account_number
        ),
        &cfg.business_date,
        &gl_lines,
    )
    .await?;

    let trade: FxTradeView = sqlx::query_as(
        r#"
        SELECT t.id, t.customer_id, c.full_name AS customer_name,
               t.from_account_id, fa.account_number AS from_account_number,
               t.to_account_id, ta.account_number AS to_account_number,
               t.from_currency, t.to_currency, t.from_amount, t.to_amount,
               t.rate_used, t.spread_vnd, t.created_at
        FROM fx_trades t
        JOIN customers c ON c.id = t.customer_id
        JOIN accounts fa ON fa.id = t.from_account_id
        JOIN accounts ta ON ta.id = t.to_account_id
        WHERE t.id = ?
        "#,
    )
    .bind(trade_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    // Đồng bộ chính xác lên RAM ledger
    state.engine.record_withdraw(from_acc.id, req.from_amount);
    state.engine.record_deposit(to_acc.id, to_amount);

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "FX_EXCHANGE",
        "FX_TRADE",
        trade_id,
        &ip,
        json!({
            "from": format!("{} {}", req.from_amount, from_acc.currency),
            "to": format!("{} {}", to_amount, to_acc.currency),
            "rate_used": rate_used,
            "spread_vnd": spread_vnd
        }),
    )
    .await?;

    Ok(Json(trade))
}

/// GET /api/fx/trades
pub async fn list_trades(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<FxTradeView>>> {
    let rows: Vec<FxTradeView> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
        sqlx::query_as(
            r#"
            SELECT t.id, t.customer_id, c.full_name AS customer_name,
                   t.from_account_id, fa.account_number AS from_account_number,
                   t.to_account_id, ta.account_number AS to_account_number,
                   t.from_currency, t.to_currency, t.from_amount, t.to_amount,
                   t.rate_used, t.spread_vnd, t.created_at
            FROM fx_trades t
            JOIN customers c ON c.id = t.customer_id
            JOIN accounts fa ON fa.id = t.from_account_id
            JOIN accounts ta ON ta.id = t.to_account_id
            WHERE t.customer_id = ?
            ORDER BY t.id DESC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT t.id, t.customer_id, c.full_name AS customer_name,
                   t.from_account_id, fa.account_number AS from_account_number,
                   t.to_account_id, ta.account_number AS to_account_number,
                   t.from_currency, t.to_currency, t.from_amount, t.to_amount,
                   t.rate_used, t.spread_vnd, t.created_at
            FROM fx_trades t
            JOIN customers c ON c.id = t.customer_id
            JOIN accounts fa ON fa.id = t.from_account_id
            JOIN accounts ta ON ta.id = t.to_account_id
            ORDER BY t.id DESC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(rows))
}

// ============================================================================
// Fee Schedules, Customer Tiers, Transaction Limits
// ============================================================================

/// GET /api/fees
pub async fn list_fees(
    State(state): State<AppState>,
    _user: AuthUser,
) -> AppResult<Json<Vec<FeeScheduleView>>> {
    let rows: Vec<FeeScheduleView> = sqlx::query_as(
        "SELECT code, name, flat_fee, rate_bps, min_fee, max_fee FROM fee_schedules ORDER BY code ASC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

/// PUT /api/fees/{code}
pub async fn update_fee(
    State(state): State<AppState>,
    user: AuthUser,
    Path(code): Path<String>,
    Json(req): Json<UpdateFeeScheduleRequest>,
) -> AppResult<Json<FeeScheduleView>> {
    require_permission(&user, "config.manage")?;
    if req.flat_fee < 0 || req.rate_bps < 0 || req.min_fee < 0 || req.max_fee < req.min_fee {
        return Err(AppError::BadRequest(
            "Tham số phí phải >= 0 và max_fee >= min_fee".into(),
        ));
    }

    let upper = code.trim().to_uppercase();
    let res = sqlx::query(
        "UPDATE fee_schedules SET flat_fee = ?, rate_bps = ?, min_fee = ?, max_fee = ? WHERE code = ?",
    )
    .bind(req.flat_fee)
    .bind(req.rate_bps)
    .bind(req.min_fee)
    .bind(req.max_fee)
    .bind(&upper)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Không tìm thấy biểu phí '{}'", upper)));
    }

    let fee: FeeScheduleView = sqlx::query_as(
        "SELECT code, name, flat_fee, rate_bps, min_fee, max_fee FROM fee_schedules WHERE code = ?",
    )
    .bind(&upper)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(fee))
}

/// PATCH /api/customers/{id}/tier
pub async fn update_customer_tier(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateCustomerTierRequest>,
) -> AppResult<Json<CustomerView>> {
    require_permission(&user, "customers.manage")?;
    let tier = req.tier.trim().to_uppercase();
    if !matches!(tier.as_str(), "STANDARD" | "GOLD" | "VIP") {
        return Err(AppError::BadRequest(
            "Hạng khách hàng phải là STANDARD, GOLD hoặc VIP".into(),
        ));
    }

    let res = sqlx::query("UPDATE customers SET tier = ? WHERE id = ?")
        .bind(&tier)
        .bind(id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Không tìm thấy khách hàng #{}", id)));
    }

    let customer: CustomerView = sqlx::query_as(
        r#"
        SELECT c.id, c.customer_code, c.full_name, c.phone, c.national_id,
               c.branch_id, b.name AS branch_name, c.kyc_status, c.tier, c.created_at
        FROM customers c
        JOIN branches b ON b.id = c.branch_id
        WHERE c.id = ?
        "#,
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(customer))
}

/// GET /api/limits
pub async fn list_limits(
    State(state): State<AppState>,
    _user: AuthUser,
) -> AppResult<Json<Vec<TransactionLimitView>>> {
    let rows: Vec<TransactionLimitView> = sqlx::query_as(
        "SELECT id, tier, channel, per_tx_limit, daily_limit FROM transaction_limits ORDER BY id ASC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

/// PUT /api/limits/{id}
pub async fn update_limit(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateLimitRequest>,
) -> AppResult<Json<TransactionLimitView>> {
    require_permission(&user, "config.manage")?;
    if req.per_tx_limit <= 0 || req.daily_limit < req.per_tx_limit {
        return Err(AppError::BadRequest(
            "Hạn mức phải > 0 và daily_limit >= per_tx_limit".into(),
        ));
    }

    let res = sqlx::query(
        "UPDATE transaction_limits SET per_tx_limit = ?, daily_limit = ? WHERE id = ?",
    )
    .bind(req.per_tx_limit)
    .bind(req.daily_limit)
    .bind(id)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Không tìm thấy hạn mức #{}", id)));
    }

    let row: TransactionLimitView = sqlx::query_as(
        "SELECT id, tier, channel, per_tx_limit, daily_limit FROM transaction_limits WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(row))
}
