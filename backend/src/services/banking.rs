use chrono::{Duration, Months, NaiveDate, Utc};
use serde_json::json;
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::{
    auth::AuthUser,
    engine::CoreEngine,
    error::{AppError, AppResult},
    models::{
        AccountEntryRow, AccountEntryView, AccountRow, AccountView, AmountRequest, ApprovalView,
        CreateLoanRequest, CreateSavingsRequest, DepositResponse, EodResponse, LoanView,
        PendingApprovalResponse, RepayLoanResponse, SavingsView, SystemConfig, TransferRequest,
        TransferResponse, WithdrawResponse,
    },
    services::{aml::check_blacklist_conn, gl::post_journal},
    vn_words::to_vietnamese_words,
};

pub fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

pub fn add_months(date_str: &str, months: i64) -> AppResult<String> {
    let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
        .map_err(|e| AppError::Internal(format!("Ngày nghiệp vụ không hợp lệ: {}", e)))?;
    let next = date
        .checked_add_months(Months::new(months as u32))
        .ok_or_else(|| AppError::BadRequest("Số tháng vượt quá giới hạn ngày".into()))?;
    Ok(next.format("%Y-%m-%d").to_string())
}

pub async fn get_config_conn(conn: &mut SqliteConnection) -> AppResult<SystemConfig> {
    let cfg: SystemConfig = sqlx::query_as(
        "SELECT business_date, min_balance, maker_checker_threshold, penalty_rate_bps FROM system_config WHERE id = 1",
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(cfg)
}

pub fn to_account_view(row: AccountRow, min_balance: i64) -> AccountView {
    let balance_words = if row.currency == "VND" {
        to_vietnamese_words(row.balance)
    } else {
        let base = to_vietnamese_words(row.balance);
        format!("{} {}", base.trim_end_matches(" đồng"), row.currency)
    };
    let effective_min = if row.currency == "VND" { min_balance } else { 0 };
    AccountView {
        id: row.id,
        account_number: row.account_number,
        customer_id: row.customer_id,
        customer_name: row.customer_name,
        branch_id: row.branch_id,
        branch_name: row.branch_name,
        account_type: row.account_type,
        currency: row.currency,
        balance: row.balance,
        balance_words,
        min_balance: effective_min,
        overdraft_limit: row.overdraft_limit,
        status: row.status,
    }
}

/// Ngưỡng số dư thấp nhất cho phép sau khi ghi nợ (âm nếu có hạn mức thấu chi > 0).
pub fn min_allowed_balance(acc: &AccountRow, cfg_min_balance: i64) -> i64 {
    if acc.overdraft_limit > 0 {
        -acc.overdraft_limit
    } else if acc.currency == "VND" {
        cfg_min_balance
    } else {
        0
    }
}

pub fn to_entry_view(row: AccountEntryRow) -> AccountEntryView {
    let amount_words = to_vietnamese_words(row.amount);
    AccountEntryView {
        id: row.id,
        account_id: row.account_id,
        direction: row.direction,
        amount: row.amount,
        amount_words,
        balance_after: row.balance_after,
        description: row.description,
        created_at: row.created_at,
    }
}

pub async fn fetch_account_row_by_id(
    conn: &mut SqliteConnection,
    account_id: i64,
) -> AppResult<AccountRow> {
    sqlx::query_as(
        r#"
        SELECT
            a.id, a.account_number, a.customer_id, c.full_name AS customer_name,
            a.branch_id, b.name AS branch_name, a.account_type, a.currency, a.balance,
            a.overdraft_limit, a.status
        FROM accounts a
        JOIN customers c ON c.id = a.customer_id
        JOIN branches b ON b.id = a.branch_id
        WHERE a.id = ?
        "#,
    )
    .bind(account_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy tài khoản #{}", account_id)))
}

#[derive(FromRow)]
struct CustomerKycTier {
    kyc_status: String,
    tier: String,
}

async fn fetch_customer_kyc_tier(
    conn: &mut SqliteConnection,
    customer_id: i64,
) -> AppResult<CustomerKycTier> {
    sqlx::query_as("SELECT kyc_status, tier FROM customers WHERE id = ?")
        .bind(customer_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy khách hàng #{}", customer_id)))
}

async fn fetch_customer_kyc(conn: &mut SqliteConnection, customer_id: i64) -> AppResult<String> {
    Ok(fetch_customer_kyc_tier(conn, customer_id).await?.kyc_status)
}

#[derive(FromRow)]
pub struct FxRatePair {
    pub buy_rate: i64,
    pub sell_rate: i64,
}

pub async fn fetch_fx_rate_pair(
    conn: &mut SqliteConnection,
    currency: &str,
) -> AppResult<FxRatePair> {
    sqlx::query_as("SELECT buy_rate, sell_rate FROM fx_rates WHERE code = ?")
        .bind(currency)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| AppError::BadRequest(format!("Loại tiền tệ '{}' không được hỗ trợ", currency)))
}

#[derive(FromRow)]
struct LimitPair {
    per_tx_limit: i64,
    daily_limit: i64,
}

async fn enforce_transaction_limit(
    conn: &mut SqliteConnection,
    account: &AccountRow,
    tier: &str,
    channel: &str,
    amount: i64,
) -> AppResult<()> {
    let rate = fetch_fx_rate_pair(conn, &account.currency).await?;
    let vnd_amount = if account.currency == "VND" {
        amount
    } else {
        amount.saturating_mul(rate.sell_rate)
    };

    let limit: Option<LimitPair> = sqlx::query_as(
        "SELECT per_tx_limit, daily_limit FROM transaction_limits WHERE tier = ? AND channel = ?",
    )
    .bind(tier)
    .bind(channel)
    .fetch_optional(&mut *conn)
    .await?;

    let Some(lim) = limit else {
        return Ok(());
    };

    if vnd_amount > lim.per_tx_limit {
        return Err(AppError::BadRequest(format!(
            "Giao dịch vượt hạn mức mỗi lần ({} VND cho hạng {} / kênh {})",
            lim.per_tx_limit, tier, channel
        )));
    }

    let today = Utc::now().format("%Y-%m-%d").to_string();
    let today_debits: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount), 0) FROM account_entries WHERE account_id = ? AND direction = 'DEBIT' AND substr(created_at, 1, 10) = ?",
    )
    .bind(account.id)
    .bind(&today)
    .fetch_one(&mut *conn)
    .await?;

    let today_vnd = if account.currency == "VND" {
        today_debits
    } else {
        today_debits.saturating_mul(rate.sell_rate)
    };

    if today_vnd.saturating_add(vnd_amount) > lim.daily_limit {
        return Err(AppError::BadRequest(format!(
            "Giao dịch vượt hạn mức ngày ({} VND cho hạng {} / kênh {})",
            lim.daily_limit, tier, channel
        )));
    }

    Ok(())
}

#[derive(FromRow)]
struct FeeRow {
    flat_fee: i64,
    rate_bps: i64,
    min_fee: i64,
    max_fee: i64,
}

async fn compute_transfer_fee(
    conn: &mut SqliteConnection,
    amount: i64,
    tier: &str,
) -> AppResult<i64> {
    let fee_opt: Option<FeeRow> = sqlx::query_as(
        "SELECT flat_fee, rate_bps, min_fee, max_fee FROM fee_schedules WHERE code = 'TRANSFER_INTERNAL'",
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(f) = fee_opt else {
        return Ok(0);
    };

    let raw = f.flat_fee + (amount * f.rate_bps / 10_000);
    let clamped = if f.max_fee > 0 {
        raw.clamp(f.min_fee, f.max_fee)
    } else {
        raw.max(f.min_fee)
    };

    let discounted = match tier {
        "VIP" => 0,
        "GOLD" => clamped * 50 / 100,
        _ => clamped,
    };

    Ok(discounted.max(0))
}

pub async fn insert_account_entry(
    conn: &mut SqliteConnection,
    account_id: i64,
    direction: &str,
    amount: i64,
    balance_after: i64,
    description: &str,
) -> AppResult<AccountEntryView> {
    let created_at = now_iso();
    let row: AccountEntryRow = sqlx::query_as(
        r#"
        INSERT INTO account_entries (account_id, direction, amount, balance_after, description, created_at)
        VALUES (?, ?, ?, ?, ?, ?)
        RETURNING id, account_id, direction, amount, balance_after, description, created_at
        "#,
    )
    .bind(account_id)
    .bind(direction)
    .bind(amount)
    .bind(balance_after)
    .bind(description)
    .bind(&created_at)
    .fetch_one(&mut *conn)
    .await?;

    Ok(to_entry_view(row))
}

// ============================================================================
// Deposit & Withdraw
// ============================================================================

pub async fn deposit(
    pool: &SqlitePool,
    engine: &CoreEngine,
    account_id: i64,
    req: AmountRequest,
) -> AppResult<DepositResponse> {
    if req.amount <= 0 {
        return Err(AppError::BadRequest("Số tiền nộp phải lớn hơn 0".into()));
    }

    let mut tx = pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let mut acc = fetch_account_row_by_id(&mut tx, account_id).await?;

    if acc.status != "ACTIVE" {
        return Err(AppError::BadRequest("Tài khoản không ở trạng thái hoạt động".into()));
    }
    check_blacklist_conn(&mut tx, &[&acc.account_number], &[acc.customer_id]).await?;
    let kyc = fetch_customer_kyc(&mut tx, acc.customer_id).await?;
    if kyc == "FROZEN" {
        return Err(AppError::BadRequest("Khách hàng đang bị phong tỏa KYC".into()));
    }

    let new_balance = acc.balance + req.amount;
    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(new_balance)
        .bind(account_id)
        .execute(&mut *tx)
        .await?;
    acc.balance = new_balance;

    let desc = req
        .description
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Nộp tiền mặt tại quầy".to_string());

    let entry = insert_account_entry(&mut tx, account_id, "CREDIT", req.amount, new_balance, &desc).await?;

    let rate = fetch_fx_rate_pair(&mut tx, &acc.currency).await?;
    let gl_vnd = if acc.currency == "VND" {
        req.amount
    } else {
        req.amount * rate.buy_rate
    };

    post_journal(
        &mut tx,
        &format!("DEP-{}", entry.id),
        &format!("Nộp tiền vào TK {} ({}): {}", acc.account_number, acc.currency, desc),
        &cfg.business_date,
        &[("1000", gl_vnd, 0), ("2000", 0, gl_vnd)],
    )
    .await?;

    tx.commit().await?;
    engine.record_deposit(account_id, req.amount);

    Ok(DepositResponse {
        status: "COMPLETED".into(),
        account: to_account_view(acc, cfg.min_balance),
        entry,
    })
}

pub async fn withdraw(
    pool: &SqlitePool,
    engine: &CoreEngine,
    user: &AuthUser,
    account_id: i64,
    req: AmountRequest,
) -> AppResult<WithdrawResponse> {
    if req.amount <= 0 {
        return Err(AppError::BadRequest("Số tiền rút phải lớn hơn 0".into()));
    }

    let mut tx = pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let mut acc = fetch_account_row_by_id(&mut tx, account_id).await?;

    if acc.status != "ACTIVE" {
        return Err(AppError::BadRequest("Tài khoản không ở trạng thái hoạt động".into()));
    }
    check_blacklist_conn(&mut tx, &[&acc.account_number], &[acc.customer_id]).await?;
    let cust = fetch_customer_kyc_tier(&mut tx, acc.customer_id).await?;
    if cust.kyc_status != "VERIFIED" {
        return Err(AppError::BadRequest(format!(
            "Khách hàng có trạng thái KYC '{}' — chỉ tài khoản VERIFIED mới được rút tiền",
            cust.kyc_status
        )));
    }
    let min_req = min_allowed_balance(&acc, cfg.min_balance);
    if acc.balance - req.amount < min_req {
        return Err(AppError::BadRequest(format!(
            "Số dư không đủ (giới hạn số dư tối thiểu cho phép: {} {})",
            min_req, acc.currency
        )));
    }

    enforce_transaction_limit(&mut tx, &acc, &cust.tier, "COUNTER", req.amount).await?;

    let desc = req
        .description
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Rút tiền mặt tại quầy".to_string());

    // Maker-Checker: nếu Giao dịch viên (MAKER) rút >= ngưỡng thì đưa vào hàng đợi duyệt.
    if user.role == "MAKER" && req.amount >= cfg.maker_checker_threshold {
        let payload = json!({
            "account_id": acc.id,
            "account_number": acc.account_number,
            "amount": req.amount,
            "description": desc,
        });
        let summary = format!("Rút tiền lớn {} VND từ TK {}", req.amount, acc.account_number);
        let created_at = now_iso();

        let approval_id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO approval_requests (request_type, payload_json, summary, amount, status, maker_id, created_at)
            VALUES ('LARGE_WITHDRAWAL', ?, ?, ?, 'PENDING', ?, ?)
            RETURNING id
            "#,
        )
        .bind(payload.to_string())
        .bind(summary)
        .bind(req.amount)
        .bind(user.id)
        .bind(created_at)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        return Ok(WithdrawResponse::PendingApproval {
            status: "PENDING_APPROVAL".into(),
            approval_id,
        });
    }

    let new_balance = acc.balance - req.amount;
    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(new_balance)
        .bind(account_id)
        .execute(&mut *tx)
        .await?;
    acc.balance = new_balance;

    let entry = insert_account_entry(&mut tx, account_id, "DEBIT", req.amount, new_balance, &desc).await?;

    let rate = fetch_fx_rate_pair(&mut tx, &acc.currency).await?;
    let gl_vnd = if acc.currency == "VND" {
        req.amount
    } else {
        req.amount * rate.buy_rate
    };

    post_journal(
        &mut tx,
        &format!("WDR-{}", entry.id),
        &format!("Rút tiền từ TK {} ({}): {}", acc.account_number, acc.currency, desc),
        &cfg.business_date,
        &[("2000", gl_vnd, 0), ("1000", 0, gl_vnd)],
    )
    .await?;

    tx.commit().await?;
    engine.record_withdraw(account_id, req.amount);

    Ok(WithdrawResponse::Completed {
        status: "COMPLETED".into(),
        account: to_account_view(acc, cfg.min_balance),
    })
}

// ============================================================================
// Transfers (with Idempotency Key)
// ============================================================================

#[derive(FromRow)]
struct ExistingTransferRow {
    from_account_id: i64,
    response_json: String,
}

pub async fn transfer(
    pool: &SqlitePool,
    engine: &CoreEngine,
    user: &AuthUser,
    req: TransferRequest,
    idempotency_key: String,
) -> AppResult<TransferResponse> {
    if idempotency_key.trim().is_empty() {
        return Err(AppError::BadRequest("Thiếu idempotency_key".into()));
    }
    if req.amount <= 0 {
        return Err(AppError::BadRequest("Số tiền chuyển phải lớn hơn 0".into()));
    }
    if req.from_account_number.trim() == req.to_account_number.trim() {
        return Err(AppError::BadRequest(
            "Tài khoản nguồn và tài khoản đích không được trùng nhau".into(),
        ));
    }

    let mut tx = pool.begin().await?;

    // 1. Kiểm tra idempotency replay trước
    let existing: Option<ExistingTransferRow> = sqlx::query_as(
        "SELECT from_account_id, response_json FROM transfers WHERE idempotency_key = ?",
    )
    .bind(&idempotency_key)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(found) = existing {
        if user.is_customer() {
            let from_acc = fetch_account_row_by_id(&mut tx, found.from_account_id).await?;
            if Some(from_acc.customer_id) != user.customer_id {
                return Err(AppError::Forbidden("Không có quyền truy cập giao dịch này".into()));
            }
        }
        let mut resp: TransferResponse = serde_json::from_str(&found.response_json)
            .map_err(|e| AppError::Internal(format!("Lỗi đọc cache idempotency: {}", e)))?;
        resp.idempotent_replay = true;
        return Ok(resp);
    }

    let cfg = get_config_conn(&mut tx).await?;

    // 2. Lấy tài khoản nguồn & đích
    let from_acc: AccountRow = sqlx::query_as(
        r#"
        SELECT a.id, a.account_number, a.customer_id, c.full_name AS customer_name,
               a.branch_id, b.name AS branch_name, a.account_type, a.currency, a.balance,
               a.overdraft_limit, a.status
        FROM accounts a
        JOIN customers c ON c.id = a.customer_id
        JOIN branches b ON b.id = a.branch_id
        WHERE a.account_number = ?
        "#,
    )
    .bind(req.from_account_number.trim())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        AppError::NotFound(format!(
            "Không tìm thấy tài khoản nguồn '{}'",
            req.from_account_number
        ))
    })?;

    if user.is_customer() && Some(from_acc.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được chuyển tiền từ tài khoản của chính mình".into(),
        ));
    }

    let to_acc: AccountRow = sqlx::query_as(
        r#"
        SELECT a.id, a.account_number, a.customer_id, c.full_name AS customer_name,
               a.branch_id, b.name AS branch_name, a.account_type, a.currency, a.balance,
               a.overdraft_limit, a.status
        FROM accounts a
        JOIN customers c ON c.id = a.customer_id
        JOIN branches b ON b.id = a.branch_id
        WHERE a.account_number = ?
        "#,
    )
    .bind(req.to_account_number.trim())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        AppError::NotFound(format!(
            "Không tìm thấy tài khoản đích '{}'",
            req.to_account_number
        ))
    })?;

    if from_acc.status != "ACTIVE" || to_acc.status != "ACTIVE" {
        return Err(AppError::BadRequest(
            "Một trong hai tài khoản không ở trạng thái hoạt động".into(),
        ));
    }
    if from_acc.currency != to_acc.currency {
        return Err(AppError::BadRequest(format!(
            "Hai tài khoản khác loại tiền tệ ({} vs {}) — vui lòng dùng chức năng Quy đổi ngoại tệ (FX)",
            from_acc.currency, to_acc.currency
        )));
    }

    check_blacklist_conn(
        &mut tx,
        &[&from_acc.account_number, &to_acc.account_number],
        &[from_acc.customer_id, to_acc.customer_id],
    )
    .await?;

    let from_cust = fetch_customer_kyc_tier(&mut tx, from_acc.customer_id).await?;
    if from_cust.kyc_status != "VERIFIED" {
        return Err(AppError::BadRequest(format!(
            "Tài khoản nguồn có trạng thái KYC '{}' — không thể chuyển khoản",
            from_cust.kyc_status
        )));
    }

    let channel = if user.is_customer() { "IB" } else { "COUNTER" };
    enforce_transaction_limit(&mut tx, &from_acc, &from_cust.tier, channel, req.amount).await?;

    let fee = if from_acc.currency == "VND" {
        compute_transfer_fee(&mut tx, req.amount, &from_cust.tier).await?
    } else {
        0
    };
    let total_debit = req.amount + fee;

    let min_req = min_allowed_balance(&from_acc, cfg.min_balance);
    if from_acc.balance - total_debit < min_req {
        return Err(AppError::BadRequest(format!(
            "Số dư không đủ (cần {} + phí {} = {} {}, giới hạn tối thiểu {} {})",
            req.amount, fee, total_debit, from_acc.currency, min_req, from_acc.currency
        )));
    }

    let from_after_transfer = from_acc.balance - req.amount;
    let from_new = from_acc.balance - total_debit;
    let to_new = to_acc.balance + req.amount;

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

    let desc = req
        .description
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Chuyển khoản nội bộ".to_string());

    insert_account_entry(
        &mut tx,
        from_acc.id,
        "DEBIT",
        req.amount,
        from_after_transfer,
        &format!("Chuyển khoản đến {} ({}): {}", to_acc.account_number, to_acc.customer_name, desc),
    )
    .await?;

    if fee > 0 {
        insert_account_entry(
            &mut tx,
            from_acc.id,
            "DEBIT",
            fee,
            from_new,
            &format!("Phí chuyển khoản nội bộ (Hạng {})", from_cust.tier),
        )
        .await?;
    }

    insert_account_entry(
        &mut tx,
        to_acc.id,
        "CREDIT",
        req.amount,
        to_new,
        &format!("Nhận tiền từ {} ({}): {}", from_acc.account_number, from_acc.customer_name, desc),
    )
    .await?;

    let created_at = now_iso();
    let transfer_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO transfers (from_account_id, to_account_id, amount, description, idempotency_key, response_json, created_at)
        VALUES (?, ?, ?, ?, ?, '{}', ?)
        RETURNING id
        "#,
    )
    .bind(from_acc.id)
    .bind(to_acc.id)
    .bind(req.amount)
    .bind(&desc)
    .bind(&idempotency_key)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    let resp = TransferResponse {
        status: "COMPLETED".into(),
        transfer_id,
        from_balance: from_new,
        to_balance: to_new,
        fee,
        idempotent_replay: false,
    };

    let resp_json = serde_json::to_string(&resp)
        .map_err(|e| AppError::Internal(format!("Serialize transfer response error: {}", e)))?;

    sqlx::query("UPDATE transfers SET response_json = ? WHERE id = ?")
        .bind(resp_json)
        .bind(transfer_id)
        .execute(&mut *tx)
        .await?;

    let rate = fetch_fx_rate_pair(&mut tx, &from_acc.currency).await?;
    let gl_principal = if from_acc.currency == "VND" {
        req.amount
    } else {
        req.amount * rate.buy_rate
    };
    let mut gl_lines: Vec<(&str, i64, i64)> = vec![
        ("2000", gl_principal + fee, 0),
        ("2000", 0, gl_principal),
    ];
    if fee > 0 {
        gl_lines.push(("4300", 0, fee));
    }

    post_journal(
        &mut tx,
        &format!("TRF-{}", transfer_id),
        &format!(
            "Chuyển khoản {} -> {}: {}",
            from_acc.account_number, to_acc.account_number, desc
        ),
        &cfg.business_date,
        &gl_lines,
    )
    .await?;

    tx.commit().await?;
    if fee > 0 {
        engine.record_withdraw(from_acc.id, total_debit);
        engine.record_deposit(to_acc.id, req.amount);
    } else {
        engine.record_transfer(from_acc.id, to_acc.id, req.amount);
    }
    Ok(resp)
}

// ============================================================================
// Savings Deposits
// ============================================================================

pub async fn fetch_savings_view(conn: &mut SqliteConnection, id: i64) -> AppResult<SavingsView> {
    sqlx::query_as(
        r#"
        SELECT
            s.id, s.deposit_code, s.customer_id, c.full_name AS customer_name,
            s.source_account_id, a.account_number AS source_account_number,
            s.principal, s.term_months, s.annual_rate_bps, s.accrued_interest,
            s.days_elapsed, s.start_date, s.maturity_date, s.status
        FROM savings_deposits s
        JOIN customers c ON c.id = s.customer_id
        JOIN accounts a ON a.id = s.source_account_id
        WHERE s.id = ?
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy sổ tiết kiệm #{}", id)))
}

pub async fn open_savings(
    pool: &SqlitePool,
    engine: &CoreEngine,
    user: &AuthUser,
    req: CreateSavingsRequest,
) -> AppResult<SavingsView> {
    if req.principal <= 0 {
        return Err(AppError::BadRequest("Số tiền gửi tiết kiệm phải lớn hơn 0".into()));
    }

    let annual_rate_bps = match req.term_months {
        3 => 450_i64,
        6 => 550_i64,
        12 => 650_i64,
        _ => {
            return Err(AppError::BadRequest(
                "Kỳ hạn tiết kiệm chỉ hỗ trợ 3, 6 hoặc 12 tháng".into(),
            ));
        }
    };

    let mut tx = pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let acc = fetch_account_row_by_id(&mut tx, req.source_account_id).await?;

    if user.is_customer() && Some(acc.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được mở sổ tiết kiệm từ tài khoản của chính mình".into(),
        ));
    }

    if acc.status != "ACTIVE" {
        return Err(AppError::BadRequest("Tài khoản nguồn không hoạt động".into()));
    }
    let kyc = fetch_customer_kyc(&mut tx, acc.customer_id).await?;
    if kyc != "VERIFIED" {
        return Err(AppError::BadRequest("Khách hàng chưa xác thực KYC".into()));
    }
    if acc.balance - req.principal < cfg.min_balance {
        return Err(AppError::BadRequest(format!(
            "Số dư không đủ để gửi tiết kiệm (tối thiểu duy trì {} VND)",
            cfg.min_balance
        )));
    }

    let new_balance = acc.balance - req.principal;
    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(new_balance)
        .bind(acc.id)
        .execute(&mut *tx)
        .await?;

    let start_date = cfg.business_date.clone();
    let maturity_date = add_months(&start_date, req.term_months)?;
    let next_seq: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) + 1 FROM savings_deposits")
        .fetch_one(&mut *tx)
        .await?;
    let deposit_code = format!("SAV-{:04}", next_seq);
    let created_at = now_iso();

    let sav_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO savings_deposits
            (deposit_code, customer_id, source_account_id, principal, term_months, annual_rate_bps,
             accrued_interest, days_elapsed, start_date, maturity_date, status, created_at)
        VALUES (?, ?, ?, ?, ?, ?, 0, 0, ?, ?, 'ACTIVE', ?)
        RETURNING id
        "#,
    )
    .bind(&deposit_code)
    .bind(acc.customer_id)
    .bind(acc.id)
    .bind(req.principal)
    .bind(req.term_months)
    .bind(annual_rate_bps)
    .bind(&start_date)
    .bind(&maturity_date)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    insert_account_entry(
        &mut tx,
        acc.id,
        "DEBIT",
        req.principal,
        new_balance,
        &format!("Mở sổ tiết kiệm {} ({} tháng)", deposit_code, req.term_months),
    )
    .await?;

    post_journal(
        &mut tx,
        &deposit_code,
        &format!("Mở sổ tiết kiệm {} từ TK {}", deposit_code, acc.account_number),
        &cfg.business_date,
        &[("2000", req.principal, 0), ("2100", 0, req.principal)],
    )
    .await?;

    let view = fetch_savings_view(&mut tx, sav_id).await?;
    tx.commit().await?;
    engine.record_withdraw(acc.id, req.principal);
    Ok(view)
}

pub async fn close_savings(
    pool: &SqlitePool,
    engine: &CoreEngine,
    user: &AuthUser,
    savings_id: i64,
) -> AppResult<SavingsView> {
    let mut tx = pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let sav = fetch_savings_view(&mut tx, savings_id).await?;

    if user.is_customer() && Some(sav.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được tất toán sổ tiết kiệm của chính mình".into(),
        ));
    }
    if sav.status != "ACTIVE" {
        return Err(AppError::BadRequest("Sổ tiết kiệm đã tất toán trước đó".into()));
    }

    let acc = fetch_account_row_by_id(&mut tx, sav.source_account_id).await?;
    let payout = sav.principal + sav.accrued_interest;
    let new_balance = acc.balance + payout;

    sqlx::query("UPDATE savings_deposits SET status = 'CLOSED' WHERE id = ?")
        .bind(savings_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(new_balance)
        .bind(acc.id)
        .execute(&mut *tx)
        .await?;

    insert_account_entry(
        &mut tx,
        acc.id,
        "CREDIT",
        payout,
        new_balance,
        &format!(
            "Tất toán sổ tiết kiệm {} (gốc {} + lãi {})",
            sav.deposit_code, sav.principal, sav.accrued_interest
        ),
    )
    .await?;

    post_journal(
        &mut tx,
        &format!("CLS-{}", sav.deposit_code),
        &format!("Tất toán sổ tiết kiệm {} về TK {}", sav.deposit_code, acc.account_number),
        &cfg.business_date,
        &[("2100", payout, 0), ("2000", 0, payout)],
    )
    .await?;

    let updated = fetch_savings_view(&mut tx, savings_id).await?;
    tx.commit().await?;
    engine.record_deposit(acc.id, payout);
    Ok(updated)
}

// ============================================================================
// Loans, Schedules, Repayments
// ============================================================================

pub async fn fetch_loan_view(conn: &mut SqliteConnection, loan_id: i64) -> AppResult<LoanView> {
    sqlx::query_as(
        r#"
        SELECT
            l.id, l.loan_code, l.customer_id, c.full_name AS customer_name,
            l.disbursement_account_id, a.account_number AS disbursement_account_number,
            l.principal, l.annual_rate_bps, l.term_months, l.method, l.status,
            l.outstanding_principal, l.debt_group, l.overdue_days, l.provision_amount, l.created_at
        FROM loans l
        JOIN customers c ON c.id = l.customer_id
        JOIN accounts a ON a.id = l.disbursement_account_id
        WHERE l.id = ?
        "#,
    )
    .bind(loan_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy khoản vay #{}", loan_id)))
}

pub async fn create_loan(
    pool: &SqlitePool,
    user: &AuthUser,
    req: CreateLoanRequest,
) -> AppResult<LoanView> {
    if req.principal <= 0 {
        return Err(AppError::BadRequest("Số tiền vay phải lớn hơn 0".into()));
    }
    if req.annual_rate_bps < 0 {
        return Err(AppError::BadRequest("Lãi suất không hợp lệ".into()));
    }
    if req.term_months <= 0 || req.term_months > 360 {
        return Err(AppError::BadRequest("Kỳ hạn vay phải từ 1 đến 360 tháng".into()));
    }
    let method = req.method.to_uppercase();
    if method != "FLAT" && method != "DECLINING" {
        return Err(AppError::BadRequest(
            "Phương pháp tính lãi phải là FLAT hoặc DECLINING".into(),
        ));
    }

    if user.is_customer() && Some(req.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được đăng ký khoản vay cho chính mình".into(),
        ));
    }

    let mut tx = pool.begin().await?;
    let _kyc = fetch_customer_kyc(&mut tx, req.customer_id).await?;
    let acc = fetch_account_row_by_id(&mut tx, req.disbursement_account_id).await?;
    if acc.customer_id != req.customer_id {
        return Err(AppError::BadRequest(
            "Tài khoản giải ngân không thuộc khách hàng này".into(),
        ));
    }

    let next_seq: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) + 1 FROM loans")
        .fetch_one(&mut *tx)
        .await?;
    let loan_code = format!("LN-{:04}", next_seq);
    let created_at = now_iso();

    let loan_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO loans
            (loan_code, customer_id, disbursement_account_id, principal, annual_rate_bps, term_months,
             method, status, outstanding_principal, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, 'PENDING', ?, ?)
        RETURNING id
        "#,
    )
    .bind(&loan_code)
    .bind(req.customer_id)
    .bind(req.disbursement_account_id)
    .bind(req.principal)
    .bind(req.annual_rate_bps)
    .bind(req.term_months)
    .bind(&method)
    .bind(req.principal)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    let view = fetch_loan_view(&mut tx, loan_id).await?;
    tx.commit().await?;
    Ok(view)
}

pub async fn request_loan_disbursement(
    pool: &SqlitePool,
    user: &AuthUser,
    loan_id: i64,
) -> AppResult<PendingApprovalResponse> {
    let mut tx = pool.begin().await?;
    let loan = fetch_loan_view(&mut tx, loan_id).await?;
    if loan.status != "PENDING" {
        return Err(AppError::BadRequest(format!(
            "Khoản vay đang ở trạng thái '{}', không thể yêu cầu giải ngân",
            loan.status
        )));
    }
    let kyc = fetch_customer_kyc(&mut tx, loan.customer_id).await?;
    if kyc != "VERIFIED" {
        return Err(AppError::BadRequest(format!(
            "Khách hàng có trạng thái KYC '{}' — cần VERIFIED để giải ngân",
            kyc
        )));
    }

    sqlx::query("UPDATE loans SET status = 'PENDING_DISBURSEMENT' WHERE id = ?")
        .bind(loan_id)
        .execute(&mut *tx)
        .await?;

    let payload = json!({
        "loan_id": loan.id,
        "loan_code": loan.loan_code,
        "customer_name": loan.customer_name,
        "disbursement_account_number": loan.disbursement_account_number,
    });
    let summary = format!(
        "Giải ngân khoản vay {} ({} VND) cho {}",
        loan.loan_code, loan.principal, loan.customer_name
    );
    let created_at = now_iso();

    let approval_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO approval_requests (request_type, payload_json, summary, amount, status, maker_id, created_at)
        VALUES ('LOAN_DISBURSEMENT', ?, ?, ?, 'PENDING', ?, ?)
        RETURNING id
        "#,
    )
    .bind(payload.to_string())
    .bind(summary)
    .bind(loan.principal)
    .bind(user.id)
    .bind(created_at)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(PendingApprovalResponse {
        status: "PENDING_APPROVAL".into(),
        approval_id,
    })
}

#[derive(FromRow)]
struct ScheduleRow {
    id: i64,
    installment_no: i64,
    principal_due: i64,
    interest_due: i64,
    penalty_due: i64,
}

pub async fn repay_loan(
    pool: &SqlitePool,
    engine: &CoreEngine,
    user: &AuthUser,
    loan_id: i64,
    account_id_opt: Option<i64>,
) -> AppResult<RepayLoanResponse> {
    let mut tx = pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let loan = fetch_loan_view(&mut tx, loan_id).await?;

    if user.is_customer() && Some(loan.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được trả nợ cho khoản vay của chính mình".into(),
        ));
    }
    if loan.status != "ACTIVE" {
        return Err(AppError::BadRequest(format!(
            "Khoản vay đang ở trạng thái '{}', không thể thu nợ",
            loan.status
        )));
    }

    let inst: ScheduleRow = sqlx::query_as(
        r#"
        SELECT id, installment_no, principal_due, interest_due, penalty_due
        FROM loan_schedules
        WHERE loan_id = ? AND status != 'PAID'
        ORDER BY installment_no ASC
        LIMIT 1
        "#,
    )
    .bind(loan_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::BadRequest("Khoản vay không còn kỳ nào chưa thanh toán".into()))?;

    let pay_account_id = account_id_opt.unwrap_or(loan.disbursement_account_id);
    let acc = fetch_account_row_by_id(&mut tx, pay_account_id).await?;
    if user.is_customer() && Some(acc.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được dùng tài khoản của chính mình để trả nợ".into(),
        ));
    }
    if acc.status != "ACTIVE" {
        return Err(AppError::BadRequest("Tài khoản thanh toán không hoạt động".into()));
    }

    let total_due = inst.principal_due + inst.interest_due + inst.penalty_due;
    if acc.balance - total_due < cfg.min_balance {
        return Err(AppError::BadRequest(format!(
            "Số dư tài khoản không đủ để trả kỳ #{} (cần {} VND, tối thiểu duy trì {} VND)",
            inst.installment_no, total_due, cfg.min_balance
        )));
    }

    let new_balance = acc.balance - total_due;
    sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
        .bind(new_balance)
        .bind(acc.id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE loan_schedules SET status = 'PAID', paid_amount = ? WHERE id = ?")
        .bind(total_due)
        .bind(inst.id)
        .execute(&mut *tx)
        .await?;

    let new_outstanding = (loan.outstanding_principal - inst.principal_due).max(0);
    let remaining_unpaid: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM loan_schedules WHERE loan_id = ? AND status != 'PAID'",
    )
    .bind(loan_id)
    .fetch_one(&mut *tx)
    .await?;

    let new_loan_status = if remaining_unpaid == 0 {
        "PAID_OFF".to_string()
    } else {
        "ACTIVE".to_string()
    };

    sqlx::query("UPDATE loans SET outstanding_principal = ?, status = ? WHERE id = ?")
        .bind(new_outstanding)
        .bind(&new_loan_status)
        .bind(loan_id)
        .execute(&mut *tx)
        .await?;

    insert_account_entry(
        &mut tx,
        acc.id,
        "DEBIT",
        total_due,
        new_balance,
        &format!(
            "Thu nợ khoản vay {} kỳ {} (gốc {}, lãi {}, phạt {})",
            loan.loan_code, inst.installment_no, inst.principal_due, inst.interest_due, inst.penalty_due
        ),
    )
    .await?;

    // GL: DR 2000 = total_due | CR 1200 = principal_due, CR 4000 = interest_due, CR 4100 = penalty_due
    let mut lines: Vec<(&str, i64, i64)> = vec![("2000", total_due, 0)];
    if inst.principal_due > 0 {
        lines.push(("1200", 0, inst.principal_due));
    }
    if inst.interest_due > 0 {
        lines.push(("4000", 0, inst.interest_due));
    }
    if inst.penalty_due > 0 {
        lines.push(("4100", 0, inst.penalty_due));
    }

    post_journal(
        &mut tx,
        &format!("REP-{}-{}", loan.loan_code, inst.installment_no),
        &format!("Thu nợ khoản vay {} kỳ {}", loan.loan_code, inst.installment_no),
        &cfg.business_date,
        &lines,
    )
    .await?;

    tx.commit().await?;
    engine.record_withdraw(acc.id, total_due);

    Ok(RepayLoanResponse {
        status: "PAID".into(),
        installment_no: inst.installment_no,
        paid_amount: total_due,
        loan_status: new_loan_status,
        outstanding_principal: new_outstanding,
    })
}

// ============================================================================
// Maker-Checker Approvals (4-Eyes Principle)
// ============================================================================

pub async fn fetch_approval_view(
    conn: &mut SqliteConnection,
    approval_id: i64,
) -> AppResult<ApprovalView> {
    sqlx::query_as(
        r#"
        SELECT
            ar.id, ar.request_type, ar.payload_json, ar.summary, ar.amount, ar.status,
            ar.maker_id, m.full_name AS maker_name,
            ar.checker_id, c.full_name AS checker_name,
            ar.reject_reason, ar.created_at, ar.decided_at
        FROM approval_requests ar
        JOIN users m ON m.id = ar.maker_id
        LEFT JOIN users c ON c.id = ar.checker_id
        WHERE ar.id = ?
        "#,
    )
    .bind(approval_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("Không tìm thấy yêu cầu duyệt #{}", approval_id)))
}

async fn generate_loan_schedule(
    conn: &mut SqliteConnection,
    loan: &LoanView,
    start_date: &str,
) -> AppResult<()> {
    let n = loan.term_months;
    let base_principal = loan.principal / n;
    let remainder = loan.principal % n;

    for k in 1..=n {
        // Cộng phần dư chia nguyên vào kỳ cuối để SUM(principal_due) == principal tuyệt đối!
        let principal_due = if k == n {
            base_principal + remainder
        } else {
            base_principal
        };

        let interest_due = if loan.method == "FLAT" {
            loan.principal * loan.annual_rate_bps / 10_000 / 12
        } else {
            let remaining = loan.principal - base_principal * (k - 1);
            remaining * loan.annual_rate_bps / 10_000 / 12
        };

        let due_date = add_months(start_date, k)?;

        sqlx::query(
            r#"
            INSERT INTO loan_schedules
                (loan_id, installment_no, due_date, principal_due, interest_due, penalty_due, paid_amount, status)
            VALUES (?, ?, ?, ?, ?, 0, 0, 'PENDING')
            "#,
        )
        .bind(loan.id)
        .bind(k)
        .bind(&due_date)
        .bind(principal_due)
        .bind(interest_due)
        .execute(&mut *conn)
        .await?;
    }

    Ok(())
}

pub async fn approve_request(
    pool: &SqlitePool,
    engine: &CoreEngine,
    checker: &AuthUser,
    approval_id: i64,
) -> AppResult<ApprovalView> {
    let mut tx = pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;
    let approval = fetch_approval_view(&mut tx, approval_id).await?;

    if approval.status != "PENDING" {
        return Err(AppError::BadRequest(format!(
            "Yêu cầu #{} đã được xử lý ({})",
            approval_id, approval.status
        )));
    }

    // Nguyên tắc 4 mắt (4-eyes): Maker không được tự duyệt lệnh mình tạo.
    if approval.maker_id == checker.id {
        return Err(AppError::Forbidden(
            "Vi phạm nguyên tắc 4 mắt (4-eyes): Người tạo lệnh không được tự phê duyệt lệnh của chính mình".into(),
        ));
    }

    let payload: serde_json::Value = serde_json::from_str(&approval.payload_json)
        .map_err(|e| AppError::Internal(format!("Payload approval không hợp lệ: {}", e)))?;

    let ram_sync: (bool, i64, i64);

    match approval.request_type.as_str() {
        "LARGE_WITHDRAWAL" => {
            let account_id = payload["account_id"]
                .as_i64()
                .ok_or_else(|| AppError::Internal("Thiếu account_id trong payload".into()))?;
            let amount = payload["amount"]
                .as_i64()
                .ok_or_else(|| AppError::Internal("Thiếu amount trong payload".into()))?;
            let desc = payload["description"]
                .as_str()
                .unwrap_or("Rút tiền lớn đã duyệt");

            let acc = fetch_account_row_by_id(&mut tx, account_id).await?;
            let kyc = fetch_customer_kyc(&mut tx, acc.customer_id).await?;
            if kyc != "VERIFIED" {
                return Err(AppError::BadRequest("Khách hàng không còn trạng thái VERIFIED".into()));
            }
            if acc.balance - amount < cfg.min_balance {
                return Err(AppError::BadRequest(
                    "Số dư tài khoản hiện tại không còn đủ để thực hiện rút tiền".into(),
                ));
            }

            let new_balance = acc.balance - amount;
            sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
                .bind(new_balance)
                .bind(acc.id)
                .execute(&mut *tx)
                .await?;

            let entry = insert_account_entry(
                &mut tx,
                acc.id,
                "DEBIT",
                amount,
                new_balance,
                &format!("{} (Duyệt #{})", desc, approval_id),
            )
            .await?;

            post_journal(
                &mut tx,
                &format!("WDR-APR-{}", entry.id),
                &format!("Rút tiền lớn TK {} (Approval #{})", acc.account_number, approval_id),
                &cfg.business_date,
                &[("2000", amount, 0), ("1000", 0, amount)],
            )
            .await?;
            ram_sync = (false, acc.id, amount);
        }
        "LOAN_DISBURSEMENT" => {
            let loan_id = payload["loan_id"]
                .as_i64()
                .ok_or_else(|| AppError::Internal("Thiếu loan_id trong payload".into()))?;

            let loan = fetch_loan_view(&mut tx, loan_id).await?;
            if loan.status != "PENDING_DISBURSEMENT" {
                return Err(AppError::BadRequest(format!(
                    "Khoản vay đang ở trạng thái '{}', không thể giải ngân",
                    loan.status
                )));
            }
            let kyc = fetch_customer_kyc(&mut tx, loan.customer_id).await?;
            if kyc != "VERIFIED" {
                return Err(AppError::BadRequest("Khách hàng chưa xác thực KYC".into()));
            }

            let acc = fetch_account_row_by_id(&mut tx, loan.disbursement_account_id).await?;
            let new_balance = acc.balance + loan.principal;

            sqlx::query("UPDATE accounts SET balance = ? WHERE id = ?")
                .bind(new_balance)
                .bind(acc.id)
                .execute(&mut *tx)
                .await?;

            sqlx::query(
                "UPDATE loans SET status = 'ACTIVE', outstanding_principal = ? WHERE id = ?",
            )
            .bind(loan.principal)
            .bind(loan.id)
            .execute(&mut *tx)
            .await?;

            generate_loan_schedule(&mut tx, &loan, &cfg.business_date).await?;

            insert_account_entry(
                &mut tx,
                acc.id,
                "CREDIT",
                loan.principal,
                new_balance,
                &format!("Giải ngân khoản vay {}", loan.loan_code),
            )
            .await?;

            post_journal(
                &mut tx,
                &format!("DISB-{}", loan.loan_code),
                &format!("Giải ngân khoản vay {} vào TK {}", loan.loan_code, acc.account_number),
                &cfg.business_date,
                &[("1200", loan.principal, 0), ("2000", 0, loan.principal)],
            )
            .await?;
            ram_sync = (true, acc.id, loan.principal);
        }
        other => {
            return Err(AppError::Internal(format!(
                "Loại approval không hỗ trợ: {}",
                other
            )));
        }
    }

    let decided_at = now_iso();
    sqlx::query(
        "UPDATE approval_requests SET status = 'APPROVED', checker_id = ?, decided_at = ? WHERE id = ?",
    )
    .bind(checker.id)
    .bind(&decided_at)
    .bind(approval_id)
    .execute(&mut *tx)
    .await?;

    let updated = fetch_approval_view(&mut tx, approval_id).await?;
    tx.commit().await?;
    let (is_deposit, acc_id, amt) = ram_sync;
    if is_deposit {
        engine.record_deposit(acc_id, amt);
    } else {
        engine.record_withdraw(acc_id, amt);
    }
    Ok(updated)
}

pub async fn reject_request(
    pool: &SqlitePool,
    checker: &AuthUser,
    approval_id: i64,
    reason: String,
) -> AppResult<ApprovalView> {
    let mut tx = pool.begin().await?;
    let approval = fetch_approval_view(&mut tx, approval_id).await?;

    if approval.status != "PENDING" {
        return Err(AppError::BadRequest(format!(
            "Yêu cầu #{} đã được xử lý ({})",
            approval_id, approval.status
        )));
    }
    if approval.maker_id == checker.id {
        return Err(AppError::Forbidden(
            "Vi phạm nguyên tắc 4 mắt (4-eyes): Người tạo lệnh không được tự từ chối lệnh của chính mình".into(),
        ));
    }

    let clean_reason = if reason.trim().is_empty() {
        "Từ chối bởi kiểm soát viên".to_string()
    } else {
        reason.trim().to_string()
    };

    if approval.request_type == "LOAN_DISBURSEMENT" {
        let payload: serde_json::Value = serde_json::from_str(&approval.payload_json)
            .map_err(|e| AppError::Internal(format!("Payload approval không hợp lệ: {}", e)))?;
        if let Some(loan_id) = payload["loan_id"].as_i64() {
            sqlx::query("UPDATE loans SET status = 'REJECTED' WHERE id = ?")
                .bind(loan_id)
                .execute(&mut *tx)
                .await?;
        }
    }

    let decided_at = now_iso();
    sqlx::query(
        "UPDATE approval_requests SET status = 'REJECTED', checker_id = ?, reject_reason = ?, decided_at = ? WHERE id = ?",
    )
    .bind(checker.id)
    .bind(clean_reason)
    .bind(&decided_at)
    .bind(approval_id)
    .execute(&mut *tx)
    .await?;

    let updated = fetch_approval_view(&mut tx, approval_id).await?;
    tx.commit().await?;
    Ok(updated)
}

// ============================================================================
// End of Day (EOD) Batch Processing
// ============================================================================

#[derive(FromRow)]
struct ActiveSavingsRow {
    id: i64,
    principal: i64,
    annual_rate_bps: i64,
}

#[derive(FromRow)]
struct OverdueScheduleRow {
    id: i64,
    principal_due: i64,
    interest_due: i64,
    status: String,
}

#[derive(FromRow)]
struct ActiveLoanProvisionRow {
    id: i64,
    loan_code: String,
    outstanding_principal: i64,
    provision_amount: i64,
}

#[derive(FromRow)]
struct StandingOrderDueRow {
    id: i64,
    from_account_id: i64,
    to_account_number: String,
    amount: i64,
    frequency_days: i64,
    next_run_date: String,
    description: String,
}

fn classify_debt_group(overdue_days: i64) -> (i64, i64) {
    match overdue_days {
        0..=9 => (1, 0),
        10..=90 => (2, 5),
        91..=180 => (3, 20),
        181..=360 => (4, 50),
        _ => (5, 100),
    }
}

pub async fn run_eod(pool: &SqlitePool, engine: &CoreEngine, days: i64) -> AppResult<EodResponse> {
    if days <= 0 || days > 3650 {
        return Err(AppError::BadRequest(
            "Số ngày EOD phải nằm trong khoảng 1..3650".into(),
        ));
    }

    let mut tx = pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;

    let current_date = NaiveDate::parse_from_str(&cfg.business_date, "%Y-%m-%d")
        .map_err(|e| AppError::Internal(format!("Lỗi parse business_date: {}", e)))?;
    let new_date = current_date + Duration::days(days);
    let new_business_date = new_date.format("%Y-%m-%d").to_string();

    sqlx::query("UPDATE system_config SET business_date = ? WHERE id = 1")
        .bind(&new_business_date)
        .execute(&mut *tx)
        .await?;

    // 1. Tính lãi dự chi cho toàn bộ sổ tiết kiệm ACTIVE
    let active_savings: Vec<ActiveSavingsRow> = sqlx::query_as(
        "SELECT id, principal, annual_rate_bps FROM savings_deposits WHERE status = 'ACTIVE'",
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut savings_updated: i64 = 0;
    let mut total_interest_accrued: i64 = 0;

    for sav in active_savings {
        let interest = sav.principal * sav.annual_rate_bps * days / 10_000 / 365;
        sqlx::query(
            "UPDATE savings_deposits SET accrued_interest = accrued_interest + ?, days_elapsed = days_elapsed + ? WHERE id = ?",
        )
        .bind(interest)
        .bind(days)
        .bind(sav.id)
        .execute(&mut *tx)
        .await?;

        savings_updated += 1;
        total_interest_accrued += interest;
    }

    if total_interest_accrued > 0 {
        post_journal(
            &mut tx,
            &format!("EOD-{}", new_business_date),
            &format!("Dự chi lãi tiền gửi tiết kiệm cuối ngày (+{} ngày)", days),
            &new_business_date,
            &[
                ("5000", total_interest_accrued, 0),
                ("2100", 0, total_interest_accrued),
            ],
        )
        .await?;
    }

    // 2. Đánh dấu quá hạn (OVERDUE) các kỳ trả nợ chưa trả có due_date < new_business_date
    let unpaid_due: Vec<OverdueScheduleRow> = sqlx::query_as(
        r#"
        SELECT ls.id, ls.principal_due, ls.interest_due, ls.status
        FROM loan_schedules ls
        JOIN loans l ON l.id = ls.loan_id
        WHERE l.status = 'ACTIVE'
          AND ls.status IN ('PENDING', 'OVERDUE')
          AND ls.due_date < ?
        "#,
    )
    .bind(&new_business_date)
    .fetch_all(&mut *tx)
    .await?;

    let mut overdue_installments: i64 = 0;
    for inst in unpaid_due {
        // Chỉ cộng phí phạt một lần khi kỳ chuyển từ PENDING -> OVERDUE.
        if inst.status == "PENDING" {
            let penalty = (inst.principal_due + inst.interest_due) * cfg.penalty_rate_bps / 10_000;
            sqlx::query(
                "UPDATE loan_schedules SET status = 'OVERDUE', penalty_due = penalty_due + ? WHERE id = ?",
            )
            .bind(penalty)
            .bind(inst.id)
            .execute(&mut *tx)
            .await?;
            overdue_installments += 1;
        }
    }

    // 3. Phân loại nhóm nợ 1..5 & Trích lập dự phòng rủi ro tín dụng (DR 5100 / CR 2200)
    let active_loans: Vec<ActiveLoanProvisionRow> = sqlx::query_as(
        "SELECT id, loan_code, outstanding_principal, provision_amount FROM loans WHERE status = 'ACTIVE'",
    )
    .fetch_all(&mut *tx)
    .await?;

    for loan in active_loans {
        let min_unpaid_due: Option<String> = sqlx::query_scalar(
            "SELECT MIN(due_date) FROM loan_schedules WHERE loan_id = ? AND status != 'PAID' AND due_date < ?",
        )
        .bind(loan.id)
        .bind(&new_business_date)
        .fetch_one(&mut *tx)
        .await?;

        let overdue_days = match min_unpaid_due {
            Some(ref d_str) => NaiveDate::parse_from_str(d_str, "%Y-%m-%d")
                .map(|d| (new_date - d).num_days().max(0))
                .unwrap_or(0),
            None => 0,
        };

        let (debt_group, prov_pct) = classify_debt_group(overdue_days);
        let target_prov = loan.outstanding_principal * prov_pct / 100;
        let final_prov = target_prov.max(loan.provision_amount);

        sqlx::query(
            "UPDATE loans SET debt_group = ?, overdue_days = ?, provision_amount = ? WHERE id = ?",
        )
        .bind(debt_group)
        .bind(overdue_days)
        .bind(final_prov)
        .bind(loan.id)
        .execute(&mut *tx)
        .await?;

        if final_prov > loan.provision_amount {
            let delta = final_prov - loan.provision_amount;
            post_journal(
                &mut tx,
                &format!("PROV-{}-{}", loan.loan_code, new_business_date),
                &format!(
                    "Trích lập dự phòng rủi ro {} (Nhóm {}, quá hạn {} ngày)",
                    loan.loan_code, debt_group, overdue_days
                ),
                &new_business_date,
                &[("5100", delta, 0), ("2200", 0, delta)],
            )
            .await?;
        }
    }

    // 4. Thực thi các Lệnh chi định kỳ (Standing Orders) đến hạn (next_run_date <= new_business_date)
    let due_orders: Vec<StandingOrderDueRow> = sqlx::query_as(
        "SELECT id, from_account_id, to_account_number, amount, frequency_days, next_run_date, description FROM standing_orders WHERE status = 'ACTIVE' AND next_run_date <= ?",
    )
    .bind(&new_business_date)
    .fetch_all(&mut *tx)
    .await?;

    let mut ram_transfers: Vec<(i64, i64, i64)> = Vec::new();
    for ord in due_orders {
        if let Ok(from_acc) = fetch_account_row_by_id(&mut tx, ord.from_account_id).await
            && let Some(to_acc_id) = sqlx::query_scalar::<_, i64>(
                "SELECT id FROM accounts WHERE account_number = ? AND status = 'ACTIVE' AND currency = ?",
            )
            .bind(&ord.to_account_number)
            .bind(&from_acc.currency)
            .fetch_optional(&mut *tx)
            .await?
        {
            let min_req = min_allowed_balance(&from_acc, cfg.min_balance);
            if from_acc.status == "ACTIVE"
                && from_acc.id != to_acc_id
                && from_acc.balance - ord.amount >= min_req
            {
                let to_acc = fetch_account_row_by_id(&mut tx, to_acc_id).await?;
                let from_new = from_acc.balance - ord.amount;
                let to_new = to_acc.balance + ord.amount;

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

                insert_account_entry(
                    &mut tx,
                    from_acc.id,
                    "DEBIT",
                    ord.amount,
                    from_new,
                    &format!("Lệnh chi định kỳ #{}: {}", ord.id, ord.description),
                )
                .await?;
                insert_account_entry(
                    &mut tx,
                    to_acc.id,
                    "CREDIT",
                    ord.amount,
                    to_new,
                    &format!("Nhận lệnh chi định kỳ từ {}: {}", from_acc.account_number, ord.description),
                )
                .await?;

                let rate = fetch_fx_rate_pair(&mut tx, &from_acc.currency).await?;
                let gl_vnd = if from_acc.currency == "VND" {
                    ord.amount
                } else {
                    ord.amount * rate.buy_rate
                };
                post_journal(
                    &mut tx,
                    &format!("STO-{}-{}", ord.id, new_business_date),
                    &format!("Lệnh chi định kỳ #{} ({} -> {})", ord.id, from_acc.account_number, ord.to_account_number),
                    &new_business_date,
                    &[("2000", gl_vnd, 0), ("2000", 0, gl_vnd)],
                )
                .await?;

                ram_transfers.push((from_acc.id, to_acc.id, ord.amount));
            }
        }

        if let Ok(cur_next) = NaiveDate::parse_from_str(&ord.next_run_date, "%Y-%m-%d") {
            let next_run = (cur_next + Duration::days(ord.frequency_days.max(1)))
                .format("%Y-%m-%d")
                .to_string();
            sqlx::query("UPDATE standing_orders SET next_run_date = ? WHERE id = ?")
                .bind(&next_run)
                .bind(ord.id)
                .execute(&mut *tx)
                .await?;
        }
    }

    tx.commit().await?;

    for (from_id, to_id, amt) in ram_transfers {
        engine.record_transfer(from_id, to_id, amt);
    }

    Ok(EodResponse {
        business_date: new_business_date,
        savings_updated,
        total_interest_accrued,
        overdue_installments,
    })
}
