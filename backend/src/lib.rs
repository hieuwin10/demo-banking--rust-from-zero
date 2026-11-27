pub mod auth;
pub mod db;
pub mod engine;
pub mod error;
pub mod handlers;
pub mod models;
pub mod services;
pub mod vn_words;

use axum::{
    Router,
    routing::{delete, get, patch, post, put},
};
use tower_http::{cors::CorsLayer, trace::TraceLayer};

use crate::db::AppState;

/// Xây dựng Axum Router hoàn chỉnh (tách vào `lib.rs` để cả `main.rs` lẫn integration test đều tái sử dụng được).
pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(handlers::system::health))
        // Auth
        .route("/api/auth/login", post(handlers::auth::login))
        .route("/api/auth/me", get(handlers::auth::me))
        .route("/api/auth/logout", post(handlers::auth::logout))
        // Dashboard & System
        .route("/api/dashboard", get(handlers::system::dashboard))
        .route("/api/system/eod", post(handlers::system::run_eod))
        .route("/api/system/config", patch(handlers::system::update_config))
        // Branches & Customers
        .route(
            "/api/branches",
            get(handlers::system::list_branches).post(handlers::system::create_branch),
        )
        .route(
            "/api/customers",
            get(handlers::system::list_customers).post(handlers::system::create_customer),
        )
        .route("/api/customers/{id}/kyc", patch(handlers::system::update_kyc))
        // Accounts & Transfers
        .route(
            "/api/accounts",
            get(handlers::accounts::list_accounts).post(handlers::fx::create_account),
        )
        .route(
            "/api/accounts/lookup/{account_number}",
            get(handlers::accounts::lookup_account),
        )
        .route("/api/accounts/{id}/deposit", post(handlers::accounts::deposit))
        .route("/api/accounts/{id}/withdraw", post(handlers::accounts::withdraw))
        .route("/api/accounts/{id}/entries", get(handlers::accounts::list_entries))
        .route("/api/transfers", post(handlers::accounts::transfer))
        // Savings
        .route(
            "/api/savings",
            get(handlers::products::list_savings).post(handlers::products::open_savings),
        )
        .route("/api/savings/{id}/close", post(handlers::products::close_savings))
        // Loans
        .route(
            "/api/loans",
            get(handlers::products::list_loans).post(handlers::products::create_loan),
        )
        .route(
            "/api/loans/{id}/request-disbursement",
            post(handlers::products::request_disbursement),
        )
        .route(
            "/api/loans/{id}/schedule",
            get(handlers::products::get_loan_schedule),
        )
        .route("/api/loans/{id}/repay", post(handlers::products::repay_loan))
        // Maker-Checker Approvals
        .route("/api/approvals", get(handlers::products::list_approvals))
        .route("/api/approvals/{id}/approve", post(handlers::products::approve))
        .route("/api/approvals/{id}/reject", post(handlers::products::reject))
        // General Ledger
        .route("/api/gl/trial-balance", get(handlers::products::trial_balance))
        .route("/api/gl/journals", get(handlers::products::journals))
        // Wave 1: High-Speed RAM/WAL Engine
        .route("/api/engine/metrics", get(handlers::engine::metrics))
        .route("/api/engine/benchmark", post(handlers::engine::benchmark))
        // Wave 1: Immutable Hash-Chained Audit Log
        .route("/api/audit-logs", get(handlers::audit::list))
        .route("/api/audit-logs/verify", get(handlers::audit::verify))
        // Wave 1: Staff Management & Fine-Grained RBAC
        .route(
            "/api/admin/staff",
            get(handlers::admin::list_staff).post(handlers::admin::create_staff),
        )
        .route("/api/admin/staff/{id}", patch(handlers::admin::update_staff))
        .route("/api/admin/permissions", get(handlers::admin::list_permissions))
        .route(
            "/api/admin/roles/{role}/permissions",
            get(handlers::admin::get_role_permissions).put(handlers::admin::update_role_permissions),
        )
        .route("/api/admin/users/{id}/unlock", post(handlers::admin::unlock_user))
        // Wave 2: Security (Password & OTP 2FA)
        .route("/api/auth/change-password", post(handlers::auth::change_password))
        .route("/api/auth/otp/request", post(handlers::auth::otp_request))
        .route("/api/auth/otp/verify", post(handlers::auth::otp_verify))
        // Wave 2: Multi-Currency FX, Fees, Tiers, Limits
        .route("/api/fx/rates", get(handlers::fx::list_rates))
        .route("/api/fx/rates/{code}", put(handlers::fx::update_rate))
        .route("/api/fx/exchange", post(handlers::fx::exchange))
        .route("/api/fx/trades", get(handlers::fx::list_trades))
        .route("/api/fees", get(handlers::fx::list_fees))
        .route("/api/fees/{code}", put(handlers::fx::update_fee))
        .route("/api/customers/{id}/tier", patch(handlers::fx::update_customer_tier))
        .route("/api/limits", get(handlers::fx::list_limits))
        .route("/api/limits/{id}", put(handlers::fx::update_limit))
        // Wave 3: Cards, Overdraft, NPL, Standing Orders, Bills, Corporate Payroll
        .route(
            "/api/cards",
            get(handlers::wave3::list_cards).post(handlers::wave3::create_card),
        )
        .route("/api/cards/{id}/status", patch(handlers::wave3::update_card_status))
        .route("/api/cards/{id}/spend", post(handlers::wave3::spend_card))
        .route("/api/cards/{id}/transactions", get(handlers::wave3::list_card_transactions))
        .route("/api/accounts/{id}/overdraft", patch(handlers::wave3::update_overdraft))
        .route("/api/loans/npl-summary", get(handlers::wave3::npl_summary))
        .route(
            "/api/standing-orders",
            get(handlers::wave3::list_standing_orders).post(handlers::wave3::create_standing_order),
        )
        .route("/api/standing-orders/{id}", delete(handlers::wave3::delete_standing_order))
        .route("/api/bills", get(handlers::wave3::list_bills))
        .route("/api/bills/pay", post(handlers::wave3::pay_bill))
        .route(
            "/api/corporate/payroll",
            get(handlers::wave3::list_payroll).post(handlers::wave3::execute_payroll),
        )
        // Wave 4: AML, Realtime WebSocket Notifications, Financial Reports, CSV Export
        .route(
            "/api/aml/blacklist",
            get(handlers::wave4::list_blacklist).post(handlers::wave4::create_blacklist),
        )
        .route("/api/aml/blacklist/{id}", delete(handlers::wave4::delete_blacklist))
        .route("/api/aml/alerts", get(handlers::wave4::list_aml_alerts))
        .route("/api/aml/alerts/{id}", patch(handlers::wave4::update_aml_alert))
        .route("/api/ws/notifications", get(handlers::wave4::ws_notifications))
        .route("/api/notifications", get(handlers::wave4::list_notifications))
        .route("/api/notifications/{id}/read", post(handlers::wave4::mark_notification_read))
        .route("/api/notifications/read-all", post(handlers::wave4::mark_all_notifications_read))
        .route("/api/reports/balance-sheet", get(handlers::wave4::report_balance_sheet))
        .route("/api/reports/income-statement", get(handlers::wave4::report_income_statement))
        .route("/api/reports/npl", get(handlers::wave4::report_npl))
        .route("/api/accounts/{id}/entries.csv", get(handlers::wave4::export_entries_csv))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
