use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::json;

use crate::{
    auth::{AuthUser, require_permission},
    db::AppState,
    error::{AppError, AppResult},
    models::{
        AccountEntryRow, AccountEntryView, AccountLookupView, AccountRow, AccountView,
        AmountRequest, DepositResponse, TransferRequest, TransferResponse, WithdrawResponse,
    },
    services::{
        aml::{evaluate_post_tx_aml, notify_customer_by_account},
        audit::{extract_ip, record_audit},
        banking::{
            deposit as deposit_service, to_account_view, to_entry_view,
            transfer as transfer_service, withdraw as withdraw_service,
        },
    },
};

/// GET /api/accounts
pub async fn list_accounts(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<AccountView>>> {
    require_permission(&user, "accounts.read")?;

    let min_balance: i64 = sqlx::query_scalar("SELECT min_balance FROM system_config WHERE id = 1")
        .fetch_one(&state.pool)
        .await?;

    let rows: Vec<AccountRow> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
        sqlx::query_as(
            r#"
            SELECT a.id, a.account_number, a.customer_id, c.full_name AS customer_name,
                   a.branch_id, b.name AS branch_name, a.account_type, a.currency, a.balance,
                   a.overdraft_limit, a.status
            FROM accounts a
            JOIN customers c ON c.id = a.customer_id
            JOIN branches b ON b.id = a.branch_id
            WHERE a.customer_id = ?
            ORDER BY a.id ASC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query_as(
            r#"
            SELECT a.id, a.account_number, a.customer_id, c.full_name AS customer_name,
                   a.branch_id, b.name AS branch_name, a.account_type, a.currency, a.balance,
                   a.overdraft_limit, a.status
            FROM accounts a
            JOIN customers c ON c.id = a.customer_id
            JOIN branches b ON b.id = a.branch_id
            ORDER BY a.id ASC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    let views = rows
        .into_iter()
        .map(|r| to_account_view(r, min_balance))
        .collect();

    Ok(Json(views))
}

/// GET /api/accounts/lookup/{account_number}
pub async fn lookup_account(
    State(state): State<AppState>,
    user: AuthUser,
    Path(account_number): Path<String>,
) -> AppResult<Json<AccountLookupView>> {
    require_permission(&user, "accounts.read")?;

    let row: Option<AccountLookupView> = sqlx::query_as(
        r#"
        SELECT a.account_number, c.full_name AS customer_name, b.name AS branch_name, a.status
        FROM accounts a
        JOIN customers c ON c.id = a.customer_id
        JOIN branches b ON b.id = a.branch_id
        WHERE a.account_number = ?
        "#,
    )
    .bind(account_number.trim())
    .fetch_optional(&state.pool)
    .await?;

    let found = row.ok_or_else(|| {
        AppError::NotFound(format!("Không tìm thấy số tài khoản '{}'", account_number))
    })?;

    Ok(Json(found))
}

/// POST /api/accounts/{id}/deposit
pub async fn deposit(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<AmountRequest>,
) -> AppResult<Json<DepositResponse>> {
    require_permission(&user, "accounts.deposit")?;
    let amount = req.amount;
    let res = deposit_service(&state.pool, &state.engine, id, req).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "ACCOUNT_DEPOSIT",
        "ACCOUNT",
        id,
        &ip,
        json!({
            "account_number": res.account.account_number,
            "amount": amount,
            "balance_after": res.account.balance
        }),
    )
    .await?;

    evaluate_post_tx_aml(&state, id, &res.account.account_number, amount, false).await?;
    notify_customer_by_account(
        &state,
        id,
        "Biến động số dư (+)",
        &format!(
            "TK {} vừa nhận +{} {} (Số dư: {} {})",
            res.account.account_number, amount, res.account.currency, res.account.balance, res.account.currency
        ),
    )
    .await?;

    Ok(Json(res))
}

/// POST /api/accounts/{id}/withdraw
pub async fn withdraw(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<AmountRequest>,
) -> AppResult<Json<WithdrawResponse>> {
    require_permission(&user, "accounts.withdraw")?;
    let amount = req.amount;
    let res = withdraw_service(&state.pool, &state.engine, &user, id, req).await?;

    let ip = extract_ip(&headers);
    let payload = match &res {
        WithdrawResponse::Completed { account, .. } => json!({
            "status": "COMPLETED",
            "account_number": account.account_number,
            "amount": amount,
            "balance_after": account.balance
        }),
        WithdrawResponse::PendingApproval { approval_id, .. } => json!({
            "status": "PENDING_APPROVAL",
            "account_id": id,
            "amount": amount,
            "approval_id": approval_id
        }),
    };

    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "ACCOUNT_WITHDRAW",
        "ACCOUNT",
        id,
        &ip,
        payload,
    )
    .await?;

    if let WithdrawResponse::Completed { ref account, .. } = res {
        evaluate_post_tx_aml(&state, id, &account.account_number, amount, false).await?;
        notify_customer_by_account(
            &state,
            id,
            "Biến động số dư (-)",
            &format!(
                "TK {} rút -{} {} (Số dư: {} {})",
                account.account_number, amount, account.currency, account.balance, account.currency
            ),
        )
        .await?;
    }

    Ok(Json(res))
}

/// POST /api/transfers
pub async fn transfer(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(req): Json<TransferRequest>,
) -> AppResult<Json<TransferResponse>> {
    require_permission(&user, "transfers.create")?;

    let idempotency_key = req
        .idempotency_key
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            headers
                .get("Idempotency-Key")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_default();

    let from_acc = req.from_account_number.clone();
    let to_acc = req.to_account_number.clone();
    let amount = req.amount;

    let res = transfer_service(&state.pool, &state.engine, &user, req, idempotency_key).await?;

    if !res.idempotent_replay {
        let ip = extract_ip(&headers);
        record_audit(
            &state,
            Some(user.id),
            &user.username,
            "TRANSFER",
            "TRANSFER",
            res.transfer_id,
            &ip,
            json!({
                "from": from_acc,
                "to": to_acc,
                "amount": amount,
                "from_balance": res.from_balance,
                "to_balance": res.to_balance
            }),
        )
        .await?;

        if let Ok((from_id, to_id)) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT from_account_id, to_account_id FROM transfers WHERE id = ?",
        )
        .bind(res.transfer_id)
        .fetch_one(&state.pool)
        .await
        {
            evaluate_post_tx_aml(&state, from_id, &from_acc, amount, true).await?;
            notify_customer_by_account(
                &state,
                from_id,
                "Chuyển khoản thành công",
                &format!(
                    "TK {} chuyển -{} VND tới {} (Số dư: {} VND)",
                    from_acc, amount, to_acc, res.from_balance
                ),
            )
            .await?;
            notify_customer_by_account(
                &state,
                to_id,
                "Nhận tiền chuyển khoản",
                &format!(
                    "TK {} nhận +{} VND từ {} (Số dư: {} VND)",
                    to_acc, amount, from_acc, res.to_balance
                ),
            )
            .await?;
        }
    }

    Ok(Json(res))
}

/// GET /api/accounts/{id}/entries
pub async fn list_entries(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<Vec<AccountEntryView>>> {
    require_permission(&user, "accounts.read")?;

    let owner_id: Option<i64> = sqlx::query_scalar("SELECT customer_id FROM accounts WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;

    let owner_customer_id =
        owner_id.ok_or_else(|| AppError::NotFound(format!("Không tìm thấy tài khoản #{}", id)))?;

    if user.is_customer() && Some(owner_customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được xem sao kê tài khoản của chính mình".into(),
        ));
    }

    let rows: Vec<AccountEntryRow> = sqlx::query_as(
        r#"
        SELECT id, account_id, direction, amount, balance_after, description, created_at
        FROM account_entries
        WHERE account_id = ?
        ORDER BY id DESC
        "#,
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    let views = rows.into_iter().map(to_entry_view).collect();
    Ok(Json(views))
}
