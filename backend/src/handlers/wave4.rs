use axum::{
    Json,
    extract::{
        Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use sqlx::FromRow;

use crate::{
    auth::{AuthUser, require_roles},
    db::AppState,
    error::{AppError, AppResult},
    models::{
        AccountEntryRow, AmlAlertView, AmlAlertsQuery, BalanceSheetResponse, BlacklistEntryView,
        CreateBlacklistRequest, IncomeStatementResponse, LoanView, NotificationEvent,
        NotificationsListResponse, NplGroupSummary, NplReportResponse, NplSummaryResponse,
        ReportAccountLine, TrialBalanceRow, UpdateAmlAlertRequest,
    },
    services::banking::now_iso,
    vn_words::to_vietnamese_words,
};

// ============================================================================
// AML Blacklist & Alerts
// ============================================================================

/// GET /api/aml/blacklist
pub async fn list_blacklist(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<Vec<BlacklistEntryView>>> {
    if user.is_customer() {
        return Err(AppError::Forbidden("Chỉ nhân viên mới được xem danh sách đen AML".into()));
    }
    let rows: Vec<BlacklistEntryView> = sqlx::query_as(
        "SELECT id, entry_type, value, reason, created_at FROM blacklist_entries ORDER BY id DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

/// POST /api/aml/blacklist
pub async fn create_blacklist(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateBlacklistRequest>,
) -> AppResult<Json<BlacklistEntryView>> {
    require_roles(&user, &["ADMIN", "CHECKER"])?;
    let entry_type = req.entry_type.trim().to_uppercase();
    if entry_type != "ACCOUNT_NUMBER" && entry_type != "NATIONAL_ID" {
        return Err(AppError::BadRequest(
            "entry_type phải là ACCOUNT_NUMBER hoặc NATIONAL_ID".into(),
        ));
    }
    if req.value.trim().is_empty() || req.reason.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Giá trị và lý do không được để trống".into(),
        ));
    }

    let created_at = now_iso();
    let row: BlacklistEntryView = sqlx::query_as(
        r#"
        INSERT INTO blacklist_entries (entry_type, value, reason, created_at)
        VALUES (?, ?, ?, ?)
        RETURNING id, entry_type, value, reason, created_at
        "#,
    )
    .bind(&entry_type)
    .bind(req.value.trim())
    .bind(req.reason.trim())
    .bind(&created_at)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(row))
}

/// DELETE /api/aml/blacklist/{id}
pub async fn delete_blacklist(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<serde_json::Value>> {
    require_roles(&user, &["ADMIN", "CHECKER"])?;
    let res = sqlx::query("DELETE FROM blacklist_entries WHERE id = ?")
        .bind(id)
        .execute(&state.pool)
        .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Không tìm thấy mục blacklist #{}", id)));
    }
    Ok(Json(json!({ "ok": true })))
}

/// GET /api/aml/alerts?status=
pub async fn list_aml_alerts(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<AmlAlertsQuery>,
) -> AppResult<Json<Vec<AmlAlertView>>> {
    if user.is_customer() {
        return Err(AppError::Forbidden("Chỉ nhân viên mới được xem cảnh báo AML".into()));
    }
    let status_filter = q
        .status
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty());

    let rows: Vec<AmlAlertView> = sqlx::query_as(
        r#"
        SELECT aa.id, aa.account_id, a.account_number, c.full_name AS customer_name,
               aa.rule_code, aa.severity, aa.amount, aa.details, aa.status,
               aa.reviewed_by, aa.note, aa.created_at
        FROM aml_alerts aa
        JOIN accounts a ON a.id = aa.account_id
        JOIN customers c ON c.id = a.customer_id
        WHERE (? IS NULL OR aa.status = ?)
        ORDER BY aa.id DESC
        "#,
    )
    .bind(&status_filter)
    .bind(&status_filter)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows))
}

/// PATCH /api/aml/alerts/{id}
pub async fn update_aml_alert(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
    Json(req): Json<UpdateAmlAlertRequest>,
) -> AppResult<Json<AmlAlertView>> {
    require_roles(&user, &["ADMIN", "CHECKER"])?;
    let status = req.status.trim().to_uppercase();
    if !matches!(status.as_str(), "OPEN" | "REVIEWED" | "DISMISSED") {
        return Err(AppError::BadRequest(
            "Trạng thái cảnh báo phải là OPEN, REVIEWED hoặc DISMISSED".into(),
        ));
    }

    let note = req.note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let res = sqlx::query(
        "UPDATE aml_alerts SET status = ?, reviewed_by = ?, note = COALESCE(?, note) WHERE id = ?",
    )
    .bind(&status)
    .bind(user.id)
    .bind(&note)
    .bind(id)
    .execute(&state.pool)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Không tìm thấy cảnh báo AML #{}", id)));
    }

    let updated: AmlAlertView = sqlx::query_as(
        r#"
        SELECT aa.id, aa.account_id, a.account_number, c.full_name AS customer_name,
               aa.rule_code, aa.severity, aa.amount, aa.details, aa.status,
               aa.reviewed_by, aa.note, aa.created_at
        FROM aml_alerts aa
        JOIN accounts a ON a.id = aa.account_id
        JOIN customers c ON c.id = a.customer_id
        WHERE aa.id = ?
        "#,
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(updated))
}

// ============================================================================
// Realtime Notifications & WebSocket
// ============================================================================

#[derive(Deserialize)]
pub struct WsTokenQuery {
    pub token: String,
}

#[derive(FromRow)]
struct WsUserRow {
    id: i64,
    is_active: i64,
}

/// GET /api/ws/notifications?token=<bearer_token>
pub async fn ws_notifications(
    State(state): State<AppState>,
    Query(q): Query<WsTokenQuery>,
    ws: WebSocketUpgrade,
) -> AppResult<Response> {
    let row: Option<WsUserRow> = sqlx::query_as(
        r#"
        SELECT u.id, u.is_active
        FROM sessions s
        JOIN users u ON u.id = s.user_id
        WHERE s.token = ?
        "#,
    )
    .bind(q.token.trim())
    .fetch_optional(&state.pool)
    .await?;

    let user = row.ok_or_else(|| {
        AppError::Unauthorized("Token WebSocket không hợp lệ".into())
    })?;
    if user.is_active == 0 {
        return Err(AppError::Unauthorized("Tài khoản đã bị vô hiệu hóa".into()));
    }

    let uid = user.id;
    Ok(ws.on_upgrade(move |socket| handle_ws_connection(socket, state, uid)))
}

async fn handle_ws_connection(mut socket: WebSocket, state: AppState, user_id: i64) {
    let mut rx = state.notifier.subscribe();

    loop {
        tokio::select! {
            recv = rx.recv() => {
                match recv {
                    Ok(evt) if evt.user_id == user_id => {
                        if let Ok(text) = serde_json::to_string(&evt)
                            && socket.send(Message::Text(text.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }
}

/// GET /api/notifications
pub async fn list_notifications(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<NotificationsListResponse>> {
    let notifications: Vec<NotificationEvent> = sqlx::query_as(
        "SELECT id, user_id, title, message, is_read, created_at FROM notifications WHERE user_id = ? ORDER BY id DESC LIMIT 50",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;

    let unread_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE user_id = ? AND is_read = 0",
    )
    .bind(user.id)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(NotificationsListResponse {
        notifications,
        unread_count,
    }))
}

/// POST /api/notifications/{id}/read
pub async fn mark_notification_read(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Json<serde_json::Value>> {
    sqlx::query("UPDATE notifications SET is_read = 1 WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user.id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// POST /api/notifications/read-all
pub async fn mark_all_notifications_read(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<serde_json::Value>> {
    sqlx::query("UPDATE notifications SET is_read = 1 WHERE user_id = ?")
        .bind(user.id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

// ============================================================================
// Financial Reports & CSV Export
// ============================================================================

async fn fetch_gl_aggregates(pool: &sqlx::SqlitePool) -> AppResult<(String, Vec<TrialBalanceRow>)> {
    let business_date: String =
        sqlx::query_scalar("SELECT business_date FROM system_config WHERE id = 1")
            .fetch_one(pool)
            .await?;

    let rows: Vec<TrialBalanceRow> = sqlx::query_as(
        r#"
        SELECT ga.code, ga.name, ga.account_type,
               COALESCE(SUM(gl.debit), 0) AS total_debit,
               COALESCE(SUM(gl.credit), 0) AS total_credit
        FROM gl_accounts ga
        LEFT JOIN gl_lines gl ON gl.gl_code = ga.code
        GROUP BY ga.code, ga.name, ga.account_type
        ORDER BY ga.code ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    Ok((business_date, rows))
}

/// GET /api/reports/balance-sheet
pub async fn report_balance_sheet(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<BalanceSheetResponse>> {
    if user.is_customer() {
        return Err(AppError::Forbidden("Chỉ nhân viên mới được xem báo cáo tài chính".into()));
    }

    let (business_date, rows) = fetch_gl_aggregates(&state.pool).await?;
    let mut assets = Vec::new();
    let mut liabilities = Vec::new();
    let mut equity = Vec::new();
    let mut total_assets = 0_i64;
    let mut total_liabilities = 0_i64;
    let mut total_equity = 0_i64;
    let mut total_income = 0_i64;
    let mut total_expense = 0_i64;

    for r in rows {
        match r.account_type.as_str() {
            "ASSET" => {
                let bal = r.total_debit - r.total_credit;
                total_assets += bal;
                assets.push(ReportAccountLine {
                    code: r.code,
                    name: r.name,
                    balance: bal,
                });
            }
            "LIABILITY" => {
                let bal = r.total_credit - r.total_debit;
                total_liabilities += bal;
                liabilities.push(ReportAccountLine {
                    code: r.code,
                    name: r.name,
                    balance: bal,
                });
            }
            "EQUITY" => {
                let bal = r.total_credit - r.total_debit;
                total_equity += bal;
                equity.push(ReportAccountLine {
                    code: r.code,
                    name: r.name,
                    balance: bal,
                });
            }
            "INCOME" => {
                total_income += r.total_credit - r.total_debit;
            }
            "EXPENSE" => {
                total_expense += r.total_debit - r.total_credit;
            }
            _ => {}
        }
    }

    let net_income = total_income - total_expense;
    let total_liabilities_and_equity = total_liabilities + total_equity + net_income;

    Ok(Json(BalanceSheetResponse {
        business_date,
        assets,
        liabilities,
        equity,
        total_assets,
        total_liabilities,
        total_equity,
        net_income,
        total_liabilities_and_equity,
        is_balanced: total_assets == total_liabilities_and_equity,
    }))
}

/// GET /api/reports/income-statement
pub async fn report_income_statement(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<IncomeStatementResponse>> {
    if user.is_customer() {
        return Err(AppError::Forbidden("Chỉ nhân viên mới được xem báo cáo KQKD".into()));
    }

    let (business_date, rows) = fetch_gl_aggregates(&state.pool).await?;
    let mut incomes = Vec::new();
    let mut expenses = Vec::new();
    let mut total_income = 0_i64;
    let mut total_expense = 0_i64;

    for r in rows {
        match r.account_type.as_str() {
            "INCOME" => {
                let bal = r.total_credit - r.total_debit;
                total_income += bal;
                incomes.push(ReportAccountLine {
                    code: r.code,
                    name: r.name,
                    balance: bal,
                });
            }
            "EXPENSE" => {
                let bal = r.total_debit - r.total_credit;
                total_expense += bal;
                expenses.push(ReportAccountLine {
                    code: r.code,
                    name: r.name,
                    balance: bal,
                });
            }
            _ => {}
        }
    }

    Ok(Json(IncomeStatementResponse {
        business_date,
        incomes,
        expenses,
        total_income,
        total_expense,
        net_profit: total_income - total_expense,
    }))
}

#[derive(FromRow)]
struct NplRow {
    debt_group: i64,
    loan_count: i64,
    total_outstanding: i64,
    total_provision: i64,
}

/// GET /api/reports/npl
pub async fn report_npl(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<NplReportResponse>> {
    if user.is_customer() {
        return Err(AppError::Forbidden("Chỉ nhân viên mới được xem báo cáo NPL".into()));
    }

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

    let loans: Vec<LoanView> = sqlx::query_as(
        r#"
        SELECT l.id, l.loan_code, l.customer_id, c.full_name AS customer_name,
               l.disbursement_account_id, a.account_number AS disbursement_account_number,
               l.principal, l.annual_rate_bps, l.term_months, l.method, l.status,
               l.outstanding_principal, l.debt_group, l.overdue_days, l.provision_amount, l.created_at
        FROM loans l
        JOIN customers c ON c.id = l.customer_id
        JOIN accounts a ON a.id = l.disbursement_account_id
        WHERE l.status = 'ACTIVE'
        ORDER BY l.debt_group DESC, l.overdue_days DESC, l.id DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(NplReportResponse {
        summary: NplSummaryResponse {
            groups,
            total_outstanding,
            total_provision,
            npl_outstanding,
            npl_ratio_pct,
        },
        loans,
    }))
}

#[derive(FromRow)]
struct AccountOwnerRow {
    customer_id: i64,
    account_number: String,
}

fn csv_escape(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// GET /api/accounts/{id}/entries.csv
pub async fn export_entries_csv(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let owner: Option<AccountOwnerRow> =
        sqlx::query_as("SELECT customer_id, account_number FROM accounts WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?;

    let acc = owner.ok_or_else(|| AppError::NotFound(format!("Không tìm thấy tài khoản #{}", id)))?;
    if user.is_customer() && Some(acc.customer_id) != user.customer_id {
        return Err(AppError::Forbidden(
            "Khách hàng chỉ được xuất sao kê tài khoản của chính mình".into(),
        ));
    }

    let rows: Vec<AccountEntryRow> = sqlx::query_as(
        "SELECT id, account_id, direction, amount, balance_after, description, created_at FROM account_entries WHERE account_id = ? ORDER BY id DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    let mut csv = String::from("\u{FEFF}ID,Thời gian,Chiều,Số tiền (VND),Bằng chữ,Số dư sau GD,Nội dung\n");
    for r in rows {
        let words = to_vietnamese_words(r.amount);
        csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            r.id,
            csv_escape(&r.created_at),
            csv_escape(&r.direction),
            r.amount,
            csv_escape(&words),
            r.balance_after,
            csv_escape(&r.description)
        ));
    }

    let disposition = format!("attachment; filename=\"sao-ke-{}.csv\"", acc.account_number);
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        csv,
    )
        .into_response())
}
