use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::{Value, json};

use crate::{
    auth::{AuthUser, hash_password, require_permission},
    db::AppState,
    error::{AppError, AppResult},
    models::{
        BranchView, CreateBranchRequest, CreateCustomerRequest, CreateCustomerResponse,
        CustomerView, DashboardResponse, EodRequest, EodResponse, SystemConfig,
        UpdateConfigRequest, UpdateKycRequest,
    },
    services::{
        audit::{extract_ip, record_audit},
        banking::{
            fetch_account_row_by_id, get_config_conn, now_iso, run_eod as run_eod_service,
            to_account_view,
        },
        gl::post_journal,
    },
};

/// GET /api/health
pub async fn health() -> Json<Value> {
    Json(json!({ "ok": true }))
}

/// GET /api/dashboard
pub async fn dashboard(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<DashboardResponse>> {
    require_permission(&user, "dashboard.read")?;

    let cfg: SystemConfig = sqlx::query_as(
        "SELECT business_date, min_balance, maker_checker_threshold, penalty_rate_bps FROM system_config WHERE id = 1",
    )
    .fetch_one(&state.pool)
    .await?;

    let total_customers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM customers")
        .fetch_one(&state.pool)
        .await?;
    let total_accounts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
        .fetch_one(&state.pool)
        .await?;
    let total_deposits: i64 =
        sqlx::query_scalar("SELECT COALESCE(SUM(balance), 0) FROM accounts WHERE status = 'ACTIVE'")
            .fetch_one(&state.pool)
            .await?;
    let total_savings: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(principal), 0) FROM savings_deposits WHERE status = 'ACTIVE'",
    )
    .fetch_one(&state.pool)
    .await?;
    let total_loans_outstanding: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(outstanding_principal), 0) FROM loans WHERE status = 'ACTIVE'",
    )
    .fetch_one(&state.pool)
    .await?;
    let pending_approvals: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM approval_requests WHERE status = 'PENDING'")
            .fetch_one(&state.pool)
            .await?;
    let total_debit: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(debit), 0) FROM gl_lines")
        .fetch_one(&state.pool)
        .await?;
    let total_credit: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(credit), 0) FROM gl_lines")
        .fetch_one(&state.pool)
        .await?;

    Ok(Json(DashboardResponse {
        business_date: cfg.business_date,
        total_customers,
        total_accounts,
        total_deposits,
        total_savings,
        total_loans_outstanding,
        pending_approvals,
        is_gl_balanced: total_debit == total_credit,
        min_balance: cfg.min_balance,
        maker_checker_threshold: cfg.maker_checker_threshold,
        penalty_rate_bps: cfg.penalty_rate_bps,
    }))
}

/// POST /api/system/eod
pub async fn run_eod(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(req): Json<EodRequest>,
) -> AppResult<Json<EodResponse>> {
    require_permission(&user, "eod.run")?;
    let res = run_eod_service(&state.pool, &state.engine, req.days).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "EOD_RUN",
        "SYSTEM",
        &res.business_date,
        &ip,
        json!({
            "days": req.days,
            "business_date": res.business_date,
            "savings_updated": res.savings_updated,
            "total_interest_accrued": res.total_interest_accrued,
            "overdue_installments": res.overdue_installments
        }),
    )
    .await?;

    Ok(Json(res))
}

/// PATCH /api/system/config
pub async fn update_config(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(req): Json<UpdateConfigRequest>,
) -> AppResult<Json<SystemConfig>> {
    require_permission(&user, "config.manage")?;

    if let Some(v) = req.min_balance
        && v < 0
    {
        return Err(AppError::BadRequest("min_balance phải >= 0".into()));
    }
    if let Some(v) = req.maker_checker_threshold
        && v < 0
    {
        return Err(AppError::BadRequest("maker_checker_threshold phải >= 0".into()));
    }
    if let Some(v) = req.penalty_rate_bps
        && v < 0
    {
        return Err(AppError::BadRequest("penalty_rate_bps phải >= 0".into()));
    }

    let mut tx = state.pool.begin().await?;
    let mut cfg = get_config_conn(&mut tx).await?;

    if let Some(v) = req.min_balance {
        cfg.min_balance = v;
    }
    if let Some(v) = req.maker_checker_threshold {
        cfg.maker_checker_threshold = v;
    }
    if let Some(v) = req.penalty_rate_bps {
        cfg.penalty_rate_bps = v;
    }

    sqlx::query(
        "UPDATE system_config SET min_balance = ?, maker_checker_threshold = ?, penalty_rate_bps = ? WHERE id = 1",
    )
    .bind(cfg.min_balance)
    .bind(cfg.maker_checker_threshold)
    .bind(cfg.penalty_rate_bps)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "CONFIG_UPDATE",
        "SYSTEM_CONFIG",
        "1",
        &ip,
        json!({
            "min_balance": cfg.min_balance,
            "maker_checker_threshold": cfg.maker_checker_threshold,
            "penalty_rate_bps": cfg.penalty_rate_bps
        }),
    )
    .await?;

    Ok(Json(cfg))
}

/// GET /api/branches
pub async fn list_branches(
    State(state): State<AppState>,
    _user: AuthUser,
) -> AppResult<Json<Vec<BranchView>>> {
    let rows: Vec<BranchView> = sqlx::query_as(
        r#"
        SELECT
            b.id, b.code, b.name, b.address,
            (SELECT COUNT(*) FROM customers c WHERE c.branch_id = b.id) AS customer_count,
            (SELECT COALESCE(SUM(a.balance), 0) FROM accounts a WHERE a.branch_id = b.id AND a.status = 'ACTIVE') AS total_balance
        FROM branches b
        ORDER BY b.id ASC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

/// POST /api/branches
pub async fn create_branch(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateBranchRequest>,
) -> AppResult<Json<BranchView>> {
    require_permission(&user, "branches.manage")?;
    if req.code.trim().is_empty() || req.name.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Mã và tên chi nhánh không được để trống".into(),
        ));
    }

    let created_at = now_iso();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO branches (code, name, address, created_at) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind(req.code.trim().to_uppercase())
    .bind(req.name.trim())
    .bind(req.address.trim())
    .bind(&created_at)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(BranchView {
        id,
        code: req.code.trim().to_uppercase(),
        name: req.name.trim().to_string(),
        address: req.address.trim().to_string(),
        customer_count: 0,
        total_balance: 0,
    }))
}

/// GET /api/customers
pub async fn list_customers(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<CustomerView>>> {
    let rows: Vec<CustomerView> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
        sqlx::query_as(
            r#"
            SELECT c.id, c.customer_code, c.full_name, c.phone, c.national_id,
                   c.branch_id, b.name AS branch_name, c.kyc_status, c.tier, c.created_at
            FROM customers c
            JOIN branches b ON b.id = c.branch_id
            WHERE c.id = ?
            ORDER BY c.id DESC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT c.id, c.customer_code, c.full_name, c.phone, c.national_id,
                   c.branch_id, b.name AS branch_name, c.kyc_status, c.tier, c.created_at
            FROM customers c
            JOIN branches b ON b.id = c.branch_id
            ORDER BY c.id DESC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(rows))
}

/// POST /api/customers
pub async fn create_customer(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateCustomerRequest>,
) -> AppResult<Json<CreateCustomerResponse>> {
    require_permission(&user, "customers.manage")?;

    if req.full_name.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Họ tên khách hàng không được để trống".into(),
        ));
    }
    let kyc_status = req
        .kyc_status
        .unwrap_or_else(|| "VERIFIED".to_string())
        .to_uppercase();
    if !matches!(kyc_status.as_str(), "PENDING" | "VERIFIED" | "FROZEN") {
        return Err(AppError::BadRequest(
            "kyc_status phải là PENDING, VERIFIED hoặc FROZEN".into(),
        ));
    }

    let initial_deposit = req.initial_deposit.unwrap_or(0);
    if initial_deposit < 0 {
        return Err(AppError::BadRequest("Số tiền nộp ban đầu phải >= 0".into()));
    }

    let mut tx = state.pool.begin().await?;
    let cfg = get_config_conn(&mut tx).await?;

    let branch_exists: Option<i64> = sqlx::query_scalar("SELECT id FROM branches WHERE id = ?")
        .bind(req.branch_id)
        .fetch_optional(&mut *tx)
        .await?;
    if branch_exists.is_none() {
        return Err(AppError::NotFound(format!(
            "Không tìm thấy chi nhánh #{}",
            req.branch_id
        )));
    }

    let next_seq: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) + 1 FROM customers")
        .fetch_one(&mut *tx)
        .await?;
    let customer_code = format!("CUS-{:04}", next_seq);
    let created_at = now_iso();

    let customer_id: i64 = sqlx::query_scalar(
        r#"
        INSERT INTO customers (customer_code, full_name, phone, national_id, branch_id, kyc_status, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        RETURNING id
        "#,
    )
    .bind(&customer_code)
    .bind(req.full_name.trim())
    .bind(req.phone.trim())
    .bind(req.national_id.trim())
    .bind(req.branch_id)
    .bind(&kyc_status)
    .bind(&created_at)
    .fetch_one(&mut *tx)
    .await?;

    let mut created_account = None;
    if req.create_checking_account.unwrap_or(false) {
        let next_acc_seq: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) + 1 FROM accounts")
            .fetch_one(&mut *tx)
            .await?;
        let account_number = format!("{}", 100_000 + next_acc_seq);

        let account_id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO accounts (account_number, customer_id, branch_id, account_type, balance, status, created_at)
            VALUES (?, ?, ?, 'CHECKING', ?, 'ACTIVE', ?)
            RETURNING id
            "#,
        )
        .bind(&account_number)
        .bind(customer_id)
        .bind(req.branch_id)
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
            .bind("Nộp tiền mở tài khoản thanh toán")
            .bind(&created_at)
            .execute(&mut *tx)
            .await?;

            post_journal(
                &mut tx,
                &format!("OPEN-ACC-{}", account_number),
                &format!("Mở tài khoản {} với số dư đầu kỳ", account_number),
                &cfg.business_date,
                &[("1000", initial_deposit, 0), ("2000", 0, initial_deposit)],
            )
            .await?;
        }

        let acc_row = fetch_account_row_by_id(&mut tx, account_id).await?;
        created_account = Some(to_account_view(acc_row, cfg.min_balance));
    }

    if let Some(username) = req.login_username.filter(|s| !s.trim().is_empty()) {
        let raw_pw = req
            .login_password
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "123456".to_string());
        let pw_hash = hash_password(&raw_pw);

        sqlx::query(
            "INSERT INTO users (username, password_hash, full_name, role, branch_id, customer_id, is_active, created_at) VALUES (?, ?, ?, 'CUSTOMER', ?, ?, 1, ?)",
        )
        .bind(username.trim())
        .bind(pw_hash)
        .bind(req.full_name.trim())
        .bind(req.branch_id)
        .bind(customer_id)
        .bind(&created_at)
        .execute(&mut *tx)
        .await?;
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
    .bind(customer_id)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    if let Some(ref acc) = created_account {
        state.engine.sync_account(acc.id, acc.balance);
    }

    Ok(Json(CreateCustomerResponse {
        customer,
        account: created_account,
    }))
}

/// PATCH /api/customers/{id}/kyc
pub async fn update_kyc(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<UpdateKycRequest>,
) -> AppResult<Json<CustomerView>> {
    require_permission(&user, "customers.kyc")?;

    let status = req.kyc_status.to_uppercase();
    if !matches!(status.as_str(), "PENDING" | "VERIFIED" | "FROZEN") {
        return Err(AppError::BadRequest(
            "kyc_status phải là PENDING, VERIFIED hoặc FROZEN".into(),
        ));
    }

    let res = sqlx::query("UPDATE customers SET kyc_status = ? WHERE id = ?")
        .bind(&status)
        .bind(id)
        .execute(&state.pool)
        .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!(
            "Không tìm thấy khách hàng #{}",
            id
        )));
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

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "KYC_UPDATE",
        "CUSTOMER",
        id,
        &ip,
        json!({ "customer_code": customer.customer_code, "kyc_status": customer.kyc_status }),
    )
    .await?;

    Ok(Json(customer))
}
