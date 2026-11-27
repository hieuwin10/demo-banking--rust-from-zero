use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::json;

use crate::{
    auth::{AuthUser, require_permission, require_roles},
    db::AppState,
    error::{AppError, AppResult},
    models::{
        ApprovalView, CreateLoanRequest, CreateSavingsRequest, GlJournalView, LoanScheduleView,
        LoanView, PendingApprovalResponse, RejectApprovalRequest, RepayLoanRequest,
        RepayLoanResponse, SavingsView, TrialBalanceResponse,
    },
    services::{
        aml::push_notification,
        audit::{extract_ip, record_audit},
        banking::{
            approve_request, close_savings as close_savings_service,
            create_loan as create_loan_service, open_savings as open_savings_service,
            reject_request, repay_loan as repay_loan_service, request_loan_disbursement,
        },
        gl::{get_journals, get_trial_balance},
    },
};

// ============================================================================
// Savings
// ============================================================================

/// GET /api/savings
pub async fn list_savings(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<SavingsView>>> {
    require_permission(&user, "savings.manage")?;

    let rows: Vec<SavingsView> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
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
            WHERE s.customer_id = ?
            ORDER BY s.id DESC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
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
            ORDER BY s.id DESC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(rows))
}

/// POST /api/savings
pub async fn open_savings(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateSavingsRequest>,
) -> AppResult<Json<SavingsView>> {
    require_permission(&user, "savings.manage")?;
    let res = open_savings_service(&state.pool, &state.engine, &user, req).await?;
    Ok(Json(res))
}

/// POST /api/savings/{id}/close
pub async fn close_savings(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<SavingsView>> {
    require_permission(&user, "savings.manage")?;
    let res = close_savings_service(&state.pool, &state.engine, &user, id).await?;
    Ok(Json(res))
}

// ============================================================================
// Loans & Schedules
// ============================================================================

/// GET /api/loans
pub async fn list_loans(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<LoanView>>> {
    require_permission(&user, "loans.manage")?;

    let rows: Vec<LoanView> = if user.is_customer() {
        let cid = user.customer_id.unwrap_or(-1);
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
            WHERE l.customer_id = ?
            ORDER BY l.id DESC
            "#,
        )
        .bind(cid)
        .fetch_all(&state.pool)
        .await?
    } else {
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
            ORDER BY l.id DESC
            "#,
        )
        .fetch_all(&state.pool)
        .await?
    };

    Ok(Json(rows))
}

/// POST /api/loans
pub async fn create_loan(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateLoanRequest>,
) -> AppResult<Json<LoanView>> {
    require_permission(&user, "loans.manage")?;
    let res = create_loan_service(&state.pool, &user, req).await?;
    Ok(Json(res))
}

/// POST /api/loans/{id}/request-disbursement
pub async fn request_disbursement(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<PendingApprovalResponse>> {
    require_roles(&user, &["ADMIN", "MAKER"])?;
    require_permission(&user, "loans.manage")?;
    let res = request_loan_disbursement(&state.pool, &user, id).await?;
    Ok(Json(res))
}

/// GET /api/loans/{id}/schedule
pub async fn get_loan_schedule(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<Vec<LoanScheduleView>>> {
    require_permission(&user, "loans.manage")?;

    let owner_id: Option<i64> = sqlx::query_scalar("SELECT customer_id FROM loans WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;

    let loan_customer_id =
        owner_id.ok_or_else(|| AppError::NotFound(format!("Không tìm thấy khoản vay #{}", id)))?;

    if user.is_customer() && Some(loan_customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được xem lịch trả nợ khoản vay của chính mình".into(),
        ));
    }

    let rows: Vec<LoanScheduleView> = sqlx::query_as(
        r#"
        SELECT id, installment_no, due_date, principal_due, interest_due, penalty_due, paid_amount, status
        FROM loan_schedules
        WHERE loan_id = ?
        ORDER BY installment_no ASC
        "#,
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

/// POST /api/loans/{id}/repay
pub async fn repay_loan(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
    body: Option<Json<RepayLoanRequest>>,
) -> AppResult<Json<RepayLoanResponse>> {
    require_permission(&user, "loans.manage")?;
    let account_id = body.and_then(|Json(b)| b.account_id);
    let res = repay_loan_service(&state.pool, &state.engine, &user, id, account_id).await?;
    Ok(Json(res))
}

// ============================================================================
// Maker-Checker Approvals
// ============================================================================

/// GET /api/approvals
pub async fn list_approvals(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<ApprovalView>>> {
    require_roles(&user, &["ADMIN", "MAKER", "CHECKER"])?;

    let rows: Vec<ApprovalView> = sqlx::query_as(
        r#"
        SELECT
            ar.id, ar.request_type, ar.payload_json, ar.summary, ar.amount, ar.status,
            ar.maker_id, m.full_name AS maker_name,
            ar.checker_id, c.full_name AS checker_name,
            ar.reject_reason, ar.created_at, ar.decided_at
        FROM approval_requests ar
        JOIN users m ON m.id = ar.maker_id
        LEFT JOIN users c ON c.id = ar.checker_id
        ORDER BY ar.id DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

/// POST /api/approvals/{id}/approve
pub async fn approve(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Json<ApprovalView>> {
    require_permission(&user, "approvals.decide")?;
    let res = approve_request(&state.pool, &state.engine, &user, id).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "APPROVAL_APPROVE",
        "APPROVAL",
        id,
        &ip,
        json!({
            "request_type": res.request_type,
            "amount": res.amount,
            "maker_id": res.maker_id
        }),
    )
    .await?;

    push_notification(
        &state,
        res.maker_id,
        "Lệnh đã được phê duyệt",
        &format!("Yêu cầu #{}: {} đã được {} duyệt.", id, res.summary, user.full_name),
    )
    .await?;

    Ok(Json(res))
}

/// POST /api/approvals/{id}/reject
pub async fn reject(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<RejectApprovalRequest>,
) -> AppResult<Json<ApprovalView>> {
    require_permission(&user, "approvals.decide")?;
    let res = reject_request(&state.pool, &user, id, req.reason).await?;

    let ip = extract_ip(&headers);
    record_audit(
        &state,
        Some(user.id),
        &user.username,
        "APPROVAL_REJECT",
        "APPROVAL",
        id,
        &ip,
        json!({
            "request_type": res.request_type,
            "amount": res.amount,
            "reason": res.reject_reason
        }),
    )
    .await?;

    push_notification(
        &state,
        res.maker_id,
        "Lệnh bị từ chối",
        &format!(
            "Yêu cầu #{}: {} bị từ chối ({}).",
            id,
            res.summary,
            res.reject_reason.as_deref().unwrap_or("")
        ),
    )
    .await?;

    Ok(Json(res))
}

// ============================================================================
// General Ledger
// ============================================================================

/// GET /api/gl/trial-balance
pub async fn trial_balance(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<TrialBalanceResponse>> {
    require_permission(&user, "gl.read")?;
    let res = get_trial_balance(&state.pool).await?;
    Ok(Json(res))
}

/// GET /api/gl/journals
pub async fn journals(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<GlJournalView>>> {
    require_permission(&user, "gl.read")?;
    let res = get_journals(&state.pool).await?;
    Ok(Json(res))
}
