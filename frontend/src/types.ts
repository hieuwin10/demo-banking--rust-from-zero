export type UserRole = 'ADMIN' | 'MAKER' | 'CHECKER' | 'CUSTOMER';

export interface User {
  id: number;
  username: string;
  full_name: string;
  role: UserRole;
  branch_id: number | null;
  branch_name: string | null;
  customer_id: number | null;
  is_active?: boolean;
  permissions?: string[];
}

export interface LoginResponse {
  token: string;
  user: User;
}

export interface DashboardData {
  business_date: string;
  total_customers: number;
  total_accounts: number;
  total_deposits: number;
  total_savings: number;
  total_loans_outstanding: number;
  pending_approvals: number;
  is_gl_balanced: boolean;
  min_balance: number;
  maker_checker_threshold: number;
  penalty_rate_bps: number;
}

export interface EodResponse {
  business_date: string;
  savings_updated: number;
  total_interest_accrued: number;
  overdue_installments: number;
}

export interface SystemConfig {
  business_date?: string;
  min_balance: number;
  maker_checker_threshold: number;
  penalty_rate_bps: number;
}

export interface Branch {
  id: number;
  code: string;
  name: string;
  address: string;
  customer_count: number;
  total_balance: number;
}

export type KycStatus = 'PENDING' | 'VERIFIED' | 'FROZEN';

export type CustomerTier = 'STANDARD' | 'GOLD' | 'VIP';

export interface Customer {
  id: number;
  customer_code: string;
  full_name: string;
  phone: string;
  national_id: string;
  branch_id: number;
  branch_name: string;
  kyc_status: KycStatus;
  tier?: CustomerTier | string;
  created_at: string;
}

export interface Account {
  id: number;
  account_number: string;
  customer_id: number;
  customer_name: string;
  branch_id: number;
  branch_name: string;
  account_type: string;
  currency?: string;
  overdraft_limit?: number;
  balance: number;
  balance_words: string;
  min_balance: number;
  status: string;
}

export interface AccountLookup {
  account_number: string;
  customer_name: string;
  branch_name: string;
  status: string;
}

export interface AccountEntry {
  id: number;
  account_id: number;
  direction: string;
  amount: number;
  amount_words: string;
  balance_after: number;
  description: string;
  created_at: string;
}

export interface DepositResponse {
  status: string;
  account: Account;
  entry?: AccountEntry;
}

export interface WithdrawResponse {
  status: 'COMPLETED' | 'PENDING_APPROVAL';
  approval_id?: number;
  account?: Account;
}

export interface TransferResponse {
  status: string;
  transfer_id: number;
  from_balance: number;
  to_balance: number;
  fee?: number;
  idempotent_replay: boolean;
}

export interface SavingsDeposit {
  id: number;
  deposit_code: string;
  customer_id: number;
  customer_name: string;
  source_account_id: number;
  source_account_number: string;
  principal: number;
  term_months: number;
  annual_rate_bps: number;
  accrued_interest: number;
  days_elapsed: number;
  start_date: string;
  maturity_date: string;
  status: string;
}

export type LoanMethod = 'FLAT' | 'DECLINING';

export interface Loan {
  id: number;
  loan_code: string;
  customer_id: number;
  customer_name: string;
  disbursement_account_id: number;
  disbursement_account_number: string;
  principal: number;
  annual_rate_bps: number;
  term_months: number;
  method: LoanMethod;
  status: string;
  outstanding_principal: number;
  debt_group?: number;
  overdue_days?: number;
  provision_amount?: number;
  created_at: string;
}

export interface LoanScheduleItem {
  id: number;
  installment_no: number;
  due_date: string;
  principal_due: number;
  interest_due: number;
  penalty_due: number;
  paid_amount: number;
  status: string;
}

export interface ApprovalRequest {
  id: number;
  request_type: string;
  payload_json: string;
  summary: string;
  amount: number;
  status: 'PENDING' | 'APPROVED' | 'REJECTED' | string;
  maker_id: number;
  maker_name: string;
  checker_id: number | null;
  checker_name: string | null;
  reject_reason: string | null;
  created_at: string;
  decided_at: string | null;
}

export interface GlAccountRow {
  code: string;
  name: string;
  account_type: string;
  total_debit: number;
  total_credit: number;
  balance: number;
}

export interface TrialBalanceResponse {
  accounts: GlAccountRow[];
  grand_total_debit: number;
  grand_total_credit: number;
  is_balanced: boolean;
}

export interface GlJournalLine {
  gl_code: string;
  gl_name: string;
  debit: number;
  credit: number;
}

export interface GlJournal {
  id: number;
  reference: string;
  description: string;
  business_date: string;
  created_at: string;
  lines: GlJournalLine[];
}

export interface EngineMetrics {
  shards: number;
  accounts_in_ram: number;
  total_ram_balance: number;
  total_sqlite_balance: number;
  ram_sqlite_consistent: boolean;
  total_tx_processed: number;
  wal_records_written: number;
  wal_file_bytes: number;
  last_flush_ms: number;
  wal_path: string;
}

export interface EngineBenchmarkResult {
  tx_count: number;
  shards: number;
  elapsed_ms: number;
  ms_per_1m_tx: number;
  tps: number;
  conserved: boolean;
  target_under_5ms: boolean;
}

export interface AuditLogEntry {
  id: number;
  actor_id: number | null;
  actor_username: string;
  action: string;
  target_type: string;
  target_id: string;
  ip_address: string;
  payload_json: string;
  prev_hash: string;
  entry_hash: string;
  created_at: string;
}

export interface AuditVerifyResult {
  valid: boolean;
  total_entries: number;
  broken_at_id: number | null;
  message: string;
}

export type StaffRole = 'ADMIN' | 'MAKER' | 'CHECKER';

export interface StaffUser {
  id: number;
  username: string;
  full_name: string;
  role: StaffRole | UserRole;
  branch_id: number | null;
  branch_name: string | null;
  is_active: boolean;
  failed_login_attempts?: number;
  locked_until?: string | null;
  permissions: string[];
  created_at: string;
}

export interface PermissionItem {
  code: string;
  group_name: string;
  description: string;
}

export interface RolePermissionsResponse {
  role: string;
  permissions: string[];
}

export interface FxRate {
  code: string;
  name: string;
  buy_rate: number;
  sell_rate: number;
  updated_at: string;
}

export interface FxTrade {
  id: number;
  customer_id: number;
  from_account_id: number;
  to_account_id: number;
  from_currency: string;
  to_currency: string;
  from_amount: number;
  to_amount: number;
  rate_used: number;
  spread_vnd: number;
  created_at: string;
}

export interface FeeSchedule {
  code: string;
  name: string;
  flat_fee: number;
  rate_bps: number;
  min_fee: number;
  max_fee: number;
}

export interface TransactionLimit {
  id: number;
  tier: string;
  channel: string;
  per_tx_limit: number;
  daily_limit: number;
}

export interface OtpChallengeResponse {
  challenge_id: string;
  demo_otp: string;
  expires_at: string;
}

export interface OtpVerifyResponse {
  verified: boolean;
}

export interface Card {
  id: number;
  card_number: string;
  card_type: 'DEBIT' | 'CREDIT' | string;
  account_id: number;
  account_number: string;
  customer_id: number;
  customer_name: string;
  credit_limit: number;
  credit_used: number;
  status: 'ACTIVE' | 'LOCKED' | string;
  created_at: string;
}

export interface CardTransaction {
  id: number;
  card_id: number;
  amount: number;
  merchant: string;
  created_at: string;
}

export interface NplGroupSummary {
  debt_group: number;
  label: string;
  loan_count: number;
  total_outstanding: number;
  total_provision: number;
}

export interface NplSummary {
  groups: NplGroupSummary[];
  total_outstanding: number;
  total_provision: number;
  npl_outstanding: number;
  npl_ratio_pct: number;
}

export interface StandingOrder {
  id: number;
  from_account_id: number;
  to_account_number: string;
  amount: number;
  frequency_days: number;
  next_run_date: string;
  description: string;
  status: string;
  created_at: string;
}

export interface BillPayment {
  id: number;
  account_id: number;
  provider: string;
  bill_code: string;
  amount: number;
  created_at: string;
}

export interface PayrollBatch {
  id: number;
  source_account_id: number;
  batch_name: string;
  total_count: number;
  total_amount: number;
  created_at: string;
}

export interface BlacklistEntry {
  id: number;
  entry_type: 'ACCOUNT_NUMBER' | 'NATIONAL_ID' | string;
  value: string;
  reason: string;
  created_at: string;
}

export interface AmlAlert {
  id: number;
  account_id: number;
  account_number: string;
  customer_name: string;
  rule_code: string;
  severity: string;
  amount: number;
  details: string;
  status: 'OPEN' | 'REVIEWED' | 'DISMISSED' | string;
  reviewed_by: number | null;
  note: string | null;
  created_at: string;
}

export interface NotificationItem {
  id: number;
  user_id: number;
  title: string;
  message: string;
  is_read: boolean | number;
  created_at: string;
}

export interface ReportAccountLine {
  code?: string;
  gl_code?: string;
  name?: string;
  gl_name?: string;
  balance?: number;
  amount?: number;
}

export interface BalanceSheetReport {
  business_date: string;
  assets: ReportAccountLine[];
  liabilities: ReportAccountLine[];
  equity: ReportAccountLine[];
  total_assets: number;
  total_liabilities: number;
  total_equity: number;
  net_income: number;
  total_liabilities_and_equity: number;
  is_balanced: boolean;
}

export interface IncomeStatementReport {
  business_date: string;
  incomes: ReportAccountLine[];
  expenses: ReportAccountLine[];
  total_income: number;
  total_expense: number;
  net_profit: number;
}

export interface NplReport extends NplSummary {
  overdue_loans?: Loan[];
}
