use serde::{Deserialize, Serialize};
use sqlx::FromRow;

// ============================================================================
// Auth & User DTOs
// ============================================================================

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserInfo {
    pub id: i64,
    pub username: String,
    pub full_name: String,
    pub role: String,
    pub branch_id: i64,
    pub branch_name: String,
    pub customer_id: Option<i64>,
    pub is_active: bool,
    pub permissions: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub user: UserInfo,
}

// ============================================================================
// System Config & Dashboard & EOD
// ============================================================================

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SystemConfig {
    pub business_date: String,
    pub min_balance: i64,
    pub maker_checker_threshold: i64,
    pub penalty_rate_bps: i64,
}

#[derive(Debug, Deserialize)]
pub struct UpdateConfigRequest {
    pub min_balance: Option<i64>,
    pub maker_checker_threshold: Option<i64>,
    pub penalty_rate_bps: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct DashboardResponse {
    pub business_date: String,
    pub total_customers: i64,
    pub total_accounts: i64,
    pub total_deposits: i64,
    pub total_savings: i64,
    pub total_loans_outstanding: i64,
    pub pending_approvals: i64,
    pub is_gl_balanced: bool,
    pub min_balance: i64,
    pub maker_checker_threshold: i64,
    pub penalty_rate_bps: i64,
}

#[derive(Debug, Deserialize)]
pub struct EodRequest {
    pub days: i64,
}

#[derive(Debug, Serialize)]
pub struct EodResponse {
    pub business_date: String,
    pub savings_updated: i64,
    pub total_interest_accrued: i64,
    pub overdue_installments: i64,
}

// ============================================================================
// Branches & Customers
// ============================================================================

#[derive(Debug, Serialize, FromRow)]
pub struct BranchView {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub address: String,
    pub customer_count: i64,
    pub total_balance: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateBranchRequest {
    pub code: String,
    pub name: String,
    pub address: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct CustomerView {
    pub id: i64,
    pub customer_code: String,
    pub full_name: String,
    pub phone: String,
    pub national_id: String,
    pub branch_id: i64,
    pub branch_name: String,
    pub kyc_status: String,
    pub tier: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateCustomerRequest {
    pub full_name: String,
    pub phone: String,
    pub national_id: String,
    pub branch_id: i64,
    pub kyc_status: Option<String>,
    pub create_checking_account: Option<bool>,
    pub initial_deposit: Option<i64>,
    pub login_username: Option<String>,
    pub login_password: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CreateCustomerResponse {
    #[serde(flatten)]
    pub customer: CustomerView,
    pub account: Option<AccountView>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateKycRequest {
    pub kyc_status: String,
}

// ============================================================================
// Accounts, Entries, Transfers
// ============================================================================

#[derive(Debug, Clone, FromRow)]
pub struct AccountRow {
    pub id: i64,
    pub account_number: String,
    pub customer_id: i64,
    pub customer_name: String,
    pub branch_id: i64,
    pub branch_name: String,
    pub account_type: String,
    pub currency: String,
    pub balance: i64,
    pub overdraft_limit: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountView {
    pub id: i64,
    pub account_number: String,
    pub customer_id: i64,
    pub customer_name: String,
    pub branch_id: i64,
    pub branch_name: String,
    pub account_type: String,
    pub currency: String,
    pub balance: i64,
    pub balance_words: String,
    pub min_balance: i64,
    pub overdraft_limit: i64,
    pub status: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct AccountLookupView {
    pub account_number: String,
    pub customer_name: String,
    pub branch_name: String,
    pub status: String,
}

#[derive(Debug, FromRow)]
pub struct AccountEntryRow {
    pub id: i64,
    pub account_id: i64,
    pub direction: String,
    pub amount: i64,
    pub balance_after: i64,
    pub description: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct AccountEntryView {
    pub id: i64,
    pub account_id: i64,
    pub direction: String,
    pub amount: i64,
    pub amount_words: String,
    pub balance_after: i64,
    pub description: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct AmountRequest {
    pub amount: i64,
    pub description: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DepositResponse {
    pub status: String,
    pub account: AccountView,
    pub entry: AccountEntryView,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum WithdrawResponse {
    Completed {
        status: String,
        account: AccountView,
    },
    PendingApproval {
        status: String,
        approval_id: i64,
    },
}

#[derive(Debug, Deserialize)]
pub struct TransferRequest {
    pub from_account_number: String,
    pub to_account_number: String,
    pub amount: i64,
    pub description: Option<String>,
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferResponse {
    pub status: String,
    pub transfer_id: i64,
    pub from_balance: i64,
    pub to_balance: i64,
    #[serde(default)]
    pub fee: i64,
    pub idempotent_replay: bool,
}

// ============================================================================
// Savings
// ============================================================================

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SavingsView {
    pub id: i64,
    pub deposit_code: String,
    pub customer_id: i64,
    pub customer_name: String,
    pub source_account_id: i64,
    pub source_account_number: String,
    pub principal: i64,
    pub term_months: i64,
    pub annual_rate_bps: i64,
    pub accrued_interest: i64,
    pub days_elapsed: i64,
    pub start_date: String,
    pub maturity_date: String,
    pub status: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateSavingsRequest {
    pub source_account_id: i64,
    pub principal: i64,
    pub term_months: i64,
}

// ============================================================================
// Loans & Schedules
// ============================================================================

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct LoanView {
    pub id: i64,
    pub loan_code: String,
    pub customer_id: i64,
    pub customer_name: String,
    pub disbursement_account_id: i64,
    pub disbursement_account_number: String,
    pub principal: i64,
    pub annual_rate_bps: i64,
    pub term_months: i64,
    pub method: String,
    pub status: String,
    pub outstanding_principal: i64,
    pub debt_group: i64,
    pub overdue_days: i64,
    pub provision_amount: i64,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateLoanRequest {
    pub customer_id: i64,
    pub disbursement_account_id: i64,
    pub principal: i64,
    pub annual_rate_bps: i64,
    pub term_months: i64,
    pub method: String,
}

#[derive(Debug, Serialize)]
pub struct PendingApprovalResponse {
    pub status: String,
    pub approval_id: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct LoanScheduleView {
    pub id: i64,
    pub installment_no: i64,
    pub due_date: String,
    pub principal_due: i64,
    pub interest_due: i64,
    pub penalty_due: i64,
    pub paid_amount: i64,
    pub status: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct RepayLoanRequest {
    pub account_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct RepayLoanResponse {
    pub status: String,
    pub installment_no: i64,
    pub paid_amount: i64,
    pub loan_status: String,
    pub outstanding_principal: i64,
}

// ============================================================================
// Maker-Checker Approvals
// ============================================================================

#[derive(Debug, Serialize, FromRow)]
pub struct ApprovalView {
    pub id: i64,
    pub request_type: String,
    pub payload_json: String,
    pub summary: String,
    pub amount: i64,
    pub status: String,
    pub maker_id: i64,
    pub maker_name: String,
    pub checker_id: Option<i64>,
    pub checker_name: Option<String>,
    pub reject_reason: Option<String>,
    pub created_at: String,
    pub decided_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RejectApprovalRequest {
    pub reason: String,
}

// ============================================================================
// General Ledger (Double-Entry Accounting)
// ============================================================================

#[derive(Debug, FromRow)]
pub struct TrialBalanceRow {
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub total_debit: i64,
    pub total_credit: i64,
}

#[derive(Debug, Serialize)]
pub struct TrialBalanceAccount {
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub total_debit: i64,
    pub total_credit: i64,
    pub balance: i64,
}

#[derive(Debug, Serialize)]
pub struct TrialBalanceResponse {
    pub accounts: Vec<TrialBalanceAccount>,
    pub grand_total_debit: i64,
    pub grand_total_credit: i64,
    pub is_balanced: bool,
}

#[derive(Debug, FromRow)]
pub struct GlJournalRow {
    pub id: i64,
    pub reference: String,
    pub description: String,
    pub business_date: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct GlLineView {
    pub gl_code: String,
    pub gl_name: String,
    pub debit: i64,
    pub credit: i64,
}

#[derive(Debug, Serialize)]
pub struct GlJournalView {
    pub id: i64,
    pub reference: String,
    pub description: String,
    pub business_date: String,
    pub created_at: String,
    pub lines: Vec<GlLineView>,
}

// ============================================================================
// Wave 1: Engine Metrics & Benchmark, Audit Log, RBAC & Staff
// ============================================================================

#[derive(Debug, Serialize)]
pub struct EngineMetricsResponse {
    pub shards: usize,
    pub accounts_in_ram: usize,
    pub total_ram_balance: i64,
    pub total_sqlite_balance: i64,
    pub ram_sqlite_consistent: bool,
    pub total_tx_processed: u64,
    pub wal_records_written: u64,
    pub wal_file_bytes: u64,
    pub last_flush_ms: f64,
    pub wal_path: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct EngineBenchmarkRequest {
    pub tx_count: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct EngineBenchmarkResponse {
    pub tx_count: u64,
    pub shards: usize,
    pub elapsed_ms: f64,
    pub ms_per_1m_tx: f64,
    pub tps: f64,
    pub conserved: bool,
    pub target_under_5ms: bool,
}

#[derive(Debug, Serialize, FromRow)]
pub struct AuditLogView {
    pub id: i64,
    pub actor_id: Option<i64>,
    pub actor_username: String,
    pub action: String,
    pub target_type: String,
    pub target_id: String,
    pub ip_address: String,
    pub payload_json: String,
    pub prev_hash: String,
    pub entry_hash: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct AuditQueryParams {
    pub action: Option<String>,
    pub username: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct AuditVerifyResponse {
    pub valid: bool,
    pub total_entries: usize,
    pub broken_at_id: Option<i64>,
    pub message: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct PermissionItem {
    pub code: String,
    pub group_name: String,
    pub description: String,
}

#[derive(Debug, Serialize)]
pub struct StaffView {
    pub id: i64,
    pub username: String,
    pub full_name: String,
    pub role: String,
    pub branch_id: i64,
    pub branch_name: String,
    pub is_active: bool,
    pub failed_login_attempts: i64,
    pub locked_until: Option<String>,
    pub permissions: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateStaffRequest {
    pub username: String,
    pub password: String,
    pub full_name: String,
    pub role: String,
    pub branch_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct PermissionOverrideInput {
    pub code: String,
    pub granted: bool,
}

#[derive(Debug, Deserialize)]
pub struct UpdateStaffRequest {
    pub full_name: Option<String>,
    pub role: Option<String>,
    pub branch_id: Option<i64>,
    pub is_active: Option<bool>,
    pub permission_overrides: Option<Vec<PermissionOverrideInput>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RolePermissionsPayload {
    pub role: String,
    pub permissions: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRolePermissionsRequest {
    pub permissions: Vec<String>,
}

// ============================================================================
// Wave 2: Multi-Currency FX, Fees, Tiers, Limits, Security/OTP
// ============================================================================

#[derive(Debug, Serialize, FromRow)]
pub struct FxRateView {
    pub code: String,
    pub name: String,
    pub buy_rate: i64,
    pub sell_rate: i64,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateFxRateRequest {
    pub buy_rate: i64,
    pub sell_rate: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateAccountRequest {
    pub customer_id: i64,
    pub currency: Option<String>,
    pub initial_deposit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct FxExchangeRequest {
    pub from_account_id: i64,
    pub to_account_id: i64,
    pub from_amount: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FxTradeView {
    pub id: i64,
    pub customer_id: i64,
    pub customer_name: String,
    pub from_account_id: i64,
    pub from_account_number: String,
    pub to_account_id: i64,
    pub to_account_number: String,
    pub from_currency: String,
    pub to_currency: String,
    pub from_amount: i64,
    pub to_amount: i64,
    pub rate_used: i64,
    pub spread_vnd: i64,
    pub created_at: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeScheduleView {
    pub code: String,
    pub name: String,
    pub flat_fee: i64,
    pub rate_bps: i64,
    pub min_fee: i64,
    pub max_fee: i64,
}

#[derive(Debug, Deserialize)]
pub struct UpdateFeeScheduleRequest {
    pub flat_fee: i64,
    pub rate_bps: i64,
    pub min_fee: i64,
    pub max_fee: i64,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCustomerTierRequest {
    pub tier: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct TransactionLimitView {
    pub id: i64,
    pub tier: String,
    pub channel: String,
    pub per_tx_limit: i64,
    pub daily_limit: i64,
}

#[derive(Debug, Deserialize)]
pub struct UpdateLimitRequest {
    pub per_tx_limit: i64,
    pub daily_limit: i64,
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

#[derive(Debug, Deserialize)]
pub struct OtpRequestInput {
    pub purpose: String,
    pub amount: i64,
}

#[derive(Debug, Serialize)]
pub struct OtpRequestResponse {
    pub challenge_id: String,
    pub demo_otp: String,
    pub expires_at: String,
}

#[derive(Debug, Deserialize)]
pub struct OtpVerifyInput {
    pub challenge_id: String,
    pub code: String,
}

#[derive(Debug, Serialize)]
pub struct OtpVerifyResponse {
    pub verified: bool,
}

// ============================================================================
// Wave 3: Cards, Overdraft, NPL Provisioning, Standing Orders, Bills, Payroll
// ============================================================================

#[derive(Debug, Serialize, FromRow)]
pub struct CardView {
    pub id: i64,
    pub card_number: String,
    pub card_type: String,
    pub account_id: i64,
    pub account_number: String,
    pub customer_id: i64,
    pub customer_name: String,
    pub credit_limit: i64,
    pub credit_used: i64,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateCardRequest {
    pub account_id: i64,
    pub card_type: String,
    pub credit_limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCardStatusRequest {
    pub status: String,
}

#[derive(Debug, Deserialize)]
pub struct CardSpendRequest {
    pub amount: i64,
    pub merchant: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct CardTransactionView {
    pub id: i64,
    pub card_id: i64,
    pub amount: i64,
    pub merchant: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateOverdraftRequest {
    pub overdraft_limit: i64,
}

#[derive(Debug, Serialize)]
pub struct NplGroupSummary {
    pub debt_group: i64,
    pub label: String,
    pub loan_count: i64,
    pub total_outstanding: i64,
    pub total_provision: i64,
}

#[derive(Debug, Serialize)]
pub struct NplSummaryResponse {
    pub groups: Vec<NplGroupSummary>,
    pub total_outstanding: i64,
    pub total_provision: i64,
    pub npl_outstanding: i64,
    pub npl_ratio_pct: f64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct StandingOrderView {
    pub id: i64,
    pub from_account_id: i64,
    pub from_account_number: String,
    pub to_account_number: String,
    pub amount: i64,
    pub frequency_days: i64,
    pub next_run_date: String,
    pub description: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateStandingOrderRequest {
    pub from_account_id: i64,
    pub to_account_number: String,
    pub amount: i64,
    pub frequency_days: i64,
    pub next_run_date: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct BillPaymentView {
    pub id: i64,
    pub account_id: i64,
    pub account_number: String,
    pub provider: String,
    pub bill_code: String,
    pub amount: i64,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct PayBillRequest {
    pub account_id: i64,
    pub provider: String,
    pub bill_code: String,
    pub amount: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct PayrollBatchView {
    pub id: i64,
    pub source_account_id: i64,
    pub source_account_number: String,
    pub batch_name: String,
    pub total_count: i64,
    pub total_amount: i64,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct PayrollRequest {
    pub source_account_id: i64,
    pub batch_name: String,
    pub csv_content: String,
}

// ============================================================================
// Wave 4: AML Fraud Detection, Realtime Notifications, Reports
// ============================================================================

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct NotificationEvent {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
    pub message: String,
    pub is_read: bool,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct NotificationsListResponse {
    pub notifications: Vec<NotificationEvent>,
    pub unread_count: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct BlacklistEntryView {
    pub id: i64,
    pub entry_type: String,
    pub value: String,
    pub reason: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateBlacklistRequest {
    pub entry_type: String,
    pub value: String,
    pub reason: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct AmlAlertView {
    pub id: i64,
    pub account_id: i64,
    pub account_number: String,
    pub customer_name: String,
    pub rule_code: String,
    pub severity: String,
    pub amount: i64,
    pub details: String,
    pub status: String,
    pub reviewed_by: Option<i64>,
    pub note: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct AmlAlertsQuery {
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateAmlAlertRequest {
    pub status: String,
    pub note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ReportAccountLine {
    pub code: String,
    pub name: String,
    pub balance: i64,
}

#[derive(Debug, Serialize)]
pub struct BalanceSheetResponse {
    pub business_date: String,
    pub assets: Vec<ReportAccountLine>,
    pub liabilities: Vec<ReportAccountLine>,
    pub equity: Vec<ReportAccountLine>,
    pub total_assets: i64,
    pub total_liabilities: i64,
    pub total_equity: i64,
    pub net_income: i64,
    pub total_liabilities_and_equity: i64,
    pub is_balanced: bool,
}

#[derive(Debug, Serialize)]
pub struct IncomeStatementResponse {
    pub business_date: String,
    pub incomes: Vec<ReportAccountLine>,
    pub expenses: Vec<ReportAccountLine>,
    pub total_income: i64,
    pub total_expense: i64,
    pub net_profit: i64,
}

#[derive(Debug, Serialize)]
pub struct NplReportResponse {
    #[serde(flatten)]
    pub summary: NplSummaryResponse,
    pub loans: Vec<LoanView>,
}
